//! A ordem de uma captura, o prazo, o veredito do registro do proxy e a limpeza.

use std::fs::{self, DirBuilder};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::browser::{
    GetBrowserCommandLineParams, PermissionDescriptor, PermissionSetting,
    SetDownloadBehaviorBehavior, SetDownloadBehaviorParams, SetPermissionParams,
};
use chromiumoxide::cdp::browser_protocol::emulation::SetTouchEmulationEnabledParams;
use chromiumoxide::cdp::browser_protocol::page::{
    EventJavascriptDialogOpening, GetFrameTreeParams, HandleJavaScriptDialogParams, NavigateParams,
    Viewport as Clip,
};
use chromiumoxide::cdp::browser_protocol::target::{GetTargetsParams, TargetId};
use chromiumoxide::handler::viewport::Viewport;
use chromiumoxide::page::{Page, ScreenshotParams};
use futures_util::StreamExt;
use tokio::runtime::Builder;
use tokio::time::{sleep, timeout, timeout_at, Instant};
use url::Url;

use crate::browser::{check_command_line, our_args};
use crate::managed_policy;
use crate::options::{page_height, CaptureOptions};
use crate::policy::{Refusal, Target};
use crate::proxy::{Entry, Limits, Net, Outcome, Proxy, SystemNet};

/// Um print feito pelo proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub png: Vec<u8>,
    /// Pedidos da página que o proxy barrou.
    pub blocked: u64,
    /// Só em página inteira: a altura passou do teto antes ou logo depois do print. `false` não
    /// garante a página toda: o que muda depois da medida usada no print entregue fica de fora, e a
    /// largura além da tela não é avisada.
    pub height_capped: bool,
}

/// Por que não há print. Sem texto: quem mostra escolhe as palavras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    NoBrowser,
    /// Política do sistema que controla proxy, WebRTC ou extensões, ou que não deu para ler.
    Policy(PathBuf),
    /// Flag fora da lista aceita, ausente, repetida ou com outro valor.
    Flag(String),
    /// Não deu para confirmar que o navegador usa o proxy.
    ProxyUnproven,
    /// O endereço digitado é local e o app local não foi pedido.
    LocalAddress,
    /// A página ou o endereço levam a um lugar barrado.
    Blocked,
    NotConnected,
    Certificate,
    NotLoaded,
    /// A página abriu outra janela.
    NewWindow,
    /// O navegador falhou ou o prazo estourou.
    Browser,
}

/// O resultado e, se o perfil temporário não pôde ser apagado, onde ele ficou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub result: Result<Capture, CaptureError>,
    pub leftover: Option<PathBuf>,
}

/// Um navegador conhecido e as pastas de política que ele lê.
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub(crate) executable: PathBuf,
    pub(crate) policies: PathBuf,
}

pub(crate) struct Config<N> {
    pub(crate) browsers: Vec<Candidate>,
    /// Onde os perfis temporários são criados.
    pub(crate) profiles: PathBuf,
    pub(crate) net: N,
    pub(crate) limits: Limits,
    pub(crate) deadline: Duration,
    /// Um clique depois do `load`. Só o teste clica: o produto nunca envia entrada à página.
    #[cfg(test)]
    pub(crate) click: Option<(f64, f64)>,
}

/// O binário direto, nunca o script da distribuição: ele acrescenta flags próprias.
const BROWSERS: [(&str, &str); 2] = [
    ("/usr/lib/chromium/chromium", "/etc/chromium/policies"),
    ("/opt/google/chrome/chrome", "/etc/opt/chrome/policies"),
];

/// Espera depois do `load`, para o que a página desenha em seguida.
const SETTLE: Duration = Duration::from_secs(1);
/// Para a página carregar: o limite que o `chromiumoxide` 0.9.1 dá a uma navegação.
const NAVIGATION: Duration = Duration::from_secs(30);
/// Para o navegador fechar antes de ser morto.
const CLOSE: Duration = Duration::from_secs(5);

/// Permissões negadas antes de abrir a página: as que medimos concedidas sem pergunta e as que uma
/// política do sistema poderia liberar. Não é a lista completa do Chrome (ADR 0012).
const DENIED: [&str; 10] = [
    "accelerometer",
    "gyroscope",
    "magnetometer",
    "background-sync",
    "payment-handler",
    "screen-wake-lock",
    "geolocation",
    "notifications",
    "camera",
    "microphone",
];

/// O que se pede de uma captura.
#[derive(Clone, Copy)]
struct Job<'a> {
    target: &'a Target,
    options: &'a CaptureOptions,
    #[cfg(test)]
    click: Option<(f64, f64)>,
}

/// Captura a URL do alvo. Bloqueia (até cerca de um minuto): em código async, use `spawn_blocking`.
#[must_use]
pub fn capture(target: &Target, options: &CaptureOptions) -> Report {
    let browsers = BROWSERS
        .iter()
        .map(|(executable, policies)| Candidate {
            executable: executable.into(),
            policies: policies.into(),
        })
        .collect();
    capture_with(
        target,
        options,
        Config {
            browsers,
            profiles: std::env::temp_dir(),
            net: SystemNet,
            limits: Limits::default(),
            deadline: Duration::from_secs(60),
            #[cfg(test)]
            click: None,
        },
    )
}

fn failed(error: CaptureError) -> Report {
    Report {
        result: Err(error),
        leftover: None,
    }
}

fn random() -> u64 {
    RandomState::new().hash_one(std::process::id())
}

/// Perfil novo, só do dono. O `Drop` é a rede de segurança; o normal é `remove`.
struct Profile(PathBuf);

impl Profile {
    fn create(parent: &Path) -> io::Result<Self> {
        let path = parent.join(format!("herald-capture-{:016x}", random()));
        // O caminho vai para a linha de comando como texto: fora do UTF-8 o perfil seria outro.
        if path.to_str().is_none() {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }

    /// `Some` é a pasta que ficou. Os processos filhos do navegador ainda podem estar saindo.
    fn remove(self) -> Option<PathBuf> {
        for _ in 0..20 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return None,
                Err(error) if error.kind() == ErrorKind::NotFound => return None,
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        Some(self.0.clone())
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn capture_with<N: Net>(
    target: &Target,
    options: &CaptureOptions,
    config: Config<N>,
) -> Report {
    let deadline = Instant::now() + config.deadline;
    let job = Job {
        target,
        options,
        #[cfg(test)]
        click: config.click,
    };
    let Some(browser) = config.browsers.iter().find(|b| b.executable.exists()) else {
        return failed(CaptureError::NoBrowser);
    };
    if let Err(path) = managed_policy::check(&browser.policies) {
        return failed(CaptureError::Policy(path));
    }
    // Só o nome do app local é resolvido na partida.
    let Ok(proxy) = Proxy::start_with(target.clone(), config.net, config.limits) else {
        return failed(CaptureError::NotConnected);
    };
    // Depois do proxy: nenhuma saída antecipada deixa um perfil para trás.
    let Ok(profile) = Profile::create(&config.profiles) else {
        return failed(CaptureError::Browser);
    };
    let result = match Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => {
            runtime.block_on(run(job, &browser.executable, &profile.0, &proxy, deadline))
        }
        Err(_) => Err(CaptureError::Browser),
    };
    // O navegador já morreu: só agora a porta do proxy pode ser solta.
    drop(proxy);
    Report {
        result,
        leftover: profile.remove(),
    }
}

/// Abre o navegador, faz a captura dentro do prazo e sempre o encerra.
async fn run(
    job: Job<'_>,
    executable: &Path,
    profile: &Path,
    proxy: &Proxy,
    deadline: Instant,
) -> Result<Capture, CaptureError> {
    let left = deadline.saturating_duration_since(Instant::now());
    let mut builder = BrowserConfig::builder()
        .chrome_executable(executable)
        .user_data_dir(profile)
        .disable_default_args()
        .respect_https_errors()
        .viewport(Viewport {
            width: job.options.width,
            height: job.options.height,
            is_landscape: job.options.width > job.options.height,
            ..Viewport::default()
        })
        .launch_timeout(left)
        .request_timeout(left)
        .env("SSLKEYLOGFILE", "/dev/null");
    for (name, value) in our_args(proxy.addr()) {
        builder = match value {
            Some(value) => builder.arg((name, value.as_str())),
            None => builder.arg(name),
        };
    }
    let config = builder.build().map_err(|_| CaptureError::Browser)?;
    // A conexão com o navegador não tem prazo próprio; o `launch_timeout` só cobre o endereço.
    // Com folga: o `launch_timeout` vence antes, e a biblioteca mata o processo e espera por ele.
    let (mut browser, mut handler) = timeout_at(deadline + CLOSE, Browser::launch(config))
        .await
        .map_err(|_| CaptureError::Browser)?
        .map_err(|_| CaptureError::Browser)?;
    let events = tokio::spawn(async move {
        let mut errors = 0_u32;
        while let Some(event) = handler.next().await {
            errors += u32::from(event.is_err());
            if errors > 200 {
                break;
            }
        }
    });

    let result = timeout_at(deadline, session(job, &browser, profile, proxy))
        .await
        .unwrap_or(Err(CaptureError::Browser));

    let closed = timeout(CLOSE, async {
        browser.close().await.is_ok() && browser.wait().await.is_ok()
    })
    .await;
    if closed != Ok(true) {
        // `kill` também espera o processo sair.
        let _ = browser.kill().await;
    }
    events.abort();
    result
}

/// Onde o documento principal está, e a URL que não carregou, se for uma página de erro.
async fn location(page: &Page) -> Result<(String, Option<String>), CaptureError> {
    let tree = page
        .execute(GetFrameTreeParams::default())
        .await
        .map_err(|_| CaptureError::Browser)?;
    let frame = &tree.result.frame_tree.frame;
    Ok((frame.url.clone(), frame.unreachable_url.clone()))
}

/// Os alvos que são páginas: uma janela nova aparece aqui.
async fn windows(browser: &Browser) -> Result<Vec<TargetId>, CaptureError> {
    let targets = browser
        .execute(GetTargetsParams::default())
        .await
        .map_err(|_| CaptureError::Browser)?;
    Ok(targets
        .result
        .target_infos
        .iter()
        .filter(|info| info.r#type == "page")
        .map(|info| info.target_id.clone())
        .collect())
}

/// A altura do recorte de página inteira agora, e se o conteúdo passa do teto.
async fn whole_height(page: &Page, viewport: u32) -> Result<(u32, bool), CaptureError> {
    let metrics = page
        .layout_metrics()
        .await
        .map_err(|_| CaptureError::Browser)?;
    Ok(page_height(metrics.css_content_size.height, viewport))
}

/// O PNG e se a altura passou do teto. A página inteira é um recorte além da tela, e um `100vh`
/// sai do mesmo tamanho; a página recebe um `resize` enquanto o print sai.
async fn print(page: &Page, options: &CaptureOptions) -> Result<(Vec<u8>, bool), CaptureError> {
    let broken = |_| CaptureError::Browser;
    if !options.full_page {
        let params = ScreenshotParams::builder().build();
        return Ok((page.screenshot(params).await.map_err(broken)?, false));
    }
    let shot = |height: u32| {
        let clip = Clip {
            x: 0.0,
            y: 0.0,
            width: f64::from(options.width),
            height: f64::from(height),
            scale: 1.0,
        };
        let params = ScreenshotParams::builder()
            .clip(clip)
            .capture_beyond_viewport(true)
            .build();
        page.screenshot(params)
    };
    let (height, before) = whole_height(page, options.height).await?;
    let png = shot(height).await.map_err(broken)?;
    let (now, after) = whole_height(page, options.height).await?;
    if now == height {
        return Ok((png, before || after));
    }
    // A altura mudou enquanto o print saía: mais um, na altura nova. Só um, porque uma página que
    // cresce sem parar não teria fim. O 1º sai da memória antes: pode ter centenas de MB.
    drop(png);
    let png = shot(now).await.map_err(broken)?;
    let (_, last) = whole_height(page, options.height).await?;
    Ok((png, after || last))
}

async fn session(
    job: Job<'_>,
    browser: &Browser,
    profile: &Path,
    proxy: &Proxy,
) -> Result<Capture, CaptureError> {
    let target = job.target;
    let broken = |_| CaptureError::Browser;
    let line = browser
        .execute(GetBrowserCommandLineParams::default())
        .await
        .map_err(broken)?;
    check_command_line(&line.result.arguments, proxy.addr(), profile)
        .map_err(CaptureError::Flag)?;

    let page = browser.new_page("about:blank").await.map_err(broken)?;
    browser
        .execute(SetDownloadBehaviorParams::new(
            SetDownloadBehaviorBehavior::Deny,
        ))
        .await
        .map_err(broken)?;
    // A biblioteca liga o toque em toda página, e o site sairia na versão de aparelho de toque.
    // Vale para os documentos abertos daqui em diante.
    page.execute(SetTouchEmulationEnabledParams::new(false))
        .await
        .map_err(broken)?;
    for name in DENIED {
        browser
            .execute(SetPermissionParams::new(
                PermissionDescriptor::new(name),
                PermissionSetting::Denied,
            ))
            .await
            .map_err(broken)?;
    }
    // Um `alert` seguraria o `load` para sempre.
    let mut dialogs = page
        .event_listener::<EventJavascriptDialogOpening>()
        .await
        .map_err(broken)?;
    let answering = page.clone();
    tokio::spawn(async move {
        while dialogs.next().await.is_some() {
            let _ = answering
                .execute(HandleJavaScriptDialogParams::new(false))
                .await;
        }
    });

    // Teste positivo: um nome que só o proxy vê e uma porta desta máquina.
    let name = format!("h{:016x}.invalid", random());
    let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| CaptureError::Browser)?;
    let port = held.local_addr().map_err(|_| CaptureError::Browser)?.port();
    for url in [
        format!("http://{name}/"),
        format!("http://127.0.0.1:{port}/"),
        "about:blank".to_owned(),
    ] {
        page.execute(NavigateParams::new(url))
            .await
            .map_err(broken)?;
    }
    let before = proxy.requests();
    if !proven(&before.entries, &name, port) {
        return Err(CaptureError::ProxyUnproven);
    }
    let mark = before.entries.len();
    let already_open = windows(browser).await?;

    let navigation = page.execute(NavigateParams::new(target.url.as_str()));
    let Ok(Ok(answer)) = timeout(NAVIGATION, navigation).await else {
        // Download ou resposta sem documento: o navegador continua na página em branco.
        return Err(match timeout(CLOSE, location(&page)).await {
            Ok(Ok((url, None))) if url == "about:blank" => CaptureError::NotLoaded,
            _ => CaptureError::Browser,
        });
    };
    let error = answer.result.error_text.clone();
    if error.as_ref().is_some_and(|e| e.contains("ERR_CERT_")) {
        return Err(CaptureError::Certificate);
    }
    // Uma navegação que um script começa depois do `load` não pede espera própria: no Chrome do CI
    // o print já a aguarda (testes `a_slow_redirect_by_script_*`, com destino de 2 s).
    #[cfg(test)]
    if let Some((x, y)) = job.click {
        click(&page, x, y).await?;
    }
    sleep(SETTLE).await;

    let judge = || async {
        let (url, unreachable) = location(&page).await?;
        let requests = proxy.requests();
        verdict(
            target,
            &url,
            unreachable.as_deref(),
            &requests.entries[mark..],
        )
    };
    judge().await?;
    let (png, height_capped) = print(&page, job.options).await?;
    // A página pode ter navegado entre a conferência e o print.
    judge().await?;
    // Uma janela que abre e fecha antes daqui não é vista; os pedidos dela passam pelo proxy.
    if windows(browser)
        .await?
        .iter()
        .any(|window| !already_open.contains(window))
    {
        return Err(CaptureError::NewWindow);
    }

    let after = proxy.requests();
    Ok(Capture {
        png,
        blocked: (after.refused - before.refused) + (after.rejected - before.rejected),
        height_capped,
    })
}

#[cfg(test)]
async fn click(page: &Page, x: f64, y: f64) -> Result<(), CaptureError> {
    use chromiumoxide::cdp::browser_protocol::input::{
        DispatchMouseEventParams, DispatchMouseEventType, MouseButton,
    };
    for kind in [
        DispatchMouseEventType::MousePressed,
        DispatchMouseEventType::MouseReleased,
    ] {
        let mut event = DispatchMouseEventParams::new(kind, x, y);
        event.button = Some(MouseButton::Left);
        event.click_count = Some(1);
        page.execute(event)
            .await
            .map_err(|_| CaptureError::Browser)?;
    }
    Ok(())
}

/// O teste positivo passou: os dois pedidos de prova estão no registro.
pub(crate) fn proven(entries: &[Entry], name: &str, port: u16) -> bool {
    // O nome em qualquer porta: o navegador pode tentar `https`.
    let named = entries.iter().any(|entry| {
        entry
            .destination
            .rsplit_once(':')
            .is_some_and(|(host, _)| host == name)
    });
    let loopback = format!("127.0.0.1:{port}");
    named && entries.iter().any(|entry| entry.destination == loopback)
}

/// O print é da página? `entries` são as posteriores ao teste positivo.
pub(crate) fn verdict(
    target: &Target,
    final_url: &str,
    unreachable: Option<&str>,
    entries: &[Entry],
) -> Result<(), CaptureError> {
    let url = Url::parse(unreachable.unwrap_or(final_url)).map_err(|_| CaptureError::NotLoaded)?;
    let (Some(host), Some(port), "http" | "https") =
        (url.host(), url.port_or_known_default(), url.scheme())
    else {
        return Err(CaptureError::NotLoaded);
    };
    let destination = format!("{host}:{port}");
    let there = || entries.iter().filter(|e| e.destination == destination);
    let went_through = there().any(|e| e.outcome == Outcome::Allowed);
    // Fora da página de erro, um pedido que passou basta: os outros são da própria página.
    if unreachable.is_none() && went_through {
        return Ok(());
    }
    match there().next_back().map(|entry| entry.outcome) {
        Some(Outcome::Refused(refusal)) => {
            let typed =
                target.url.host() == url.host() && target.url.port_or_known_default() == Some(port);
            let local = matches!(
                refusal,
                Refusal::LocalAddress | Refusal::OwnMachine | Refusal::LocalName
            );
            // Depois de um pedido que passou, sugerir a flag daria a exceção a quem trocou o DNS.
            if target.local.is_none() && typed && local && !went_through {
                Err(CaptureError::LocalAddress)
            } else {
                Err(CaptureError::Blocked)
            }
        }
        Some(Outcome::Failed) => Err(CaptureError::NotConnected),
        _ => Err(CaptureError::NotLoaded),
    }
}

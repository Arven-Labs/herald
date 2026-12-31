//! A captura na casca (fatia 5c-3, ADR 0012): valida o que a webview manda, pede o destino no
//! seletor nativo (injetado, para os testes) e grava o PNG que o `herald-capture` faz pelo proxy.
//! A webview nunca manda caminho; só a URL e as opções, e o `local_app` é um booleano que ela
//! escolhe — o título do seletor mostra o `host:porta` do destino antes de a pessoa aceitar.

use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use herald_capture::{
    write_png_new, Capture, CaptureError, CaptureOptions, Report, Target, MAX_HEIGHT,
    MAX_PAGE_HEIGHT, MAX_WIDTH, MIN_HEIGHT, MIN_WIDTH,
};
use herald_core::escape::{escape, isolated};
use serde::{Deserialize, Serialize};

use crate::{Held, ImportGuard};

/// Título do seletor de salvar.
pub const CAPTURE_TITLE: &str = "Escolha onde salvar a captura";
/// Nome sugerido no seletor de salvar.
pub const CAPTURE_FILE_NAME: &str = "captura.png";
/// Texto fixo quando já há uma captura em andamento.
pub const CAPTURE_BUSY: &str =
    "já há uma captura em andamento; conclua-a ou cancele o seletor e tente de novo";
/// Texto fixo de URL inválida (sintaxe, esquema ou usuário/senha).
pub const CAPTURE_INVALID_URL: &str =
    "URL inválida; use um endereço http:// ou https:// sem usuário ou senha";
/// Texto fixo quando a tarefa bloqueante da captura não completa (pânico ou join).
pub const CAPTURE_FAILED: &str = "a captura falhou";

/// O que a tela manda: só a URL e as opções. O caminho de saída vem do seletor em Rust.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureInput {
    pub url: String,
    pub local_app: bool,
    pub width: u64,
    pub height: u64,
    pub full_page: bool,
}

/// O desfecho de uma captura, como a tela o recebe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CaptureReply {
    /// A pessoa cancelou o seletor: nada foi capturado nem gravado.
    Cancelled,
    /// O PNG foi gravado em `path` (escapado).
    Captured { path: String, warnings: Vec<String> },
    /// A captura ou a gravação foi recusada; `text` é o texto fixo (caminhos e flag entre
    /// FSI/PDI, escapados).
    Refused { text: String, warnings: Vec<String> },
}

/// Trava contra uma segunda captura no app.
#[derive(Debug, Default)]
pub struct CaptureGuard(ImportGuard);

impl CaptureGuard {
    /// `None` se já há uma captura em andamento.
    #[must_use = "descartar o resultado solta a trava na hora: guarde-o numa variável nomeada"]
    pub fn try_acquire(&self) -> Option<Held<'_>> {
        self.0.try_acquire()
    }
}

/// Roda `task` no pool bloqueante do Tauri e traduz a falha do join no texto fixo da tela,
/// `CAPTURE_FAILED` (específico da captura; outro comando com outro texto precisa de parâmetro ou
/// helper próprio).
pub async fn run_blocking<T: Send + 'static>(
    task: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|_| CAPTURE_FAILED.to_owned())
}

/// Título do seletor: mostra o `host:porta` do destino (sem caminho, query nem usuário), para a
/// pessoa ver o que vai ser capturado antes de aceitar.
#[must_use]
pub fn title_for(target: &Target) -> String {
    format!(
        "{CAPTURE_TITLE} de {}",
        escape(target.host_port().as_bytes())
    )
}

/// Texto fixo do caminho escolhido que já existe (arquivo, link, link quebrado ou pasta).
/// O caminho vai entre FSI (U+2068) e PDI (U+2069), como um `<bdi>`, e escapado: letras R/AL
/// reordenariam a frase sem o isolado, e um controle bidi do próprio caminho sai escapado
/// (`\u{202e}`) e não fecha o isolado.
#[must_use]
pub fn exists_text(out: &Path) -> String {
    format!(
        "esse caminho já existe; escolha outro nome: {}",
        isolated(out.as_os_str().as_bytes())
    )
}

/// Texto fixo de largura/altura fora da faixa do `herald-capture`.
#[must_use]
pub fn invalid_viewport_text() -> String {
    format!(
        "largura ou altura inválida; use largura de {MIN_WIDTH} a {MAX_WIDTH} px e altura de \
         {MIN_HEIGHT} a {MAX_HEIGHT} px"
    )
}

/// Texto fixo da gravação que falhou, citando o caminho escolhido entre FSI e PDI (como um
/// `<bdi>`) e escapado.
#[must_use]
pub fn write_failed_text(out: &Path) -> String {
    format!(
        "não consegui gravar o arquivo; confira espaço e permissão da pasta: {}",
        isolated(out.as_os_str().as_bytes())
    )
}

/// Aviso de pedidos da página que o proxy barrou.
#[must_use]
pub fn blocked_text(blocked: u64) -> String {
    format!("{blocked} pedidos da página foram barrados; o print pode estar incompleto")
}

/// Aviso de página cortada no teto de altura.
#[must_use]
pub fn capped_text() -> String {
    format!("a página é mais alta que {MAX_PAGE_HEIGHT} px; o print foi cortado")
}

/// Aviso do perfil temporário que não pôde ser apagado, com a pasta entre FSI e PDI (como um
/// `<bdi>`) e escapada.
#[must_use]
pub fn leftover_text(folder: &Path) -> String {
    format!(
        "não consegui apagar o perfil temporário; apague a pasta: {}",
        isolated(folder.as_os_str().as_bytes())
    )
}

/// O texto de cada recusa do `herald-capture` (tabela aprovada no plano da fatia 5c-3).
/// O caminho de `Policy` e a flag de `Flag` vão entre FSI e PDI (como um `<bdi>`) e escapados:
/// `check_command_line` pode devolver um argumento com caminho ou extra.
#[must_use]
pub fn refusal_text(error: &CaptureError) -> String {
    match error {
        CaptureError::NoBrowser => {
            "nenhum Chromium ou Chrome encontrado; instale o pacote `chromium`".to_owned()
        }
        CaptureError::Policy(path) => format!(
            "captura recusada: não consegui garantir que as políticas do sistema deixam o proxy \
             valer: {}",
            isolated(path.as_os_str().as_bytes())
        ),
        CaptureError::Flag(flag) => format!(
            "captura recusada: o navegador não abriu com as flags esperadas: {}",
            isolated(flag.as_bytes())
        ),
        CaptureError::ProxyUnproven => {
            "captura recusada: não deu para confirmar que o navegador usa o proxy".to_owned()
        }
        CaptureError::LocalAddress => {
            "destino não permitido: é um endereço local; para capturar um app seu, marque \
             “É um app local” e tente de novo"
                .to_owned()
        }
        CaptureError::Blocked => {
            "destino não permitido: a página ou o endereço levam a um lugar barrado".to_owned()
        }
        CaptureError::NotConnected => {
            "não consegui conectar ao destino; o endereço pode estar fora do ar ou a captura não \
             conseguiu usar a rede"
                .to_owned()
        }
        CaptureError::Certificate => {
            "certificado do site não é confiável; a captura não foi feita".to_owned()
        }
        CaptureError::NotLoaded => "a página não carregou; confira o endereço".to_owned(),
        CaptureError::Browser => {
            "o navegador não abriu ou a página não terminou de carregar".to_owned()
        }
        CaptureError::NewWindow => "captura recusada: a página abriu outra janela".to_owned(),
    }
}

/// A captura inteira: trava, validação, seletor (injetado), captura (injetada) e gravação.
///
/// O seletor é chamado só depois de a URL e as opções valerem; um destino que já existe é recusado
/// antes de abrir o navegador (a gravação continua com `O_EXCL` contra corrida).
pub fn capture_with(
    guard: &CaptureGuard,
    input: &CaptureInput,
    pick: impl FnOnce(&Target) -> Option<PathBuf>,
    run: impl FnOnce(&Target, &CaptureOptions) -> Report,
) -> CaptureReply {
    let Some(_held) = guard.try_acquire() else {
        return refused(CAPTURE_BUSY, Vec::new());
    };
    let target = if input.local_app {
        Target::local_app(&input.url)
    } else {
        Target::public(&input.url)
    };
    let Ok(target) = target else {
        return refused(CAPTURE_INVALID_URL, Vec::new());
    };
    let Some(options) = options_of(input) else {
        return refused(&invalid_viewport_text(), Vec::new());
    };
    let Some(destination) = pick(&target) else {
        return CaptureReply::Cancelled;
    };
    if fs::symlink_metadata(&destination).is_ok() {
        return refused(&exists_text(&destination), Vec::new());
    }
    let report = run(&target, &options);
    match report.result {
        Ok(shot) => {
            // A captura rodou: os avisos daquele print valem também quando a gravação é recusada.
            let warnings = report
                .leftover
                .as_deref()
                .map(leftover_text)
                .into_iter()
                .collect();
            match write_png_new(&destination, &shot.png) {
                Ok(()) => CaptureReply::Captured {
                    path: escape(destination.as_os_str().as_bytes()),
                    warnings,
                },
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    refused(&exists_text(&destination), warnings)
                }
                Err(_) => refused(&write_failed_text(&destination), warnings),
            }
        }
        Err(error) => refused(
            &refusal_text(&error),
            report
                .leftover
                .as_deref()
                .map(leftover_text)
                .into_iter()
                .collect(),
        ),
    }
}

fn refused(text: &str, warnings: Vec<String>) -> CaptureReply {
    CaptureReply::Refused {
        text: text.to_owned(),
        warnings,
    }
}

fn options_of(input: &CaptureInput) -> Option<CaptureOptions> {
    let width = u32::try_from(input.width).ok()?;
    let height = u32::try_from(input.height).ok()?;
    let options = CaptureOptions::new(width, height)?;
    Some(if input.full_page {
        options.full_page()
    } else {
        options
    })
}

fn warnings(shot: &Capture, leftover: Option<&Path>) -> Vec<String> {
    let mut warnings = Vec::new();
    if shot.blocked > 0 {
        warnings.push(blocked_text(shot.blocked));
    }
    if shot.height_capped {
        warnings.push(capped_text());
    }
    if let Some(folder) = leftover {
        warnings.push(leftover_text(folder));
    }
    warnings
}

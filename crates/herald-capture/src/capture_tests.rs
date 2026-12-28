//! Capturas com o navegador de verdade, contra servidores locais. Sem Chrome o teste falha.
//! Rodam um por vez: vários navegadores juntos estouram os prazos curtos dos testes do proxy.

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::browser_tests::Dir;
use crate::capture::{capture_with, Candidate, CaptureError, Config, Report};
use crate::options::CaptureOptions;
use crate::policy::Target;
use crate::proxy::{Limits, Net, SystemNet};
use crate::proxy_tests::Fake;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn chrome() -> PathBuf {
    ["/usr/lib/chromium/chromium", "/opt/google/chrome/chrome"]
        .iter()
        .map(PathBuf::from)
        .find(|path| path.exists())
        .expect("these tests need Chromium or Chrome")
}

#[derive(Clone)]
enum Reply {
    Html(String),
    Redirect(String),
    /// Cabeçalho e depois um corpo que nunca termina.
    Endless,
    /// A resposta inteira.
    Raw(&'static str),
    /// Fecha sem responder.
    Drop,
    /// Recebe e nunca responde.
    Silent,
    /// Responde depois de dois segundos.
    Slow(String),
}

fn ok(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// Servidor local. Devolve o endereço e os caminhos pedidos.
fn server(route: impl Fn(&str) -> Reply + Send + Sync + 'static) -> (SocketAddr, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (paths, received) = channel();
    let route = std::sync::Arc::new(route);
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let paths = paths.clone();
            let route = route.clone();
            thread::spawn(move || {
                let mut buffer = [0_u8; 4096];
                let Ok(read @ 1..) = stream.read(&mut buffer) else {
                    return;
                };
                let head = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let _ = paths.send(path.clone());
                let answer = match route(&path) {
                    Reply::Html(body) => ok(&body),
                    Reply::Raw(answer) => answer.to_owned(),
                    Reply::Drop => return,
                    Reply::Silent => {
                        thread::sleep(Duration::from_secs(40));
                        return;
                    }
                    Reply::Slow(body) => {
                        thread::sleep(Duration::from_secs(2));
                        ok(&body)
                    }
                    Reply::Redirect(to) => format!(
                        "HTTP/1.1 302 Found\r\nLocation: {to}\r\nConnection: close\r\n\
                         Content-Length: 0\r\n\r\n"
                    ),
                    Reply::Endless => {
                        let _ = stream
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<p>a");
                        while stream.write_all(b" ").is_ok() {
                            thread::sleep(Duration::from_millis(200));
                        }
                        return;
                    }
                };
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    (addr, received)
}

fn page(color: &str, extra: &str) -> Reply {
    Reply::Html(format!(
        "<!doctype html><link rel=icon href=data:,><body style=background:{color}>{extra}"
    ))
}

struct Run {
    profiles: Dir,
    policies: Dir,
    executable: PathBuf,
    deadline: Duration,
    options: CaptureOptions,
    click: Option<(f64, f64)>,
}

impl Run {
    fn new() -> Self {
        Self {
            profiles: Dir::new(),
            policies: Dir::new(),
            executable: chrome(),
            deadline: Duration::from_secs(60),
            options: CaptureOptions::default(),
            click: None,
        }
    }

    fn config<N: Net>(&self, net: N) -> Config<N> {
        Config {
            browsers: vec![Candidate {
                executable: self.executable.clone(),
                policies: self.policies.0.clone(),
            }],
            profiles: self.profiles.0.clone(),
            net,
            limits: Limits::default(),
            deadline: self.deadline,
            click: self.click,
        }
    }

    fn capture(&self, target: &Target) -> Report {
        capture_with(target, &self.options, self.config(SystemNet))
    }

    /// Nenhum processo usa a pasta dos perfis e ela ficou vazia.
    fn assert_clean(&self) {
        // Os filhos do navegador saem logo depois dele.
        let until = Instant::now() + Duration::from_secs(5);
        while processes(&self.profiles.0) > 0 && Instant::now() < until {
            thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(processes(&self.profiles.0), 0, "browser still alive");
        let left: Vec<_> = fs::read_dir(&self.profiles.0).expect("profiles").collect();
        assert!(left.is_empty(), "profile left: {left:?}");
    }
}

/// Processos com o caminho na linha de comando.
fn processes(path: &Path) -> usize {
    let needle = path.to_string_lossy().into_owned();
    fs::read_dir("/proc")
        .expect("proc")
        .flatten()
        .filter(|entry| {
            fs::read(entry.path().join("cmdline"))
                .is_ok_and(|line| String::from_utf8_lossy(&line).contains(&needle))
        })
        .count()
}

fn local_app(addr: SocketAddr) -> Target {
    Target::local_app(&format!("http://{addr}/")).expect("target")
}

/// Um script que chama o navegador, com `extra` no fim da linha e `before` antes.
fn launcher(dir: &Dir, before: &str, extra: &str) -> PathBuf {
    let path = dir.write(
        "launcher.sh",
        &format!(
            "#!/bin/sh\n{before}\nexec {} \"$@\" {extra}\n",
            chrome().display()
        ),
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
    path
}

/// Largura, altura e bytes de um PNG.
fn size(png: &[u8]) -> (u32, u32) {
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "not a PNG");
    let at = |i: usize| u32::from_be_bytes(png[i..i + 4].try_into().expect("IHDR"));
    (at(16), at(20))
}

#[test]
fn a_local_app_is_captured_and_nothing_is_left_behind() {
    let _serial = serial();
    let (red, paths) = server(|_| page("red", ""));
    let (blue, _) = server(|_| page("blue", ""));
    let run = Run::new();
    let shot = |addr| {
        let report = run.capture(&local_app(addr));
        assert_eq!(report.leftover, None);
        let capture = report.result.expect("capture");
        assert_eq!(capture.blocked, 0);
        assert_eq!(size(&capture.png), (1280, 800));
        capture.png
    };
    let first = shot(red);
    assert_eq!(paths.try_recv(), Ok("/".to_owned()));
    assert_ne!(first, shot(blue));
    run.assert_clean();
}

#[test]
fn without_the_local_app_nothing_reaches_the_server() {
    let _serial = serial();
    let (addr, paths) = server(|_| page("red", ""));
    let run = Run::new();
    let target = Target::public(&format!("http://{addr}/")).expect("target");
    assert_eq!(run.capture(&target).result, Err(CaptureError::LocalAddress));
    assert!(paths.try_recv().is_err());
    run.assert_clean();
}

#[test]
fn a_redirect_to_another_local_port_is_blocked() {
    let _serial = serial();
    let (other, paths) = server(|_| page("red", ""));
    let (by_header, _) = server(move |_| Reply::Redirect(format!("http://{other}/")));
    let (by_script, _) = server(move |_| {
        page(
            "white",
            &format!("<script>onload=()=>setTimeout(()=>location='http://{other}/',100)</script>"),
        )
    });
    let run = Run::new();
    for addr in [by_header, by_script] {
        assert_eq!(
            run.capture(&local_app(addr)).result,
            Err(CaptureError::Blocked)
        );
    }
    assert!(paths.try_recv().is_err());
}

#[test]
fn a_blocked_subresource_is_counted() {
    let _serial = serial();
    let (other, paths) = server(|_| page("red", ""));
    let (addr, _) = server(move |_| {
        page(
            "white",
            &format!("<img src=http://{other}/a.png><img src=http://{other}/b.png>"),
        )
    });
    let capture = Run::new()
        .capture(&local_app(addr))
        .result
        .expect("capture");
    assert_eq!(capture.blocked, 2);
    assert!(paths.try_recv().is_err());
}

#[test]
fn a_public_url_is_captured_and_an_alert_does_not_hold_it() {
    let _serial = serial();
    let (addr, _) = server(|_| page("red", "<script>alert(1)</script>"));
    let fake = Fake::default()
        .dns("site.test", &[&["93.184.216.34"]])
        .to(addr);
    let run = Run::new();
    let target = Target::public("http://site.test/").expect("target");
    let report = capture_with(&target, &run.options, run.config(fake));
    assert_eq!(size(&report.result.expect("capture").png), (1280, 800));
    run.assert_clean();
}

#[test]
fn a_destination_that_does_not_answer_is_not_connected() {
    let _serial = serial();
    let closed = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("port");
    let run = Run::new();
    assert_eq!(
        run.capture(&local_app(closed)).result,
        Err(CaptureError::NotConnected)
    );
    run.assert_clean();
}

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn an_untrusted_certificate_is_refused() {
    let _serial = serial();
    let dir = Dir::new();
    let key = dir.0.join("key.pem");
    let cert = dir.0.join("cert.pem");
    let made = Command::new("openssl")
        .args([
            "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        ])
        .args(["-subj", "/CN=127.0.0.1"])
        .arg("-keyout")
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .stderr(Stdio::null())
        .status()
        .expect("openssl");
    assert!(made.success());
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("port")
        .port();
    let _server = Killed(
        Command::new("openssl")
            .args(["s_server", "-www", "-accept", &format!("127.0.0.1:{port}")])
            .arg("-key")
            .arg(&key)
            .arg("-cert")
            .arg(&cert)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("s_server"),
    );
    let until = Instant::now() + Duration::from_secs(5);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < until, "s_server did not start");
        thread::sleep(Duration::from_millis(50));
    }
    let target = Target::local_app(&format!("https://127.0.0.1:{port}/")).expect("target");
    let run = Run::new();
    assert_eq!(run.capture(&target).result, Err(CaptureError::Certificate));
    run.assert_clean();
}

#[test]
fn a_flag_added_by_a_launcher_stops_before_the_page_is_asked() {
    let _serial = serial();
    let (addr, paths) = server(|_| page("red", ""));
    for extra in ["--no-sandbox", "--proxy-bypass-list=127.0.0.1"] {
        let scripts = Dir::new();
        let mut run = Run::new();
        run.executable = launcher(&scripts, "", &format!("'{extra}'"));
        let result = run.capture(&local_app(addr)).result;
        assert_eq!(result, Err(CaptureError::Flag(extra.to_owned())));
        assert!(paths.try_recv().is_err(), "{extra}");
        run.assert_clean();
    }
}

#[test]
fn a_managed_proxy_policy_stops_before_the_browser_opens() {
    let _serial = serial();
    let scripts = Dir::new();
    let ran = scripts.0.join("ran");
    let mut run = Run::new();
    run.executable = launcher(&scripts, &format!("touch {}", ran.display()), "");
    let file = run
        .policies
        .write("managed/a.json", r#"{"ProxyMode":"direct"}"#);
    let (addr, _) = server(|_| page("red", ""));
    assert_eq!(
        run.capture(&local_app(addr)).result,
        Err(CaptureError::Policy(file))
    );
    assert!(!ran.exists());
}

#[test]
fn without_a_browser_there_is_no_capture() {
    let mut run = Run::new();
    run.executable = run.policies.0.join("missing");
    let target = Target::public("http://a.test/").expect("target");
    assert_eq!(run.capture(&target).result, Err(CaptureError::NoBrowser));
}

#[test]
fn a_request_still_open_or_broken_does_not_spoil_a_loaded_page() {
    let _serial = serial();
    let run = Run::new();
    for broken in [Reply::Silent, Reply::Drop] {
        let (addr, paths) = server(move |path| {
            if path == "/" {
                page("red", "<script>onload=()=>fetch('/api')</script>")
            } else {
                broken.clone()
            }
        });
        run.capture(&local_app(addr)).result.expect("capture");
        assert_eq!(paths.try_recv(), Ok("/".to_owned()));
        assert_eq!(paths.try_recv(), Ok("/api".to_owned()));
    }
}

/// O nome responde público e, na segunda consulta, um endereço local.
#[test]
fn a_reload_the_proxy_refuses_is_an_error_page_and_not_a_capture() {
    let _serial = serial();
    let reload = "<script>onload=()=>setTimeout(()=>location.reload(),100)</script>";
    let (addr, _) = server(move |_| page("red", reload));
    let fake = Fake::default()
        .dns("site.test", &[&["93.184.216.34"], &["127.0.0.1"]])
        .to(addr);
    let target = Target::public("http://site.test/").expect("target");
    let report = capture_with(&target, &CaptureOptions::default(), Run::new().config(fake));
    assert_eq!(report.result, Err(CaptureError::Blocked));
}

#[test]
fn a_reload_that_gets_no_answer_is_an_error_page_and_not_a_capture() {
    let _serial = serial();
    let asked = std::sync::atomic::AtomicBool::new(false);
    let (addr, _) = server(move |_| {
        if asked.swap(true, std::sync::atomic::Ordering::SeqCst) {
            Reply::Drop
        } else {
            page(
                "red",
                "<script>onload=()=>setTimeout(()=>location.reload(),100)</script>",
            )
        }
    });
    assert_eq!(
        Run::new().capture(&local_app(addr)).result,
        Err(CaptureError::NotConnected)
    );
}

#[test]
fn requests_past_the_record_are_counted_only_when_refused() {
    let _serial = serial();
    let (other, _) = server(|_| page("red", ""));
    let (addr, _) = server(move |path| {
        if path == "/" {
            // Primeiro muitos liberados; o barrado só no `onload`, já com o registro cheio.
            let mut extra: String = (0..40).map(|i| format!("<img src=/{i}.png>")).collect();
            extra.push_str(&format!(
                "<script>onload=()=>new Image().src='http://{other}/x.png'</script>"
            ));
            page("white", &extra)
        } else {
            page("red", "")
        }
    });
    let run = Run::new();
    let mut config = run.config(SystemNet);
    // Cabem o teste positivo e a página; as imagens passam do teto.
    config.limits.log = 25;
    let report = capture_with(&local_app(addr), &run.options, config);
    assert_eq!(report.result.expect("capture").blocked, 1);
}

#[test]
fn an_address_without_a_page_is_not_loaded() {
    let _serial = serial();
    for answer in [
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: \
         attachment\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx",
        "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n",
    ] {
        let (addr, _) = server(move |_| Reply::Raw(answer));
        let run = Run::new();
        assert_eq!(
            run.capture(&local_app(addr)).result,
            Err(CaptureError::NotLoaded),
            "{answer}"
        );
        run.assert_clean();
    }
}

#[test]
fn a_slow_redirect_by_script_is_waited_for() {
    let _serial = serial();
    let (addr, _) = server(|path| {
        if path == "/" {
            page(
                "white",
                "<script>onload=()=>setTimeout(()=>location='/next',100)</script>",
            )
        } else {
            Reply::Slow(
                "<!doctype html><link rel=icon href=data:,><body style=background:blue>".to_owned(),
            )
        }
    });
    let (blue, _) = server(|_| page("blue", ""));
    let shot = |addr| {
        let report = Run::new().capture(&local_app(addr));
        report.result.expect("capture").png
    };
    assert_eq!(shot(addr), shot(blue));
}

#[test]
fn a_slow_redirect_by_script_to_another_site_is_waited_for() {
    let _serial = serial();
    let (addr, _) = server(|path| match path {
        "/" => page(
            "white",
            "<script>onload=()=>setTimeout(()=>location='http://outro.test/next',100)</script>",
        ),
        "/next" => Reply::Slow(
            "<!doctype html><link rel=icon href=data:,><body style=background:blue>".to_owned(),
        ),
        _ => page("blue", ""),
    });
    let shot = |url: &str| {
        let fake = Fake::default()
            .dns("site.test", &[&["93.184.216.34"]])
            .dns("outro.test", &[&["93.184.216.35"]])
            .to(addr);
        let target = Target::public(url).expect("target");
        let report = capture_with(&target, &CaptureOptions::default(), Run::new().config(fake));
        report.result.expect(url).png
    };
    assert_eq!(shot("http://site.test/"), shot("http://outro.test/plain"));
}

#[test]
fn a_page_that_never_finishes_hits_the_deadline_and_the_browser_dies() {
    let _serial = serial();
    let (endless, _) = server(|path| {
        if path == "/" {
            Reply::Endless
        } else {
            page("red", "")
        }
    });
    let (looping, _) = server(|_| page("red", "<script>for(;;){}</script>"));
    for addr in [endless, looping] {
        let scripts = Dir::new();
        let seen = scripts.0.join("keylog");
        let mut run = Run::new();
        run.executable = launcher(
            &scripts,
            &format!("printf %s \"$SSLKEYLOGFILE\" > {}", seen.display()),
            "",
        );
        run.deadline = Duration::from_secs(8);
        let profiles = run.profiles.0.clone();
        let watcher = thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(8);
            while Instant::now() < until {
                if processes(&profiles) > 0 {
                    return true;
                }
                thread::sleep(Duration::from_millis(100));
            }
            false
        });
        let started = Instant::now();
        assert_eq!(
            run.capture(&local_app(addr)).result,
            Err(CaptureError::Browser)
        );
        assert!(started.elapsed() < Duration::from_secs(30));
        assert!(watcher.join().expect("watcher"), "never saw the browser");
        assert_eq!(fs::read_to_string(&seen).ok().as_deref(), Some("/dev/null"));
        run.assert_clean();
    }
}

/// Captura um app local com este corpo em `/` e devolve o relatório e os caminhos pedidos.
fn shot_of(run: &Run, body: &str) -> (Report, Vec<String>) {
    let body = body.to_owned();
    let (addr, paths) = server(move |path| {
        if path == "/" {
            page("white", &body)
        } else {
            page("red", "")
        }
    });
    let report = run.capture(&local_app(addr));
    (report, paths.try_iter().collect())
}

/// Um print que tem de sair.
fn png(run: &Run, body: &str) -> (Vec<u8>, bool) {
    let capture = shot_of(run, body).0.result.expect("capture");
    (capture.png, capture.height_capped)
}

fn sized(width: u32, height: u32) -> Run {
    let mut run = Run::new();
    run.options = CaptureOptions::new(width, height).expect("viewport");
    run
}

fn whole_page() -> Run {
    let mut run = Run::new();
    run.options = run.options.full_page();
    run
}

fn blocks(heights: &[(&str, &str)]) -> String {
    let divs: String = heights
        .iter()
        .map(|(height, color)| format!("<div style=height:{height};background:{color}></div>"))
        .collect();
    format!("<style>body{{margin:0}}</style>{divs}")
}

/// O que a página vê: tamanho, orientação e toque.
const PROBE: &str = "<script>onload=()=>fetch('/see?'+[innerWidth+'x'+innerHeight,\
    screen.orientation.type,matchMedia('(pointer: coarse)').matches,'ontouchstart' in window,\
    navigator.maxTouchPoints].join())</script>";

#[test]
fn the_page_sees_the_chosen_screen_and_no_touch() {
    let _serial = serial();
    for (run, size_of, seen) in [
        (
            Run::new(),
            (1280, 800),
            "/see?1280x800,landscape-primary,false,false,0",
        ),
        (
            sized(390, 844),
            (390, 844),
            "/see?390x844,portrait-primary,false,false,0",
        ),
    ] {
        let (report, paths) = shot_of(&run, PROBE);
        assert_eq!(size(&report.result.expect("capture").png), size_of);
        assert!(paths.iter().any(|p| p == seen), "{paths:?}");
        run.assert_clean();
    }
}

#[test]
fn the_whole_page_is_captured_only_when_asked() {
    let _serial = serial();
    let tall = blocks(&[("3000.5px", "blue")]);
    let (visible, capped) = png(&Run::new(), &tall);
    assert_eq!((size(&visible), capped), ((1280, 800), false));
    let (whole, capped) = png(&whole_page(), &tall);
    assert_eq!((size(&whole), capped), ((1280, 3001), false));
    // Mais larga que a tela: a largura é a pedida.
    let wide = "<div style=width:3000px;height:900px></div>";
    let (whole, _) = png(
        &whole_page(),
        &format!("<style>body{{margin:0}}</style>{wide}"),
    );
    assert_eq!(size(&whole), (1280, 900));
}

#[test]
fn a_block_as_tall_as_the_screen_does_not_stretch_on_the_whole_page() {
    let _serial = serial();
    let shot = |first| {
        let body = blocks(&[(first, "red"), ("2000px", "blue")]);
        png(&whole_page(), &body).0
    };
    let relative = shot("100vh");
    let fixed = shot("800px");
    assert_eq!(size(&relative), (1280, 2800));
    assert_eq!(relative, fixed);
}

#[test]
fn a_page_taller_than_the_cap_is_cut_and_says_so() {
    let _serial = serial();
    for (height, expected) in [("16384px", false), ("16385px", true)] {
        let (shot, capped) = png(&whole_page(), &blocks(&[(height, "blue")]));
        assert_eq!((size(&shot), capped), ((1280, 16384), expected), "{height}");
    }
    // Há conteúdo de verdade perto do teto: o que está em 16000 aparece.
    let near = |color| {
        let body = blocks(&[("16000px", "white"), ("4000px", color)]);
        png(&whole_page(), &body).0
    };
    assert_ne!(near("red"), near("blue"));
}

/// Uma página de 3000 px que muda de altura no `resize` que o próprio print dispara.
#[test]
fn a_page_that_grows_while_it_is_printed_is_printed_again() {
    let _serial = serial();
    for (grown, size_of, capped) in [
        ("5000px", (1280, 5000), false),
        ("20000px", (1280, 16384), true),
    ] {
        let body = format!(
            "<style>body{{margin:0}}</style><div id=d style=height:3000px;background:blue></div>\
             <script>addEventListener('resize',()=>d.style.height='{grown}')</script>"
        );
        let (shot, said) = png(&whole_page(), &body);
        assert_eq!((size(&shot), said), (size_of, capped), "{grown}");
    }
}

#[test]
fn the_whole_page_of_a_slow_redirect_by_script_is_the_destination() {
    let _serial = serial();
    let (addr, _) = server(|path| {
        if path == "/" {
            page(
                "white",
                "<script>onload=()=>setTimeout(()=>location='/next',100)</script>",
            )
        } else {
            Reply::Slow(
                "<!doctype html><link rel=icon href=data:,><body style=margin:0>\
                 <div style=height:3000px;background:blue></div>"
                    .to_owned(),
            )
        }
    });
    let capture = whole_page().capture(&local_app(addr)).result;
    assert_eq!(size(&capture.expect("capture").png), (1280, 3000));
}

/// Um prerender é uma página para o protocolo, e não é uma janela que o site abriu.
#[test]
fn a_prerendered_page_is_not_a_new_window() {
    let _serial = serial();
    let (addr, paths) = server(|path| match path {
        "/" => page(
            "white",
            "<script type=speculationrules>{\"prerender\":[{\"source\":\"list\",\
             \"urls\":[\"/next\"],\"eagerness\":\"immediate\"}]}</script>",
        ),
        // Um prefetch só pediria `/next`; o documento tem de rodar como prerender.
        "/next" => page(
            "red",
            "<script>fetch('/alive?'+document.prerendering)</script>",
        ),
        _ => page("red", ""),
    });
    let report = Run::new().capture(&local_app(addr));
    let paths: Vec<String> = paths.try_iter().collect();
    assert!(paths.iter().any(|p| p == "/alive?true"), "{paths:?}");
    report.result.expect("capture");
}

#[test]
fn a_window_opened_by_a_click_refuses_the_capture() {
    let _serial = serial();
    let button = "<button style=position:absolute;left:0;top:0;width:200px;height:100px \
                  onclick=\"window.open('/pop')\">a</button>";
    let link = "<a style=position:absolute;left:0;top:0;width:200px;height:100px href=/pop \
                target=_blank>b</a>";
    for body in [button, link] {
        let mut run = Run::new();
        run.click = Some((50.0, 50.0));
        let (report, paths) = shot_of(&run, body);
        assert!(paths.iter().any(|p| p == "/pop"), "{paths:?}");
        assert_eq!(report.result, Err(CaptureError::NewWindow), "{body}");
        run.assert_clean();
    }
}

#[test]
fn a_window_asked_without_a_click_does_not_open() {
    let _serial = serial();
    let script = "<script>fetch('/opened?'+(window.open('/pop')===null))</script>";
    let (report, paths) = shot_of(&Run::new(), script);
    report.result.expect("capture");
    assert!(paths.iter().any(|p| p == "/opened?true"), "{paths:?}");
    assert!(!paths.iter().any(|p| p == "/pop"), "{paths:?}");
}

#[test]
fn permissions_the_browser_grants_without_asking_are_denied() {
    let _serial = serial();
    let script = "<script>onload=()=>Promise.all(['accelerometer','gyroscope','magnetometer',\
        'background-sync','payment-handler','screen-wake-lock','geolocation','notifications',\
        'camera','microphone']\
        .map(name=>navigator.permissions.query({name}).then(p=>p.state)))\
        .then(states=>fetch('/perm?'+states))</script>";
    let (report, paths) = shot_of(&Run::new(), script);
    report.result.expect("capture");
    let denied = "/perm?denied,denied,denied,denied,denied,denied,denied,denied,denied,denied";
    assert!(paths.iter().any(|p| p == denied), "{paths:?}");
}

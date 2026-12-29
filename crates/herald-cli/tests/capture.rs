//! `herald capture` por processo filho, com o navegador de verdade e um servidor local.

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

static NEXT: AtomicUsize = AtomicUsize::new(0);
static SERIAL: Mutex<()> = Mutex::new(());

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("herald-shot-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn server(body: String) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let body = body.clone();
            thread::spawn(move || {
                let mut buffer = [0_u8; 4096];
                if matches!(stream.read(&mut buffer), Ok(1..)) {
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\
                         Content-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
        }
    });
    addr
}

fn herald(args: &[&str]) -> Output {
    let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    Command::new(env!("CARGO_BIN_EXE_herald"))
        .args(args)
        .output()
        .expect("run herald")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("UTF-8")
}

fn path(dir: &Dir, name: &str) -> String {
    dir.0.join(name).to_str().expect("UTF-8").to_owned()
}

#[test]
fn wrong_usage_exits_64_with_both_lines() {
    for args in [
        &["capture"][..],
        &["capture", "http://a.test"],
        &["capture", "http://a.test", "--app-local"],
        &["capture", "http://a.test", "--app-local", "--app-local"],
        &["capture", "http://a.test", "a.png", "--local"],
    ] {
        let output = herald(args);
        assert_eq!(output.status.code(), Some(64), "{args:?}");
        assert_eq!(
            text(&output.stderr),
            "uso: herald scan <pasta>\nuso: herald capture <url> <saida.png> [--app-local] \
             [--viewport LxA] [--full-page]\n"
        );
    }
}

#[test]
fn an_invalid_viewport_exits_2_and_writes_nothing() {
    let dir = Dir::new();
    let out = path(&dir, "a.png");
    let output = herald(&["capture", "http://a.test", &out, "--viewport", "100x100"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        text(&output.stderr),
        "herald: viewport inválido; use LARGURAxALTURA, de 200x200 a 3840x2160\n"
    );
    assert_eq!(fs::read_dir(&dir.0).expect("dir").count(), 0);
}

/// Largura e altura no cabeçalho do PNG.
fn size(out: &str) -> (u32, u32) {
    let png = fs::read(out).expect("png");
    let at = |i: usize| u32::from_be_bytes(png[i..i + 4].try_into().expect("IHDR"));
    (at(16), at(20))
}

#[test]
fn the_screen_and_the_whole_page_come_from_the_options() {
    let dir = Dir::new();
    let url = format!(
        "http://{}/",
        server("<style>body{margin:0}</style><div style=height:20000px></div>".to_owned())
    );
    let visible = path(&dir, "a.png");
    let output = herald(&[
        "capture",
        &url,
        &visible,
        "--viewport",
        "390x844",
        "--app-local",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stderr), "");
    assert_eq!(size(&visible), (390, 844));
    let whole = path(&dir, "b.png");
    let output = herald(&[
        "capture",
        &url,
        &whole,
        "--full-page",
        "--viewport",
        "390x844",
        "--app-local",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stderr),
        "herald: aviso: a página é mais alta que 16384 px; o print foi cortado\n"
    );
    assert_eq!(size(&whole), (390, 16384));
}

#[test]
fn the_url_is_checked_before_the_viewport_and_the_viewport_before_the_output() {
    let dir = Dir::new();
    let out = path(&dir, "a.png");
    fs::write(&out, "mine").expect("write");
    for (url, message) in [
        (
            "a.test",
            "URL inválida; use um endereço http:// ou https://",
        ),
        (
            "http://a.test",
            "viewport inválido; use LARGURAxALTURA, de 200x200 a 3840x2160",
        ),
    ] {
        let output = herald(&["capture", url, &out, "--viewport", "1x1"]);
        assert_eq!(output.status.code(), Some(2), "{url}");
        assert_eq!(text(&output.stderr), format!("herald: {message}\n"));
    }
}

#[test]
fn an_invalid_url_exits_2() {
    let dir = Dir::new();
    let out = path(&dir, "a.png");
    for url in ["ftp://a.test", "a.test", "http://u@a.test/"] {
        let output = herald(&["capture", url, &out]);
        assert_eq!(output.status.code(), Some(2), "{url}");
        assert_eq!(
            text(&output.stderr),
            "herald: URL inválida; use um endereço http:// ou https://\n"
        );
    }
}

#[test]
fn an_existing_output_is_not_touched() {
    let dir = Dir::new();
    let out = path(&dir, "a.png");
    fs::write(&out, "mine").expect("write");
    let output = herald(&["capture", "http://a.test", &out]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        text(&output.stderr),
        format!(
            "herald: o arquivo de saída já existe; escolha outro nome: \u{2068}{out}\u{2069}\n"
        )
    );
    assert_eq!(fs::read_to_string(&out).expect("read"), "mine");
}

#[test]
fn a_local_app_is_saved_for_the_owner_only() {
    let dir = Dir::new();
    let out = path(&dir, "a.png");
    let url = format!("http://{}/", server("<body>ok".to_owned()));
    let output = herald(&["capture", &url, &out, "--app-local"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        format!("herald: captura gravada em \u{2068}{out}\u{2069}\n")
    );
    assert_eq!(text(&output.stderr), "");
    assert!(fs::read(&out).expect("png").starts_with(b"\x89PNG"));
    let mode = fs::metadata(&out).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(fs::read_dir(&dir.0).expect("dir").count(), 1);
}

#[test]
fn blocked_requests_are_warned_and_a_refusal_writes_nothing() {
    let dir = Dir::new();
    let out = path(&dir, "a.png");
    let other = server("x".to_owned());
    let url = format!(
        "http://{}/",
        server(format!("<img src=http://{other}/a.png>"))
    );
    let refused = herald(&["capture", &url, &out]);
    assert_eq!(refused.status.code(), Some(5));
    assert_eq!(
        text(&refused.stderr),
        "herald: destino não permitido: é um endereço local; se for um app seu, repita com \
         --app-local\n"
    );
    assert_eq!(fs::read_dir(&dir.0).expect("dir").count(), 0);
    let output = herald(&["capture", &url, &out, "--app-local"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stderr),
        "herald: aviso: 1 pedidos da página foram barrados; o print pode estar incompleto\n"
    );
}

#[test]
fn a_folder_that_cannot_be_written_exits_74() {
    let dir = Dir::new();
    let out = path(&dir, "a.png");
    let url = format!("http://{}/", server("ok".to_owned()));
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o500)).expect("chmod");
    let output = herald(&["capture", &url, &out, "--app-local"]);
    assert_eq!(output.status.code(), Some(74));
    assert_eq!(
        text(&output.stderr),
        format!("herald: não consegui gravar o arquivo; confira a pasta: \u{2068}{out}\u{2069}\n")
    );
}

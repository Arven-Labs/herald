//! `herald scan` por processo filho (ADR 0006, "Comando" e "Códigos de saída"): o código de saída,
//! o que vai para stdout e o que vai para stderr são o contrato. Sem crate de fixture (a
//! `tempfile` não foi aprovada): pasta temporária própria, apagada no fim.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let p = std::env::temp_dir().join(format!(
                "herald-cli-test-{}-{n}-{nanos:x}",
                std::process::id()
            ));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("criar a pasta do teste {}: {e}", p.display()),
            }
        }
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().expect("pai")).expect("criar a pasta pai");
        fs::write(p, bytes).expect("gravar");
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn herald(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_herald"))
        .args(args)
        .output()
        .expect("rodar o herald")
}

fn scan(path: &Path) -> Output {
    herald(&[OsStr::new("scan"), path.as_os_str()])
}

fn code(o: &Output) -> Option<i32> {
    o.status.code()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).expect("stdout é UTF-8")
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).expect("stderr é UTF-8")
}

#[test]
fn a_complete_scan_exits_0_and_prints_the_resolved_root_and_the_lists() {
    let d = Dir::new();
    d.write("README.md", b"hello");
    d.write("src/main.rs", b"fn main(){}");
    let o = scan(&d.0);
    let root = fs::canonicalize(&d.0).expect("canonicalizar");
    assert_eq!(code(&o), Some(0), "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert_eq!(
        out.lines().next(),
        Some(format!("raiz: {}", root.display()).as_str())
    );
    assert!(out.contains("\nREADME.md\tpermitido\t5\n"), "{out}");
    assert!(
        out.contains("\nsrc/main.rs\tignorado: fora da lista\t11\n"),
        "{out}"
    );
    assert!(out.contains("\n== prompt ==\nREADME.md\t5\n"), "{out}");
    assert!(
        out.ends_with("varredura\tcompleta (não quer dizer seguro para enviar)\n"),
        "{out}"
    );
    assert_eq!(stderr(&o), "");
}

#[test]
fn a_missing_root_and_a_file_as_root_exit_2_with_nothing_on_stdout() {
    let d = Dir::new();
    d.write("arquivo.md", b"x");
    let missing = scan(&d.0.join("nao-existe"));
    let file = scan(&d.0.join("arquivo.md"));
    assert_eq!([code(&missing), code(&file)], [Some(2), Some(2)]);
    assert_eq!(stdout(&missing), "");
    assert_eq!(stdout(&file), "");
    assert!(
        stderr(&missing).contains("nao-existe"),
        "{}",
        stderr(&missing)
    );
    assert!(stderr(&file).contains("arquivo.md"), "{}", stderr(&file));
}

#[test]
fn a_hostile_root_name_is_escaped_on_stderr_and_on_stdout() {
    let bad = scan(Path::new(OsStr::from_bytes(b"/nao/existe/\x1b[31m\xff")));
    assert_eq!(code(&bad), Some(2));
    let err = stderr(&bad);
    assert_eq!(
        err,
        "herald: a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem \
acesso): \u{2068}/nao/existe/\\u{1b}[31m\\xff\u{2069}\n"
    );
    assert!(!err.contains('\u{1b}'), "ESC cru no stderr: {err:?}");

    let d = Dir::new();
    d.write("x\u{1b}[2J/README.md", b"x");
    let o = scan(&d.0.join("x\u{1b}[2J"));
    assert_eq!(code(&o), Some(0), "stderr: {}", stderr(&o));
    let first = stdout(&o).lines().next().expect("cabeçalho").to_string();
    assert!(first.ends_with("/x\\u{1b}[2J"), "{first:?}");
    assert!(!stdout(&o).contains('\u{1b}'), "ESC cru no stdout");
}

#[test]
fn bidi_letters_in_a_missing_root_stay_inside_the_isolate() {
    let path = Path::new("/nao/existe/\u{2068}שלום\u{202e}\u{2066}\u{2069}/a");
    let bad = scan(path);
    assert_eq!(code(&bad), Some(2));
    assert_eq!(stdout(&bad), "");
    let err = stderr(&bad);
    assert_eq!(
        err,
        "herald: a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem \
acesso): \u{2068}/nao/existe/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}\n"
    );
    assert_eq!(err.matches('\u{2068}').count(), 1);
    assert_eq!(err.matches('\u{2069}').count(), 1);
    assert!(
        !err.contains('\u{202e}'),
        "controle bidi cru no stderr: {err:?}"
    );
}

#[test]
fn a_symlink_root_with_or_without_a_trailing_slash_is_scanned_and_the_target_is_shown() {
    let d = Dir::new();
    d.write("real/README.md", b"x");
    symlink(d.0.join("real"), d.0.join("link")).expect("symlink");
    let target = fs::canonicalize(d.0.join("real")).expect("canonicalizar");
    let want = format!("raiz: {}", target.display());
    let plain = scan(&d.0.join("link"));
    let slash = herald(&[
        OsStr::new("scan"),
        OsStr::new(&format!("{}/", d.0.join("link").display())),
    ]);
    assert_eq!([code(&plain), code(&slash)], [Some(0), Some(0)]);
    assert_eq!(stdout(&plain).lines().next(), Some(want.as_str()));
    assert_eq!(stdout(&slash).lines().next(), Some(want.as_str()));
}

#[test]
fn a_symlink_above_the_root_is_followed_and_the_header_shows_the_real_path() {
    let d = Dir::new();
    d.write("real/proj/README.md", b"x");
    symlink(d.0.join("real"), d.0.join("link")).expect("symlink");
    let target = fs::canonicalize(d.0.join("real/proj")).expect("canonicalizar");
    let o = scan(&d.0.join("link/proj"));
    assert_eq!(code(&o), Some(0), "stderr: {}", stderr(&o));
    assert_eq!(
        stdout(&o).lines().next(),
        Some(format!("raiz: {}", target.display()).as_str())
    );
}

#[test]
fn an_unusable_gitignore_exits_4_and_is_named() {
    let d = Dir::new();
    d.write("README.md", b"x");
    d.write("elsewhere", b"x\n");
    d.write("sub/README.md", b"x");
    symlink(d.0.join("elsewhere"), d.0.join("sub/.gitignore")).expect("symlink");
    let o = scan(&d.0);
    assert_eq!(code(&o), Some(4), "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(
        out.contains("\n.gitignore não lido por inteiro\tsub/.gitignore\n"),
        "{out}"
    );
    assert!(
        out.contains("\nREADME.md\tpermitido\t1\n"),
        "listagem presente: {out}"
    );
    assert!(
        out.ends_with("rodar de novo só muda se a causa for corrigida)\n"),
        "{out}"
    );
}

#[test]
fn a_ceiling_exits_3_with_no_list() {
    let d = Dir::new();
    d.write("README.md", b"x");
    // Premissa da precedência 3 sobre 4: um `.gitignore` inutilizável (symlink), lido ANTES do
    // aborto, já deixaria a varredura incompleta (4). Sem isso o teste não provaria a precedência.
    d.write("elsewhere", b"x\n");
    symlink(d.0.join("elsewhere"), d.0.join(".gitignore")).expect("symlink");
    // 17 `.gitignore` de 65 KiB: cada um passa do teto por arquivo (64 KiB), e a soma passa de 1 MiB.
    for i in 0..17 {
        d.write(&format!("d{i}/.gitignore"), &vec![b'#'; 65 * 1024]);
    }
    let o = scan(&d.0);
    assert_eq!(code(&o), Some(3), "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(
        out.ends_with("== resumo ==\nvarredura\tteto excedido: bytes de .gitignore\n"),
        "{out}"
    );
    assert!(!out.contains("== usuário =="), "lista parcial: {out}");
    assert!(!out.contains("README.md"), "lista parcial: {out}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_write_error_on_stdout_exits_74_and_never_looks_like_a_complete_listing() {
    // `/dev/full` aceita o `open` e recusa toda escrita com ENOSPC (Linux; o herald-core só
    // compila em Unix e a ADR 0006 fixa Linux). Antes, o erro era engolido e o código era 0.
    let d = Dir::new();
    d.write("README.md", b"x");
    let full = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("abrir /dev/full");
    let o = Command::new(env!("CARGO_BIN_EXE_herald"))
        .arg("scan")
        .arg(&d.0)
        .stdout(full)
        .output()
        .expect("rodar o herald");
    assert_eq!(code(&o), Some(74), "stderr: {}", stderr(&o));
    assert!(
        stderr(&o).contains("não foi possível escrever a listagem"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn a_closed_pipe_on_stdout_keeps_the_scan_exit_code() {
    // O leitor fecha o cano logo depois de o processo nascer (como `| head -0`). A saída passa
    // muito do buffer do cano (64 KiB no Linux), então a escrita bloqueia até o leitor sumir e
    // termina em EPIPE, qualquer que seja a ordem: o código é o da varredura (0), nunca 74 nem 101.
    let d = Dir::new();
    d.write("README.md", b"x");
    for i in 0..1500 {
        // `.rs`: fora da lista de permissão, para não passar do teto de 1.000 arquivos permitidos.
        d.write(&format!("src/{}{i}.rs", "n".repeat(80)), b"x");
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_herald"))
        .arg("scan")
        .arg(&d.0)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("rodar o herald");
    drop(child.stdout.take());
    let status = child.wait().expect("esperar o herald");
    assert_eq!(status.code(), Some(0));
}

#[test]
fn wrong_usage_exits_64_with_the_usage_on_stderr_and_nothing_on_stdout() {
    let d = Dir::new();
    let cases: [&[&str]; 4] = [&[], &["scan"], &["scan", "a", "b"], &["analisar", "x"]];
    let mut wrong = Vec::new();
    for args in cases {
        let os: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let o = herald(&os);
        let ok = code(&o) == Some(64)
            && stdout(&o).is_empty()
            && stderr(&o).contains("uso: herald scan <pasta>");
        if !ok {
            wrong.push(format!(
                "{args:?}: código {:?}, stderr {:?}",
                code(&o),
                stderr(&o)
            ));
        }
    }
    drop(d);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

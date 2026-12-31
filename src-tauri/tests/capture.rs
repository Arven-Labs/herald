//! Contrato da captura na casca (fatia 5c-3, ADR 0012): validação antes do seletor, recusa de
//! destino existente antes de capturar, gravação do PNG, textos e avisos. O seletor e a captura
//! são injetados: roda no CI sem janela e sem Chromium.

use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use herald_app_lib::capture::{
    capture_with, exists_text, leftover_text, refusal_text, run_blocking, title_for,
    write_failed_text, CaptureGuard, CaptureInput, CaptureReply, CAPTURE_FILE_NAME, CAPTURE_TITLE,
};
use herald_capture::{Capture, CaptureError, CaptureOptions, Report, Target};
use herald_core::escape::escape;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "herald-shell-capture-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("pasta temporária");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn input(url: &str) -> CaptureInput {
    CaptureInput {
        url: url.to_owned(),
        local_app: false,
        width: 1280,
        height: 800,
        full_page: false,
    }
}

fn png(bytes: &[u8]) -> Report {
    Report {
        result: Ok(Capture {
            png: bytes.to_vec(),
            blocked: 0,
            height_capped: false,
        }),
        leftover: None,
    }
}

fn failed(error: CaptureError) -> Report {
    Report {
        result: Err(error),
        leftover: None,
    }
}

/// Chama `capture_with` com um seletor fixo e uma captura que devolve `report`; conta as chamadas.
fn run(
    guard: &CaptureGuard,
    input: &CaptureInput,
    destination: Option<&Path>,
    report: Report,
) -> (CaptureReply, usize, usize) {
    let picks = Cell::new(0);
    let captures = Cell::new(0);
    let reply = capture_with(
        guard,
        input,
        |_target| {
            picks.set(picks.get() + 1);
            destination.map(Path::to_path_buf)
        },
        |_target, _options| {
            captures.set(captures.get() + 1);
            report
        },
    );
    (reply, picks.get(), captures.get())
}

#[test]
fn an_invalid_url_is_refused_before_the_picker() {
    let dir = TempDir::new();
    let guard = CaptureGuard::default();
    for url in [
        "",
        "ftp://exemplo.test/",
        "http://ana:senha@exemplo.test/",
        "http://[::1",
        "não é url",
        "http://exemplo.test:99999/",
    ] {
        let (reply, picks, captures) = run(
            &guard,
            &input(url),
            Some(&dir.path().join("a.png")),
            png(b"x"),
        );
        assert_eq!(
            reply,
            CaptureReply::Refused {
                text: "URL inválida; use um endereço http:// ou https:// sem usuário ou senha"
                    .to_owned(),
                warnings: Vec::new(),
            },
            "{url}"
        );
        assert_eq!((picks, captures), (0, 0), "{url}");
    }
}

#[test]
fn the_public_target_and_the_options_reach_the_capture() {
    let dir = TempDir::new();
    let out = dir.path().join("captura.png");
    let guard = CaptureGuard::default();
    let mut input = input("https://exemplo.test/loja?x=1");
    input.width = 390;
    input.height = 844;
    let picked = Cell::new(0);
    let target_seen: RefCell<Option<Target>> = RefCell::new(None);
    let options_seen: RefCell<Option<CaptureOptions>> = RefCell::new(None);
    let reply = capture_with(
        &guard,
        &input,
        |_target| {
            picked.set(picked.get() + 1);
            Some(out.clone())
        },
        |target, options| {
            target_seen.replace(Some(target.clone()));
            options_seen.replace(Some(*options));
            png(b"\x89PNG")
        },
    );

    assert_eq!(picked.get(), 1);
    assert_eq!(
        target_seen.into_inner(),
        Some(Target::public("https://exemplo.test/loja?x=1").expect("alvo"))
    );
    assert_eq!(
        options_seen.into_inner(),
        Some(CaptureOptions::new(390, 844).expect("opções"))
    );
    assert_eq!(
        reply,
        CaptureReply::Captured {
            path: escape(out.as_os_str().as_bytes()),
            warnings: Vec::new(),
        }
    );
    assert_eq!(fs::read(&out).expect("ler"), b"\x89PNG");
}

#[test]
fn the_local_app_target_and_full_page_are_applied() {
    let dir = TempDir::new();
    let out = dir.path().join("captura.png");
    let guard = CaptureGuard::default();
    let mut input = input("http://127.0.0.1:3000/");
    input.local_app = true;
    input.full_page = true;
    let target_seen: RefCell<Option<Target>> = RefCell::new(None);
    let options_seen: RefCell<Option<CaptureOptions>> = RefCell::new(None);
    let reply = capture_with(
        &guard,
        &input,
        |_target| Some(out.clone()),
        |target, options| {
            target_seen.replace(Some(target.clone()));
            options_seen.replace(Some(*options));
            png(b"x")
        },
    );

    assert!(matches!(reply, CaptureReply::Captured { .. }));
    let local = Target::local_app("http://127.0.0.1:3000/").expect("alvo local");
    let public = Target::public("http://127.0.0.1:3000/").expect("alvo público");
    assert_eq!(target_seen.borrow().as_ref(), Some(&local));
    assert_ne!(target_seen.borrow().as_ref(), Some(&public));
    assert_eq!(
        options_seen.into_inner(),
        Some(CaptureOptions::new(1280, 800).expect("opções").full_page())
    );
}

#[test]
fn a_viewport_outside_the_limits_is_refused_before_the_picker() {
    let dir = TempDir::new();
    let guard = CaptureGuard::default();
    let text = "largura ou altura inválida; use largura de 200 a 3840 px e altura de 200 a 2160 px";
    for (width, height) in [
        (199, 800),
        (800, 199),
        (3841, 800),
        (800, 2161),
        (0, 800),
        (800, 0),
        (4_294_967_296, 800),
        (800, u64::MAX),
    ] {
        let mut input = input("https://exemplo.test/");
        input.width = width;
        input.height = height;
        let (reply, picks, captures) =
            run(&guard, &input, Some(&dir.path().join("a.png")), png(b"x"));
        assert_eq!(
            reply,
            CaptureReply::Refused {
                text: text.to_owned(),
                warnings: Vec::new(),
            },
            "{width}x{height}"
        );
        assert_eq!((picks, captures), (0, 0), "{width}x{height}");
    }
    for (width, height) in [(200, 200), (3840, 2160)] {
        let mut input = input("https://exemplo.test/");
        input.width = width;
        input.height = height;
        let out = dir.path().join(format!("ok-{width}-{height}.png"));
        let (reply, _picks, captures) = run(&guard, &input, Some(&out), png(b"x"));
        assert!(
            matches!(reply, CaptureReply::Captured { .. }),
            "{width}x{height}"
        );
        assert_eq!(captures, 1, "{width}x{height}");
    }
}

#[test]
fn an_invalid_url_wins_over_an_invalid_viewport() {
    let mut input = input("ftp://exemplo.test/");
    input.width = 1;
    input.height = 1;
    let (reply, picks, captures) = run(&CaptureGuard::default(), &input, None, png(b"x"));

    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: "URL inválida; use um endereço http:// ou https:// sem usuário ou senha"
                .to_owned(),
            warnings: Vec::new(),
        }
    );
    assert_eq!((picks, captures), (0, 0));
}

#[test]
fn cancelling_the_picker_is_not_an_error_and_captures_nothing() {
    let (reply, picks, captures) = run(
        &CaptureGuard::default(),
        &input("https://exemplo.test/"),
        None,
        png(b"x"),
    );

    assert_eq!(reply, CaptureReply::Cancelled);
    assert_eq!((picks, captures), (1, 0));
}

#[test]
fn a_capture_in_progress_refuses_a_second_call() {
    let guard = CaptureGuard::default();
    let held = guard.try_acquire().expect("primeira captura");
    let (reply, picks, captures) = run(&guard, &input("https://exemplo.test/"), None, png(b"x"));

    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: "já há uma captura em andamento; conclua-a ou cancele o seletor e tente de novo"
                .to_owned(),
            warnings: Vec::new(),
        }
    );
    assert_eq!((picks, captures), (0, 0));
    drop(held);
    let (reply, _, _) = run(&guard, &input("https://exemplo.test/"), None, png(b"x"));
    assert_eq!(reply, CaptureReply::Cancelled);
}

#[test]
fn an_existing_destination_is_refused_before_the_capture() {
    let dir = TempDir::new();
    let existing = dir.path().join("existente.png");
    fs::write(&existing, b"antigo").expect("arquivo");
    let target = dir.path().join("alvo.png");
    fs::write(&target, b"alvo").expect("alvo");
    let link = dir.path().join("link.png");
    symlink(&target, &link).expect("link");
    let dangling = dir.path().join("quebrado.png");
    symlink(dir.path().join("nao-existe.png"), &dangling).expect("link quebrado");
    let folder = dir.path().join("pasta.png");
    fs::create_dir(&folder).expect("pasta");
    let guard = CaptureGuard::default();

    for out in [&existing, &link, &dangling, &folder] {
        let (reply, picks, captures) = run(
            &guard,
            &input("https://exemplo.test/"),
            Some(out),
            png(b"novo"),
        );
        let escaped = escape(out.as_os_str().as_bytes());
        assert_eq!(
            reply,
            CaptureReply::Refused {
                text: format!(
                    "esse caminho já existe; escolha outro nome: \u{2068}{escaped}\u{2069}"
                ),
                warnings: Vec::new(),
            },
            "{out:?}"
        );
        assert_eq!((picks, captures), (1, 0), "{out:?}");
    }
    assert_eq!(fs::read(&existing).expect("ler"), b"antigo");
    assert_eq!(fs::read(&target).expect("ler"), b"alvo");
}

#[test]
fn a_destination_created_during_the_capture_is_refused_by_the_write() {
    let dir = TempDir::new();
    let out = dir.path().join("corrida.png");
    let reply = capture_with(
        &CaptureGuard::default(),
        &input("https://exemplo.test/"),
        |_target| Some(out.clone()),
        |_target, _options| {
            fs::write(&out, b"antigo").expect("criar durante a captura");
            png(b"novo")
        },
    );

    let escaped = escape(out.as_os_str().as_bytes());
    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: format!("esse caminho já existe; escolha outro nome: \u{2068}{escaped}\u{2069}"),
            warnings: Vec::new(),
        }
    );
    assert_eq!(fs::read(&out).expect("ler"), b"antigo");
    let names: Vec<String> = fs::read_dir(dir.path())
        .expect("ler pasta")
        .map(|entry| {
            entry
                .expect("entrada")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, ["corrida.png"]);
}

#[test]
fn the_existing_refusal_escapes_the_path() {
    let dir = TempDir::new();
    let out = dir.path().join("a\u{202e}b.png");
    fs::write(&out, b"antigo").expect("arquivo");
    let (reply, _picks, captures) = run(
        &CaptureGuard::default(),
        &input("https://exemplo.test/"),
        Some(&out),
        png(b"novo"),
    );

    let escaped = escape(out.as_os_str().as_bytes());
    assert!(escaped.contains("\\u{202e}"), "{escaped}");
    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: format!("esse caminho já existe; escolha outro nome: \u{2068}{escaped}\u{2069}"),
            warnings: Vec::new(),
        }
    );
    assert_eq!(captures, 0);
}

#[test]
fn a_capture_is_written_owner_only_and_returns_the_escaped_path() {
    let dir = TempDir::new();
    let out = dir.path().join("a\u{202e}b.png");
    let bytes = b"\x89PNG\r\n\x1a\ncorpo";
    let reply = capture_with(
        &CaptureGuard::default(),
        &input("https://exemplo.test/"),
        |_target| Some(out.clone()),
        |_target, _options| png(bytes),
    );

    let escaped = escape(out.as_os_str().as_bytes());
    assert!(escaped.contains("\\u{202e}"), "{escaped}");
    assert_eq!(
        reply,
        CaptureReply::Captured {
            path: escaped,
            warnings: Vec::new(),
        }
    );
    assert_eq!(fs::read(&out).expect("ler"), bytes);
    let mode = fs::metadata(&out).expect("modo").permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    let names: Vec<String> = fs::read_dir(dir.path())
        .expect("ler pasta")
        .map(|entry| {
            entry
                .expect("entrada")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, ["a\u{202e}b.png"]);
}

#[test]
fn a_write_failure_names_the_escaped_path() {
    let dir = TempDir::new();
    let out = dir.path().join("nao-existe").join("a\u{202e}b.png");
    let reply = capture_with(
        &CaptureGuard::default(),
        &input("https://exemplo.test/"),
        |_target| Some(out.clone()),
        |_target, _options| png(b"x"),
    );

    let escaped = escape(out.as_os_str().as_bytes());
    assert!(escaped.contains("\\u{202e}"), "{escaped}");
    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: format!(
                "não consegui gravar o arquivo; confira espaço e permissão da pasta: \u{2068}{escaped}\u{2069}"
            ),
            warnings: Vec::new(),
        }
    );
}

#[test]
fn every_refusal_has_the_approved_text() {
    let cases = [
        (
            CaptureError::NoBrowser,
            "nenhum Chromium ou Chrome encontrado; instale o pacote `chromium`",
        ),
        (
            CaptureError::Policy("/etc/a\tb\u{202e}".into()),
            "captura recusada: não consegui garantir que as políticas do sistema deixam o proxy \
             valer: \u{2068}/etc/a\\u{9}b\\u{202e}\u{2069}",
        ),
        (
            CaptureError::Flag("--x\u{1b}\u{202e}".to_owned()),
            "captura recusada: o navegador não abriu com as flags esperadas: \u{2068}--x\\u{1b}\\u{202e}\u{2069}",
        ),
        (
            CaptureError::ProxyUnproven,
            "captura recusada: não deu para confirmar que o navegador usa o proxy",
        ),
        (
            CaptureError::LocalAddress,
            "destino não permitido: é um endereço local; para capturar um app seu, marque “É um \
             app local” e tente de novo",
        ),
        (
            CaptureError::Blocked,
            "destino não permitido: a página ou o endereço levam a um lugar barrado",
        ),
        (
            CaptureError::NotConnected,
            "não consegui conectar ao destino; o endereço pode estar fora do ar ou a captura não \
             conseguiu usar a rede",
        ),
        (
            CaptureError::Certificate,
            "certificado do site não é confiável; a captura não foi feita",
        ),
        (
            CaptureError::NotLoaded,
            "a página não carregou; confira o endereço",
        ),
        (
            CaptureError::Browser,
            "o navegador não abriu ou a página não terminou de carregar",
        ),
        (
            CaptureError::NewWindow,
            "captura recusada: a página abriu outra janela",
        ),
    ];
    for (error, text) in &cases {
        assert_eq!(refusal_text(error), *text, "{error:?}");
    }

    let dir = TempDir::new();
    let guard = CaptureGuard::default();
    for (error, text) in cases {
        let out = dir.path().join("nao-devia-existir.png");
        let reply = capture_with(
            &guard,
            &input("https://exemplo.test/"),
            |_target| Some(out.clone()),
            |_target, _options| failed(error),
        );
        assert_eq!(
            reply,
            CaptureReply::Refused {
                text: text.to_owned(),
                warnings: Vec::new(),
            }
        );
        assert!(!out.exists());
    }
}

#[test]
fn warnings_come_in_a_fixed_order_and_escape_paths() {
    let dir = TempDir::new();
    let carved = dir.path().join("perfil\u{202e}");
    let leftover_escaped = escape(carved.as_os_str().as_bytes());
    assert!(leftover_escaped.contains("\\u{202e}"));
    let guard = CaptureGuard::default();
    let out = dir.path().join("captura.png");
    let report = Report {
        result: Ok(Capture {
            png: b"x".to_vec(),
            blocked: 2,
            height_capped: true,
        }),
        leftover: Some(carved.clone()),
    };
    let reply = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| Some(out.clone()),
        |_target, _options| report,
    );
    assert_eq!(
        reply,
        CaptureReply::Captured {
            path: escape(out.as_os_str().as_bytes()),
            warnings: vec![
                "2 pedidos da página foram barrados; o print pode estar incompleto".to_owned(),
                "a página é mais alta que 16384 px; o print foi cortado".to_owned(),
                format!(
                    "não consegui apagar o perfil temporário; apague a pasta: \u{2068}{leftover_escaped}\u{2069}"
                ),
            ],
        }
    );

    let clean = dir.path().join("limpa.png");
    let reply = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| Some(clean.clone()),
        |_target, _options| png(b"x"),
    );
    assert_eq!(
        reply,
        CaptureReply::Captured {
            path: escape(clean.as_os_str().as_bytes()),
            warnings: Vec::new(),
        }
    );

    let refused = Report {
        result: Err(CaptureError::Blocked),
        leftover: Some(carved.clone()),
    };
    let not_written = dir.path().join("recusa.png");
    let reply = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| Some(not_written.clone()),
        |_target, _options| refused,
    );
    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: "destino não permitido: a página ou o endereço levam a um lugar barrado"
                .to_owned(),
            warnings: vec![format!(
                "não consegui apagar o perfil temporário; apague a pasta: \u{2068}{leftover_escaped}\u{2069}"
            )],
        }
    );
    assert!(!not_written.exists());
}

#[test]
fn shot_warnings_are_kept_when_the_write_is_refused() {
    let dir = TempDir::new();
    let carved = dir.path().join("perfil\u{202e}");
    let leftover_escaped = escape(carved.as_os_str().as_bytes());
    let expected_warnings = vec![
        "2 pedidos da página foram barrados; o print pode estar incompleto".to_owned(),
        "a página é mais alta que 16384 px; o print foi cortado".to_owned(),
        format!(
            "não consegui apagar o perfil temporário; apague a pasta: \u{2068}{leftover_escaped}\u{2069}"
        ),
    ];
    let shot = || Report {
        result: Ok(Capture {
            png: b"x".to_vec(),
            blocked: 2,
            height_capped: true,
        }),
        leftover: Some(carved.clone()),
    };
    let guard = CaptureGuard::default();

    // A captura rodou, mas a gravação falhou: os avisos daquele print continuam na recusa.
    let missing = dir.path().join("nao-existe").join("captura.png");
    let reply = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| Some(missing.clone()),
        |_target, _options| shot(),
    );
    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: write_failed_text(&missing),
            warnings: expected_warnings.clone(),
        }
    );

    // O destino aparece durante a captura: a recusa por existente também traz os avisos.
    let raced = dir.path().join("corrida.png");
    let reply = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| Some(raced.clone()),
        |_target, _options| {
            fs::write(&raced, b"outro").expect("plantar destino");
            shot()
        },
    );
    assert_eq!(
        reply,
        CaptureReply::Refused {
            text: exists_text(&raced),
            warnings: expected_warnings,
        }
    );
    assert_eq!(fs::read(&raced).expect("ler"), b"outro");
}

#[test]
fn bidi_letters_in_capture_paths_stay_inside_the_isolate() {
    let path = Path::new("/x/\u{2068}שלום\u{202e}\u{2066}\u{2069}/a");
    let escaped = escape(path.as_os_str().as_bytes());
    assert_eq!(escaped, "/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a");
    let flag = format!("--user-data-dir={}", path.display());
    let cases = [
        (
            "caminho existente",
            exists_text(path),
            "esse caminho já existe; escolha outro nome: \u{2068}/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}",
        ),
        (
            "falha de gravação",
            write_failed_text(path),
            "não consegui gravar o arquivo; confira espaço e permissão da pasta: \u{2068}/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}",
        ),
        (
            "perfil temporário",
            leftover_text(path),
            "não consegui apagar o perfil temporário; apague a pasta: \u{2068}/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}",
        ),
        (
            "política",
            refusal_text(&CaptureError::Policy(path.to_path_buf())),
            "captura recusada: não consegui garantir que as políticas do sistema deixam o proxy valer: \u{2068}/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}",
        ),
        (
            "flag",
            refusal_text(&CaptureError::Flag(flag)),
            "captura recusada: o navegador não abriu com as flags esperadas: \u{2068}--user-data-dir=/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}",
        ),
    ];
    let mut errors = Vec::new();
    for (label, text, want) in &cases {
        if text.as_str() != *want {
            errors.push(format!("{label}: texto {text:?} != {want:?}"));
        }
        let opens = text.matches('\u{2068}').count();
        let closes = text.matches('\u{2069}').count();
        if opens != 1 || closes != 1 {
            errors.push(format!("{label}: FSI={opens} PDI={closes}"));
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn the_guard_is_released_after_each_outcome() {
    let dir = TempDir::new();
    let guard = CaptureGuard::default();
    let _ = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| None,
        |_target, _options| png(b"x"),
    );
    assert!(guard.try_acquire().is_some(), "depois de cancelar");
    let _ = capture_with(
        &guard,
        &input("ftp://exemplo.test/"),
        |_target| None,
        |_target, _options| png(b"x"),
    );
    assert!(guard.try_acquire().is_some(), "depois de URL inválida");
    let _ = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| Some(dir.path().join("recusa.png")),
        |_target, _options| failed(CaptureError::Blocked),
    );
    assert!(guard.try_acquire().is_some(), "depois de recusa");
    let _ = capture_with(
        &guard,
        &input("https://exemplo.test/"),
        |_target| Some(dir.path().join("ok.png")),
        |_target, _options| png(b"x"),
    );
    assert!(guard.try_acquire().is_some(), "depois do sucesso");
}

#[test]
fn a_panicking_capture_task_returns_the_fixed_failure_text() {
    let result = tauri::async_runtime::block_on(run_blocking(|| -> CaptureReply {
        panic!("falha simulada na tarefa de captura");
    }));

    assert_eq!(result, Err("a captura falhou".to_owned()));
}

#[test]
fn a_completed_capture_task_returns_its_reply() {
    let result = tauri::async_runtime::block_on(run_blocking(|| CaptureReply::Cancelled));

    assert_eq!(result, Ok(CaptureReply::Cancelled));
}

#[test]
fn the_reply_serializes_as_the_screen_expects() {
    assert_eq!(
        serde_json::to_value(CaptureReply::Cancelled).expect("json"),
        serde_json::json!({ "kind": "cancelled" })
    );
    assert_eq!(
        serde_json::to_value(CaptureReply::Captured {
            path: "/a\\u{202e}b.png".to_owned(),
            warnings: vec!["w".to_owned()],
        })
        .expect("json"),
        serde_json::json!({
            "kind": "captured",
            "path": "/a\\u{202e}b.png",
            "warnings": ["w"],
        })
    );
    assert_eq!(
        serde_json::to_value(CaptureReply::Refused {
            text: "não".to_owned(),
            warnings: Vec::new(),
        })
        .expect("json"),
        serde_json::json!({ "kind": "refused", "text": "não", "warnings": [] })
    );
}

#[test]
fn the_save_dialog_title_shows_only_the_host_and_port() {
    assert_eq!(CAPTURE_FILE_NAME, "captura.png");
    assert_eq!(CAPTURE_TITLE, "Escolha onde salvar a captura");
    let target = Target::local_app("http://127.0.0.1:3000/loja?token=segredo").expect("alvo");
    let title = title_for(&target);
    assert_eq!(title, "Escolha onde salvar a captura de 127.0.0.1:3000");
    assert!(!title.contains("token"));
    assert!(!title.contains("loja"));
    let target = Target::public("https://[2001:db8::1]/a").expect("alvo");
    assert_eq!(
        title_for(&target),
        "Escolha onde salvar a captura de [2001:db8::1]:443"
    );
}

#[test]
fn the_local_app_refusal_names_the_checkbox_on_the_screen() {
    let screen = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../app/src/CapturePanel.tsx"
    ))
    .expect("ler CapturePanel.tsx");
    let label = "É um app local";
    assert!(screen.contains(label), "a tela não tem a caixa {label:?}");
    let text = refusal_text(&CaptureError::LocalAddress);
    assert!(text.contains(label), "a recusa não cita a caixa: {text}");
}

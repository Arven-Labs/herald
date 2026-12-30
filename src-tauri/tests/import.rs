//! Contrato da lógica da casca (ADR 0006, fatia 2a): `import_with` com o seletor injetado, a trava de
//! "importação em andamento" e a montagem dos tetos. Sem janela: roda no CI. Sem crate de fixture
//! (a `tempfile` não foi aprovada): pasta temporária própria, apagada no fim.

use std::cell::Cell;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Barrier;

use herald_app_lib::{
    import_capped, import_with, ImportGuard, ImportReply, Kind, LimitsInput, BUSY, CANCELLED,
    MAX_REPLY_BYTES, TOO_LARGE,
};
use herald_core::escape::escape;
use herald_core::limits::{self, Limits, LimitsSpec};
use herald_core::render::render;
use herald_core::scan::scan;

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
                "herald-app-test-{}-{n}-{nanos:x}",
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

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Roda `import_with` com um seletor que devolve `chosen` e conta quantas vezes foi chamado.
fn import(guard: &ImportGuard, input: &LimitsInput, chosen: Option<&Path>) -> (ImportReply, u32) {
    let calls = Cell::new(0_u32);
    let reply = import_with(guard, input, || {
        calls.set(calls.get() + 1);
        chosen.map(Path::to_path_buf)
    });
    (reply, calls.get())
}

fn no_limits() -> LimitsInput {
    LimitsInput::default()
}

#[test]
fn cancelling_the_picker_is_not_an_error_and_scans_nothing() {
    let (reply, calls) = import(&ImportGuard::new(), &no_limits(), None);
    assert_eq!(reply.kind, Kind::Cancelled);
    assert_eq!(reply.text, CANCELLED);
    assert_eq!(calls, 1, "o seletor abre uma vez");
}

#[test]
fn a_chosen_folder_is_listed_with_the_same_text_as_the_cli() {
    let dir = Dir::new();
    dir.write("README.md", b"# oi\n");
    dir.write("src/main.rs", b"fn main() {}\n");

    let (reply, calls) = import(&ImportGuard::new(), &no_limits(), Some(dir.path()));

    let root = fs::canonicalize(dir.path()).expect("resolver a raiz");
    let expected = render(
        root.as_os_str().as_bytes(),
        &scan(&root, &Limits::default()).expect("varrer"),
    );
    assert_eq!(calls, 1);
    assert_eq!(reply.kind, Kind::Listing);
    assert_eq!(reply.text, expected);
    assert!(
        reply.text.contains("README.md\tpermitido\t"),
        "o README entra: {}",
        reply.text
    );
    assert!(
        reply
            .text
            .contains("src/main.rs\tignorado: fora da lista\t"),
        "o código-fonte fica de fora: {}",
        reply.text
    );
}

#[test]
fn a_hostile_file_name_is_escaped_in_the_text() {
    let dir = Dir::new();
    dir.write("a\u{1b}[31mb\u{202e}.md", b"x");

    let (reply, _) = import(&ImportGuard::new(), &no_limits(), Some(dir.path()));

    assert_eq!(reply.kind, Kind::Listing);
    assert!(reply.text.contains("\\u{1b}"), "{}", reply.text);
    assert!(reply.text.contains("\\u{202e}"), "{}", reply.text);
    let raw: Vec<char> = reply
        .text
        .chars()
        .filter(|c| (c.is_control() && *c != '\n' && *c != '\t') || *c == '\u{202e}')
        .collect();
    assert!(raw.is_empty(), "caracteres crus no texto: {raw:?}");
}

#[test]
fn an_unreadable_root_is_reported_with_its_escaped_path() {
    let gone = PathBuf::from("/herald-não-existe-\u{1b}[31m-x");

    let (reply, calls) = import(&ImportGuard::new(), &no_limits(), Some(gone.as_path()));

    assert_eq!(calls, 1);
    assert_eq!(reply.kind, Kind::RootUnreadable);
    assert!(
        reply.text.contains("a raiz não pôde ser aberta como pasta"),
        "{}",
        reply.text
    );
    assert!(
        reply.text.contains(&escape(gone.as_os_str().as_bytes())),
        "o caminho sai escapado: {}",
        reply.text
    );
    assert!(!reply.text.contains('\u{1b}'), "ESC cru: {}", reply.text);
}

#[test]
fn bidi_letters_in_an_unreadable_root_stay_inside_the_isolate() {
    let gone = PathBuf::from("/nao/existe/\u{2068}שלום\u{202e}\u{2066}\u{2069}/a");

    let (reply, _) = import(&ImportGuard::new(), &no_limits(), Some(gone.as_path()));

    assert_eq!(reply.kind, Kind::RootUnreadable);
    assert_eq!(
        reply.text,
        "a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem \
acesso): \u{2068}/nao/existe/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a\u{2069}"
    );
    assert_eq!(reply.text.matches('\u{2068}').count(), 1);
    assert_eq!(reply.text.matches('\u{2069}').count(), 1);
    assert!(
        !reply.text.contains('\u{202e}'),
        "controle bidi cru no texto: {:?}",
        reply.text
    );
}

#[test]
fn a_ceiling_prints_only_the_header_and_the_ceiling_that_was_hit() {
    let dir = Dir::new();
    dir.write("README.md", b"a");
    dir.write("README.txt", b"b");
    dir.write("README", b"c");
    let input = LimitsInput {
        max_entries: Some(1),
        ..LimitsInput::default()
    };

    let (reply, _) = import(&ImportGuard::new(), &input, Some(dir.path()));

    assert_eq!(reply.kind, Kind::Listing);
    assert!(
        reply.text.contains("varredura\tteto excedido: entradas"),
        "{}",
        reply.text
    );
    assert!(
        !reply.text.contains("== usuário =="),
        "sem lista parcial: {}",
        reply.text
    );
}

#[test]
fn invalid_limits_are_refused_with_the_field_name_before_the_picker_opens() {
    let zero = "precisa ser maior que zero";
    let large = "passa do máximo permitido";
    let cases: [(&str, &str, LimitsInput); 5] = [
        (
            "max_entries",
            zero,
            LimitsInput {
                max_entries: Some(0),
                ..LimitsInput::default()
            },
        ),
        (
            "max_depth",
            large,
            LimitsInput {
                max_depth: Some(limits::CAP_DEPTH as u64 + 1),
                ..LimitsInput::default()
            },
        ),
        (
            "max_file_bytes",
            large,
            LimitsInput {
                max_file_bytes: Some(u64::MAX),
                ..LimitsInput::default()
            },
        ),
        (
            "max_gitignore_work",
            zero,
            LimitsInput {
                max_gitignore_work: Some(0),
                ..LimitsInput::default()
            },
        ),
        (
            "max_path_bytes",
            large,
            LimitsInput {
                max_path_bytes: Some(limits::CAP_PATH_BYTES as u64 + 1),
                ..LimitsInput::default()
            },
        ),
    ];
    let dir = Dir::new();
    let mut wrong = Vec::new();
    for (field, why, input) in &cases {
        let (reply, calls) = import(&ImportGuard::new(), input, Some(dir.path()));
        // O texto inteiro: um motivo trocado (zero dizendo "máximo") não pode passar.
        let expected = format!("teto inválido ({field}): {why}");
        if reply.kind != Kind::InvalidLimits || reply.text != expected || calls != 0 {
            wrong.push(format!("{field}: {reply:?}, seletor chamado {calls}x"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_busy_lock_wins_over_invalid_limits_and_never_opens_the_picker() {
    let guard = ImportGuard::new();
    let _held = guard.try_acquire().expect("pegar a trava");
    let input = LimitsInput {
        max_entries: Some(0),
        ..LimitsInput::default()
    };

    let (reply, calls) = import(&guard, &input, None);

    assert_eq!(reply.kind, Kind::Busy);
    assert_eq!(reply.text, BUSY);
    assert_eq!(calls, 0);
}

#[test]
fn only_one_of_many_simultaneous_acquirers_gets_the_lock() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 300;
    let guard = ImportGuard::new();
    let mut wrong = Vec::new();

    // Uma corrida só pega a janela de nanossegundos de um `load` seguido de `store` por sorte:
    // centenas de rodadas, cada uma com barreiras novas, e todas têm de ter exatamente 1 vencedor.
    for round in 0..ROUNDS {
        let start = Barrier::new(THREADS);
        let done = Barrier::new(THREADS);
        let winners = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..THREADS {
                scope.spawn(|| {
                    start.wait();
                    let held = guard.try_acquire();
                    if held.is_some() {
                        winners.fetch_add(1, Ordering::SeqCst);
                    }
                    // Todos seguram o resultado até todos terem tentado: ninguém solta no meio.
                    done.wait();
                    drop(held);
                });
            }
        });
        let won = winners.load(Ordering::SeqCst);
        if won != 1 {
            wrong.push(format!("rodada {round}: {won} vencedores"));
        }
    }

    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_symlink_root_is_scanned_and_shown_as_its_resolved_target() {
    let dir = Dir::new();
    dir.write("real/README.md", b"x");
    let link = dir.path().join("atalho-para-a-pasta");
    std::os::unix::fs::symlink(dir.path().join("real"), &link).expect("criar o symlink");

    let (reply, _) = import(&ImportGuard::new(), &no_limits(), Some(link.as_path()));

    let target = fs::canonicalize(dir.path().join("real")).expect("resolver");
    assert_eq!(reply.kind, Kind::Listing);
    assert!(
        reply.text.starts_with(&format!(
            "raiz: {}\n",
            escape(target.as_os_str().as_bytes())
        )),
        "{}",
        reply.text
    );
    assert!(
        !reply.text.contains("atalho-para-a-pasta"),
        "{}",
        reply.text
    );
    assert!(
        reply.text.contains("README.md\tpermitido\t"),
        "{}",
        reply.text
    );
}

#[test]
fn a_listing_over_the_reply_cap_is_refused_whole_and_exactly_at_the_cap_is_shown() {
    let dir = Dir::new();
    dir.write("README.md", b"x");
    dir.write("src/main.rs", b"fn main() {}");
    // Multibyte: o teto conta bytes (a unidade do IPC), não caracteres.
    dir.write("ação-ü.md", b"x");
    let path = dir.path().to_path_buf();
    let full = import(&ImportGuard::new(), &no_limits(), Some(path.as_path())).0;
    assert_eq!(full.kind, Kind::Listing);
    let size = full.text.len();
    assert_ne!(
        size,
        full.text.chars().count(),
        "o cenário precisa de multibyte"
    );
    let run = |cap: usize| {
        import_capped(
            &ImportGuard::new(),
            &no_limits(),
            || Some(path.clone()),
            cap,
        )
    };

    let at_cap = run(size);
    let over_cap = run(size - 1);

    assert_eq!((at_cap.kind, at_cap.text), (Kind::Listing, full.text));
    assert_eq!(over_cap.kind, Kind::TooLarge);
    assert_eq!(over_cap.text, TOO_LARGE);
}

#[test]
fn the_default_reply_cap_is_four_mebibytes() {
    assert_eq!(MAX_REPLY_BYTES, 4 * 1024 * 1024);
}

#[test]
fn import_with_applies_the_default_cap_to_a_huge_listing() {
    // Cada linha repete o caminho (~800 bytes): 6.000 arquivos vazios passam de 4 MiB com os tetos
    // padrão. Prova a FIAÇÃO do teto padrão em `import_with`, que o teste de `import_capped` não vê.
    let dir = Dir::new();
    let deep = format!("{0}/{0}/{0}", "a".repeat(250));
    for i in 0..6_000 {
        dir.write(&format!("{deep}/f{i}.bin"), b"");
    }

    let (reply, _) = import(&ImportGuard::new(), &no_limits(), Some(dir.path()));

    assert_eq!(
        (reply.kind.clone(), reply.text.as_str()),
        (Kind::TooLarge, TOO_LARGE),
        "{}",
        &reply.text[..reply.text.len().min(300)]
    );
}

#[test]
fn a_regular_file_chosen_as_the_folder_is_unreadable() {
    let dir = Dir::new();
    dir.write("README.md", b"x");
    let file = dir.path().join("README.md");

    let (reply, calls) = import(&ImportGuard::new(), &no_limits(), Some(file.as_path()));

    assert_eq!(calls, 1);
    assert_eq!(reply.kind, Kind::RootUnreadable);
    assert!(reply.text.contains("não é pasta"), "{}", reply.text);
    assert!(
        reply.text.contains(&escape(file.as_os_str().as_bytes())),
        "{}",
        reply.text
    );
}

#[test]
fn the_invalid_limit_text_never_echoes_the_typed_value() {
    let input = LimitsInput {
        max_entries: Some(123_456_789_012),
        ..LimitsInput::default()
    };

    let (reply, _) = import(&ImportGuard::new(), &input, None);

    assert_eq!(reply.kind, Kind::InvalidLimits);
    assert!(!reply.text.contains("123456789012"), "{}", reply.text);
    assert!(!reply.text.contains("123_456_789_012"), "{}", reply.text);
}

#[test]
fn the_limits_at_their_exact_boundaries_are_accepted() {
    let inputs = [
        LimitsInput {
            max_depth: Some(1),
            ..LimitsInput::default()
        },
        LimitsInput {
            max_depth: Some(limits::CAP_DEPTH as u64),
            ..LimitsInput::default()
        },
        LimitsInput {
            max_path_bytes: Some(limits::CAP_PATH_BYTES as u64),
            ..LimitsInput::default()
        },
    ];
    let mut wrong = Vec::new();
    for (i, input) in inputs.iter().enumerate() {
        if let Err(e) = input.to_limits() {
            wrong.push(format!("caso {i}: {e:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn each_limit_field_replaces_only_its_own_field_of_the_core() {
    // Desestruturação exaustiva: um 13º campo em `LimitsInput` não compila sem passar por aqui.
    let LimitsInput {
        max_file_bytes: _,
        max_total_bytes: _,
        max_permitted_files: _,
        max_entries: _,
        max_depth: _,
        max_component_bytes: _,
        max_path_bytes: _,
        max_pruned_entries: _,
        max_gitignore_bytes: _,
        max_gitignore_total_bytes: _,
        max_gitignore_globs: _,
        max_gitignore_work: _,
    } = LimitsInput::default();
    let mut wrong = Vec::new();
    for field in 0..12_u64 {
        // Um valor diferente por campo (5, 6, 7...), todos dentro da faixa e abaixo do padrão, e só
        // o campo da vez presente: trocar dois campos de lugar muda o resultado.
        let v = 5 + field;
        let n = usize::try_from(v).expect("cabe");
        let mut input = LimitsInput::default();
        let mut spec = LimitsSpec::default();
        let name = match field {
            0 => {
                input.max_file_bytes = Some(v);
                spec.max_file_bytes = v;
                "max_file_bytes"
            }
            1 => {
                input.max_total_bytes = Some(v);
                spec.max_total_bytes = v;
                "max_total_bytes"
            }
            2 => {
                input.max_permitted_files = Some(v);
                spec.max_permitted_files = n;
                "max_permitted_files"
            }
            3 => {
                input.max_entries = Some(v);
                spec.max_entries = n;
                "max_entries"
            }
            4 => {
                input.max_depth = Some(v);
                spec.max_depth = n;
                "max_depth"
            }
            5 => {
                input.max_component_bytes = Some(v);
                spec.max_component_bytes = n;
                "max_component_bytes"
            }
            6 => {
                input.max_path_bytes = Some(v);
                spec.max_path_bytes = n;
                "max_path_bytes"
            }
            7 => {
                input.max_pruned_entries = Some(v);
                spec.max_pruned_entries = n;
                "max_pruned_entries"
            }
            8 => {
                input.max_gitignore_bytes = Some(v);
                spec.max_gitignore_bytes = v;
                "max_gitignore_bytes"
            }
            9 => {
                input.max_gitignore_total_bytes = Some(v);
                spec.max_gitignore_total_bytes = v;
                "max_gitignore_total_bytes"
            }
            10 => {
                input.max_gitignore_globs = Some(v);
                spec.max_gitignore_globs = v;
                "max_gitignore_globs"
            }
            _ => {
                input.max_gitignore_work = Some(v);
                spec.max_gitignore_work = v;
                "max_gitignore_work"
            }
        };
        let expected = Limits::new(spec).expect("faixa válida");
        match input.to_limits() {
            Ok(got) if got == expected => {}
            other => wrong.push(format!("{name}={v}: {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn no_field_present_means_the_default_limits_of_the_core() {
    assert_eq!(no_limits().to_limits(), Ok(Limits::default()));
}

#[test]
fn the_window_cannot_send_a_path_or_any_unknown_field() {
    let mut wrong = Vec::new();
    for json in [
        r#"{"path":"/etc"}"#,
        r#"{"root":"/"}"#,
        r#"{"max_entries":5,"path":"/etc"}"#,
    ] {
        if serde_json::from_str::<LimitsInput>(json).is_ok() {
            wrong.push(json);
        }
    }
    assert!(wrong.is_empty(), "aceitou campo desconhecido: {wrong:?}");
    assert!(serde_json::from_str::<LimitsInput>("{}").is_ok());
    assert!(serde_json::from_str::<LimitsInput>(r#"{"max_entries":5}"#).is_ok());
}

#[test]
fn replies_reach_the_window_with_snake_case_kinds() {
    let kinds = [
        (Kind::Listing, "listing"),
        (Kind::Cancelled, "cancelled"),
        (Kind::Busy, "busy"),
        (Kind::InvalidLimits, "invalid_limits"),
        (Kind::RootUnreadable, "root_unreadable"),
        (Kind::TooLarge, "too_large"),
        (Kind::ProjectNotFound, "project_not_found"),
        (Kind::Unavailable, "unavailable"),
    ];
    let mut wrong = Vec::new();
    for (kind, name) in kinds {
        let json = serde_json::to_value(ImportReply {
            kind,
            text: "t".to_string(),
            notice: None,
        })
        .expect("serializar");
        if json != serde_json::json!({ "kind": name, "text": "t", "notice": null }) {
            wrong.push(format!("{name}: {json}"));
        }
    }
    let with_notice = serde_json::to_value(ImportReply {
        kind: Kind::Listing,
        text: "t".to_string(),
        notice: Some("aviso fixo"),
    })
    .expect("serializar");
    if with_notice != serde_json::json!({ "kind": "listing", "text": "t", "notice": "aviso fixo" })
    {
        wrong.push(format!("com aviso: {with_notice}"));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_guard_can_be_taken_once_and_again_after_it_is_released() {
    let guard = ImportGuard::new();
    let first = guard.try_acquire();
    assert!(first.is_some(), "a trava livre é pegável");
    assert!(guard.try_acquire().is_none(), "presa: ninguém mais pega");
    drop(first);
    assert!(guard.try_acquire().is_some(), "solta ao cair a guarda");
}

#[test]
fn a_second_import_while_one_runs_is_refused_and_does_not_release_the_first() {
    let guard = ImportGuard::new();
    let held = guard.try_acquire().expect("pegar a trava");

    let (reply, calls) = import(&guard, &no_limits(), None);

    assert_eq!(reply.kind, Kind::Busy);
    assert_eq!(reply.text, BUSY);
    assert_eq!(calls, 0, "o seletor não abre com outra importação rodando");
    assert!(
        guard.try_acquire().is_none(),
        "a recusa não pode soltar a trava da primeira"
    );
    drop(held);
    assert!(guard.try_acquire().is_some());
}

#[test]
fn the_lock_is_held_while_the_picker_is_open() {
    let guard = ImportGuard::new();
    let seen_busy = Cell::new(false);

    let reply = import_with(&guard, &no_limits(), || {
        seen_busy.set(guard.try_acquire().is_none());
        None
    });

    assert_eq!(reply.kind, Kind::Cancelled);
    assert!(
        seen_busy.get(),
        "uma 2ª importação durante o seletor passaria"
    );
}

#[test]
fn the_lock_is_released_after_every_outcome() {
    let dir = Dir::new();
    dir.write("README.md", b"x");
    let gone = PathBuf::from("/herald-não-existe-x");
    let too_big = LimitsInput {
        max_entries: Some(0),
        ..LimitsInput::default()
    };
    let scenarios: [(&str, LimitsInput, Option<&Path>); 4] = [
        ("cancelado", no_limits(), None),
        ("teto inválido", too_big, Some(dir.path())),
        ("raiz ilegível", no_limits(), Some(gone.as_path())),
        ("listagem", no_limits(), Some(dir.path())),
    ];
    let mut wrong = Vec::new();
    for (name, input, chosen) in &scenarios {
        let guard = ImportGuard::new();
        let _ = import(&guard, input, *chosen);
        if guard.try_acquire().is_none() {
            wrong.push(*name);
        }
    }
    assert!(wrong.is_empty(), "trava presa depois de: {wrong:?}");
}

#[test]
fn the_lock_is_released_even_if_the_picker_panics() {
    let guard = ImportGuard::new();

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        import_with(&guard, &no_limits(), || panic!("o seletor quebrou"))
    }));

    assert!(outcome.is_err(), "o pânico passa adiante");
    assert!(
        guard.try_acquire().is_some(),
        "a trava ficou presa depois do pânico"
    );
}

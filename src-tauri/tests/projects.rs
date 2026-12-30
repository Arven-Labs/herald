//! Contrato do registro de projetos na casca (ADR 0006 fatia 3b, ADR 0008): importar registra a raiz
//! canônica, abrir revarre, remover só apaga a linha. Sem janela e sem seletor: a pasta de dados é
//! injetada (`DataDir`) e o seletor é uma closure. Cada teste usa a própria pasta temporária.

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use herald_app_lib::projects::{
    self, data_dir, notice_for, view_of, DataDir, ProjectList, ProjectView, RootError, NOTICE_FULL,
    NOTICE_NEWER_VERSION, NOTICE_NOT_A_DATABASE, NOTICE_NOT_FOUND, NOTICE_REMOVED_NOT_RELISTED,
    NOTICE_UNAVAILABLE,
};
use herald_app_lib::{
    import_registering, import_registering_capped, import_with, list_with, open_with, remove_with,
    ImportGuard, ImportReply, Kind, LimitsInput, BUSY, PROJECT_NOT_FOUND, ROOT_CHANGED,
    ROOT_NOT_ABSOLUTE, TOO_LARGE,
};
use herald_core::escape::escape;
use herald_store::{Error, Project, ProjectId, Store, DB_FILE, MAX_PROJECTS};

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
                "herald-projects-test-{}-{n}-{nanos:x}",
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

/// A pasta de dados do app de teste: uma subpasta que ainda não existe (o store a cria).
fn data(base: &Dir) -> DataDir {
    Ok(base.path().join("data"))
}

fn read_projects(list: &ProjectList) -> &[ProjectView] {
    list.projects.as_deref().expect("lista lida")
}

fn no_limits() -> LimitsInput {
    LimitsInput::default()
}

/// Importa `chosen` com o seletor trocado por uma closure.
fn import(guard: &ImportGuard, dir: &DataDir, chosen: Option<&Path>) -> ImportReply {
    import_registering(guard, dir, &no_limits(), || chosen.map(Path::to_path_buf))
}

/// Uma pasta de projeto com um arquivo, dentro de `base`.
fn project(base: &Dir, name: &str) -> PathBuf {
    base.write(&format!("{name}/README.md"), b"oi");
    base.path().join(name)
}

fn canon(path: &Path) -> PathBuf {
    fs::canonicalize(path).expect("canonicalizar")
}

fn escaped(path: &Path) -> String {
    escape(path.as_os_str().as_bytes())
}

#[test]
fn a_scanned_folder_is_registered_with_its_canonical_root() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();

    let reply = import(&guard, &dir, Some(&loja));

    assert_eq!(reply.kind, Kind::Listing, "{reply:?}");
    assert_eq!(reply.notice, None);
    let list = list_with(&dir);
    assert_eq!(list.notice, None);
    assert_eq!(read_projects(&list).len(), 1, "{list:?}");
    assert_eq!(read_projects(&list)[0].name, "loja");
    assert_eq!(read_projects(&list)[0].root, escaped(&canon(&loja)));
}

#[test]
fn the_same_folder_by_link_trailing_slash_and_real_path_is_one_project() {
    let base = Dir::new();
    let dir = data(&base);
    let real = project(&base, "real");
    let link = base.path().join("link");
    symlink(&real, &link).expect("symlink");
    let with_slash = PathBuf::from(format!("{}/", link.display()));
    let guard = ImportGuard::new();

    let mut wrong = Vec::new();
    for chosen in [&link, &with_slash, &real] {
        let reply = import(&guard, &dir, Some(chosen));
        if reply.kind != Kind::Listing {
            wrong.push(format!("{}: {reply:?}", chosen.display()));
        }
    }
    let list = list_with(&dir);

    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(read_projects(&list).len(), 1, "{list:?}");
    assert_eq!(read_projects(&list)[0].name, "real");
    assert_eq!(read_projects(&list)[0].root, escaped(&canon(&real)));
}

#[test]
fn a_cancelled_picker_an_invalid_limit_and_an_unreadable_root_register_nothing() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let missing = base.path().join("não existe");
    // Existe e se canonicaliza, mas não é pasta: o scan falha DEPOIS do `canonicalize`.
    base.write("arquivo.txt", b"x");
    let a_file = base.path().join("arquivo.txt");
    let guard = ImportGuard::new();
    let bad_limits = LimitsInput {
        max_entries: Some(0),
        ..LimitsInput::default()
    };

    let cancelled = import(&guard, &dir, None);
    let invalid = import_registering(&guard, &dir, &bad_limits, || Some(loja.clone()));
    let unreadable = import(&guard, &dir, Some(&missing));
    let not_a_folder = import(&guard, &dir, Some(&a_file));

    assert_eq!(cancelled.kind, Kind::Cancelled, "{cancelled:?}");
    assert_eq!(invalid.kind, Kind::InvalidLimits, "{invalid:?}");
    assert_eq!(unreadable.kind, Kind::RootUnreadable, "{unreadable:?}");
    assert_eq!(not_a_folder.kind, Kind::RootUnreadable, "{not_a_folder:?}");
    // Premissa: o registro está acessível (um import válido o usa) e estava vazio até aqui.
    assert!(read_projects(&list_with(&dir)).is_empty());
    assert_eq!(import(&guard, &dir, Some(&loja)).kind, Kind::Listing);
    assert_eq!(read_projects(&list_with(&dir)).len(), 1);
}

#[test]
fn a_listing_too_large_for_the_screen_is_still_registered() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();

    let reply = import_registering_capped(&guard, &dir, &no_limits(), || Some(loja.clone()), 10);

    assert_eq!(reply.kind, Kind::TooLarge, "{reply:?}");
    assert_eq!(reply.notice, None);
    let list = list_with(&dir);
    assert_eq!(read_projects(&list).len(), 1, "{list:?}");
    assert_eq!(read_projects(&list)[0].name, "loja");
}

#[test]
fn a_full_registry_still_lists_but_warns_and_a_known_root_does_not_warn() {
    let base = Dir::new();
    let dir = data(&base);
    let known = project(&base, "conhecida");
    let new = project(&base, "nova");
    let guard = ImportGuard::new();
    assert_eq!(import(&guard, &dir, Some(&known)).kind, Kind::Listing);
    let store = Store::open(dir.as_ref().expect("dir")).expect("abrir");
    for i in 1..MAX_PROJECTS {
        store
            .add(Path::new(&format!("/herald-test/p{i}")))
            .expect("encher");
    }
    drop(store);
    assert_eq!(read_projects(&list_with(&dir)).len(), MAX_PROJECTS);

    let refused = import(&guard, &dir, Some(&new));
    let again = import(&guard, &dir, Some(&known));

    assert_eq!(refused.kind, Kind::Listing, "{refused:?}");
    assert_eq!(refused.notice, Some(NOTICE_FULL));
    assert!(refused.text.contains("README.md"), "a listagem tem de sair");
    assert_eq!(again.kind, Kind::Listing, "{again:?}");
    assert_eq!(
        again.notice, None,
        "raiz já registrada cabe com o teto cheio"
    );
    assert_eq!(read_projects(&list_with(&dir)).len(), MAX_PROJECTS);
}

#[test]
fn a_registry_that_will_not_open_still_imports_with_a_fixed_notice() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let data_path = dir.as_ref().expect("dir").clone();
    fs::create_dir_all(&data_path).expect("pasta de dados");
    fs::write(data_path.join(DB_FILE), b"isto nao e um banco sqlite").expect("arquivo lixo");
    let before = fs::read(data_path.join(DB_FILE)).expect("ler");
    let guard = ImportGuard::new();

    let imported = import(&guard, &dir, Some(&loja));
    let listed = list_with(&dir);
    let opened = open_with(&guard, &dir, 1, &no_limits());
    let removed = remove_with(&dir, 1);

    assert_eq!(imported.kind, Kind::Listing, "{imported:?}");
    assert!(imported.text.contains("README.md"));
    assert_eq!(imported.notice, Some(NOTICE_NOT_A_DATABASE));
    assert_eq!(
        listed,
        ProjectList {
            projects: Some(Vec::new()),
            notice: Some(NOTICE_NOT_A_DATABASE),
            removed: false
        }
    );
    assert_eq!(opened.kind, Kind::Unavailable, "{opened:?}");
    assert_eq!(opened.text, NOTICE_NOT_A_DATABASE);
    assert_eq!(removed.notice, Some(NOTICE_NOT_A_DATABASE));
    assert_eq!(
        fs::read(data_path.join(DB_FILE)).expect("ler"),
        before,
        "o arquivo de outro programa não pode ser alterado"
    );
}

#[test]
fn fixing_the_registry_file_clears_the_notice_on_the_next_action() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let data_path = dir.as_ref().expect("dir").clone();
    fs::create_dir_all(&data_path).expect("pasta de dados");
    fs::write(data_path.join(DB_FILE), b"lixo").expect("arquivo lixo");
    let guard = ImportGuard::new();
    assert_eq!(
        list_with(&dir).notice,
        Some(NOTICE_NOT_A_DATABASE),
        "premissa: o registro está recusado"
    );

    fs::remove_file(data_path.join(DB_FILE)).expect("mover o arquivo");
    let reply = import(&guard, &dir, Some(&loja));

    assert_eq!(reply.notice, None, "{reply:?}");
    assert_eq!(read_projects(&list_with(&dir)).len(), 1);
    assert_eq!(list_with(&dir).notice, None);
}

#[test]
fn a_relative_data_dir_is_refused_without_touching_the_disk() {
    let relative = format!("herald-relative-{}", std::process::id());
    let dir = data_dir::<()>(Ok(PathBuf::from(&relative)));

    assert_eq!(dir, Err(Error::Unavailable));
    assert_eq!(list_with(&dir).notice, Some(NOTICE_UNAVAILABLE));
    // Depois de uma operação que usaria o caminho, nada foi criado nele.
    assert!(
        !Path::new(&relative).exists(),
        "criou {relative} na pasta atual"
    );
    // Também o `file:` (URI do SQLite embutido) e a falha de `app_data_dir()`.
    assert_eq!(
        data_dir::<()>(Ok(PathBuf::from("file:/tmp/x"))),
        Err(Error::Unavailable)
    );
    assert_eq!(data_dir::<()>(Err(())), Err(Error::Unavailable));
    assert_eq!(
        data_dir::<()>(Ok(PathBuf::from("/tmp/herald-abs"))),
        Ok(PathBuf::from("/tmp/herald-abs"))
    );
}

#[test]
fn every_registry_error_has_its_own_fixed_notice_without_sqlite_wording() {
    let notices = [
        (Error::Full, NOTICE_FULL),
        (Error::Unavailable, NOTICE_UNAVAILABLE),
        (Error::NewerVersion, NOTICE_NEWER_VERSION),
        (Error::NotADatabase, NOTICE_NOT_A_DATABASE),
        (Error::NotFound, NOTICE_NOT_FOUND),
    ];
    let mut wrong = Vec::new();
    for (error, expected) in notices {
        let got = notice_for(error);
        if got != expected {
            wrong.push(format!("{error:?}: {got:?} em vez de {expected:?}"));
        }
        if got.is_empty() || got.to_lowercase().contains("sqlite") {
            wrong.push(format!("{error:?}: texto vazio ou com SQLite: {got:?}"));
        }
    }
    let mut unique: Vec<&str> = notices.iter().map(|(_, text)| *text).collect();
    unique.sort_unstable();
    unique.dedup();

    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(unique.len(), notices.len(), "dois erros com o mesmo aviso");
}

/// Os textos que a tela mostra, fixados como literais (o teste acima só compara a constante com ela
/// mesma). Mudar um deles é decisão do dono, e este teste obriga a dizê-lo.
#[test]
fn the_notices_say_exactly_what_was_approved() {
    let approved = [
        (
            NOTICE_FULL,
            "limite de 1.000 projetos: este não foi registrado; remova algum da lista e importe de novo",
        ),
        (
            NOTICE_UNAVAILABLE,
            "não foi possível usar o registro de projetos. Se repetir, confira a pasta de dados do app e reinicie o herald",
        ),
        (
            NOTICE_NEWER_VERSION,
            "o registro foi criado por uma versão mais nova do herald: atualize o app",
        ),
        (
            NOTICE_NOT_A_DATABASE,
            "o arquivo projects.db, na pasta de dados do app, não é um registro do herald: mova ou apague o arquivo",
        ),
        (NOTICE_NOT_FOUND, "esse projeto já não estava no registro"),
        (
            NOTICE_REMOVED_NOT_RELISTED,
            "o projeto foi removido do registro, mas a lista não pôde ser relida",
        ),
        (
            ROOT_CHANGED,
            "o caminho registrado agora leva a outro lugar (um link foi criado depois do registro): o herald não o abre. Remova o projeto da lista e, se o destino for o esperado, importe-o de novo pelo seletor",
        ),
        (PROJECT_NOT_FOUND, "esse projeto não está no registro"),
        (
            ROOT_NOT_ABSOLUTE,
            "a raiz registrada para este projeto não é um caminho absoluto: remova o projeto da lista",
        ),
    ];

    let wrong: Vec<String> = approved
        .iter()
        .filter(|(got, expected)| got != expected)
        .map(|(got, expected)| format!("{got:?} em vez de {expected:?}"))
        .collect();

    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn opening_refuses_a_root_whose_last_component_became_a_link() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let id = read_projects(&list_with(&dir))[0].id;
    // O `git pull` troca a pasta por um link para outra, com um arquivo que a tela nunca deveria ver.
    base.write("alvo/SEGREDO.txt", b"x");
    fs::rename(&loja, base.path().join("loja-movida")).expect("mover a pasta");
    symlink(base.path().join("alvo"), &loja).expect("criar o link");
    assert_eq!(
        canon(&loja),
        canon(&base.path().join("alvo")),
        "premissa: o link leva ao alvo"
    );

    let opened = open_with(&guard, &dir, id, &no_limits());

    assert_eq!(opened.kind, Kind::RootUnreadable, "{opened:?}");
    assert_eq!(opened.text, ROOT_CHANGED);
    assert!(!opened.text.contains("SEGREDO"), "{}", opened.text);
    assert_eq!(
        read_projects(&list_with(&dir)).len(),
        1,
        "o projeto continua"
    );
}

#[test]
fn opening_refuses_a_root_whose_parent_folder_became_a_link() {
    let base = Dir::new();
    let dir = data(&base);
    base.write("pacotes/web/README.md", b"oi");
    let web = base.path().join("pacotes").join("web");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&web));
    let id = read_projects(&list_with(&dir))[0].id;
    base.write("outro/web/SEGREDO.txt", b"x");
    fs::rename(
        base.path().join("pacotes"),
        base.path().join("pacotes-movida"),
    )
    .expect("mover a pasta pai");
    symlink(base.path().join("outro"), base.path().join("pacotes")).expect("criar o link");
    assert_eq!(
        canon(&web),
        canon(&base.path().join("outro").join("web")),
        "premissa: o caminho antigo agora leva a outra pasta"
    );

    let opened = open_with(&guard, &dir, id, &no_limits());

    assert_eq!(opened.kind, Kind::RootUnreadable, "{opened:?}");
    assert_eq!(opened.text, ROOT_CHANGED);
    assert!(!opened.text.contains("SEGREDO"), "{}", opened.text);
}

#[test]
fn opening_uses_the_default_cap_for_the_text_like_importing_does() {
    // Cada linha repete o caminho (~800 bytes): 6.000 arquivos passam de 4 MiB com os tetos padrão.
    // Prova a FIAÇÃO do teto padrão em `open_with` (o de `import_with` tem teste próprio).
    let base = Dir::new();
    let dir = data(&base);
    let deep = format!("{0}/{0}/{0}", "a".repeat(250));
    for i in 0..6_000 {
        base.write(&format!("grande/{deep}/f{i}.bin"), b"");
    }
    let guard = ImportGuard::new();
    let imported = import(&guard, &dir, Some(&base.path().join("grande")));
    let id = read_projects(&list_with(&dir))[0].id;

    let opened = open_with(&guard, &dir, id, &no_limits());

    assert_eq!(
        imported.kind,
        Kind::TooLarge,
        "premissa: a importação passa do teto"
    );
    assert_eq!(
        (opened.kind.clone(), opened.text.as_str()),
        (Kind::TooLarge, TOO_LARGE),
        "{}",
        &opened.text[..opened.text.len().min(300)]
    );
}

#[test]
fn opening_checks_busy_then_limits_then_the_id() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let bad = LimitsInput {
        max_entries: Some(0),
        ..LimitsInput::default()
    };

    // Trava ocupada, teto inválido e id inexistente ao mesmo tempo: vale a trava.
    let held = guard.try_acquire();
    let busy = open_with(&guard, &dir, 999, &bad);
    drop(held);
    // Livre: o teto inválido vence o id inexistente.
    let invalid = open_with(&guard, &dir, 999, &bad);
    let unknown = open_with(&guard, &dir, 999, &no_limits());

    assert_eq!((busy.kind, busy.text.as_str()), (Kind::Busy, BUSY));
    assert_eq!(invalid.kind, Kind::InvalidLimits, "{invalid:?}");
    assert_eq!(unknown.kind, Kind::ProjectNotFound, "{unknown:?}");
}

#[test]
fn opening_applies_the_valid_limits_the_screen_sent() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    base.write("loja/src/main.rs", b"fn main() {}");
    base.write("loja/src/lib.rs", b"");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let id = read_projects(&list_with(&dir))[0].id;
    let tight = LimitsInput {
        max_entries: Some(1),
        ..LimitsInput::default()
    };
    let by_default = import_with(&guard, &no_limits(), || Some(loja.clone()));
    let expected = import_with(&guard, &tight, || Some(loja.clone()));

    let opened = open_with(&guard, &dir, id, &tight);

    assert_ne!(
        (by_default.kind.clone(), by_default.text.clone()),
        (expected.kind.clone(), expected.text.clone()),
        "premissa: o teto apertado muda o resultado"
    );
    assert_eq!((opened.kind, opened.text), (expected.kind, expected.text));
}

#[test]
fn opening_a_project_lists_the_same_text_as_importing_it_and_registers_nothing_new() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    base.write("loja/src/main.rs", b"fn main() {}");
    let guard = ImportGuard::new();
    let imported = import(&guard, &dir, Some(&loja));
    let plain = import_with(&guard, &no_limits(), || Some(loja.clone()));
    let id = read_projects(&list_with(&dir))[0].id;

    let opened = open_with(&guard, &dir, id, &no_limits());

    assert_eq!(imported.kind, Kind::Listing, "{imported:?}");
    assert_eq!(opened.kind, Kind::Listing, "{opened:?}");
    assert_eq!(
        opened.text, plain.text,
        "o texto da abertura difere do da importação"
    );
    assert!(opened.text.contains("src/main.rs"), "{}", opened.text);
    assert_eq!(opened.notice, None);
    assert_eq!(read_projects(&list_with(&dir)).len(), 1);
}

#[test]
fn opening_applies_the_limits_the_screen_sent() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let id = read_projects(&list_with(&dir))[0].id;
    let bad = LimitsInput {
        max_entries: Some(0),
        ..LimitsInput::default()
    };

    let opened = open_with(&guard, &dir, id, &bad);

    assert_eq!(opened.kind, Kind::InvalidLimits, "{opened:?}");
}

#[test]
fn opening_a_project_whose_folder_vanished_keeps_it_in_the_list() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let id = read_projects(&list_with(&dir))[0].id;
    fs::remove_dir_all(&loja).expect("apagar a pasta do projeto");

    let opened = open_with(&guard, &dir, id, &no_limits());

    assert_eq!(opened.kind, Kind::RootUnreadable, "{opened:?}");
    // Pasta sumida é "raiz ilegível", não "raiz que mudou": o texto não manda reimportar.
    assert!(
        opened
            .text
            .starts_with("a raiz não pôde ser aberta como pasta"),
        "{opened:?}"
    );
    assert_ne!(opened.text, ROOT_CHANGED);
    assert_eq!(
        read_projects(&list_with(&dir)).len(),
        1,
        "o projeto continua na lista"
    );
}

#[test]
fn opening_an_unknown_id_is_project_not_found() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let known = read_projects(&list_with(&dir))[0].id;
    let mut wrong = Vec::new();

    for id in [0, -1, known + 1, 999, i64::MAX, i64::MIN] {
        let opened = open_with(&guard, &dir, id, &no_limits());
        if opened.kind != Kind::ProjectNotFound || opened.text != PROJECT_NOT_FOUND {
            wrong.push(format!("{id}: {opened:?}"));
        }
    }

    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(
        open_with(&guard, &dir, known, &no_limits()).kind,
        Kind::Listing,
        "premissa: o id conhecido abre"
    );
}

#[test]
fn opening_while_another_scan_runs_is_busy() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let id = read_projects(&list_with(&dir))[0].id;

    let held = guard.try_acquire();
    let busy = open_with(&guard, &dir, id, &no_limits());
    drop(held);
    let free = open_with(&guard, &dir, id, &no_limits());

    assert_eq!(busy.kind, Kind::Busy, "{busy:?}");
    assert_eq!(free.kind, Kind::Listing, "{free:?}");
}

#[test]
fn a_relative_root_found_in_the_registry_is_refused_before_scanning() {
    let base = Dir::new();
    let dir = data(&base);
    // `src` existe na pasta atual dos testes (a raiz do pacote): sem a recusa, o scan o varreria.
    assert!(
        Path::new("src").is_dir(),
        "premissa: a pasta atual tem `src`"
    );
    let store = Store::open(dir.as_ref().expect("dir")).expect("abrir");
    let id = store.add(Path::new("src")).expect("gravar raiz relativa");
    drop(store);
    let guard = ImportGuard::new();

    let opened = open_with(&guard, &dir, id.get(), &no_limits());

    assert_eq!(opened.kind, Kind::RootUnreadable, "{opened:?}");
    assert_eq!(opened.text, ROOT_NOT_ABSOLUTE);
    assert_eq!(
        projects::root_of(&dir, id.get()),
        Err(RootError::NotAbsolute)
    );
    assert_eq!(
        projects::root_of(&dir, 999),
        Err(RootError::Store(Error::NotFound))
    );
}

#[test]
fn an_unreadable_registry_is_not_the_same_as_an_empty_one() {
    let base = Dir::new();
    let valid = data(&base);
    let empty = list_with(&valid);
    assert_eq!(empty.projects, Some(Vec::new()), "{empty:?}");
    assert_eq!(empty.notice, None);
    assert!(!empty.removed);

    let broken = Dir::new();
    let dir = data(&broken);
    let data_path = dir.as_ref().expect("dir").clone();
    fs::create_dir_all(&data_path).expect("pasta de dados");
    fs::write(data_path.join(DB_FILE), b"isto nao e um banco sqlite").expect("arquivo lixo");

    let unread = list_with(&dir);
    assert_eq!(unread.projects, None, "{unread:?}");
    assert_eq!(unread.notice, Some(NOTICE_NOT_A_DATABASE));
    assert!(!unread.removed);

    let removed = remove_with(&dir, 1);
    assert_eq!(removed.projects, None, "{removed:?}");
    assert_eq!(removed.notice, Some(NOTICE_NOT_A_DATABASE));
    assert!(!removed.removed);
}

#[test]
fn removing_a_project_drops_the_row_and_keeps_the_folder() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let outra = project(&base, "outra");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    import(&guard, &dir, Some(&outra));
    let before = list_with(&dir);
    assert_eq!(read_projects(&before).len(), 2, "premissa: dois projetos");
    let gone = read_projects(&before)
        .iter()
        .find(|p| p.name == "loja")
        .expect("loja")
        .id;

    let after = remove_with(&dir, gone);

    assert_eq!(after.notice, None);
    assert_eq!(read_projects(&after).len(), 1, "{after:?}");
    assert_eq!(read_projects(&after)[0].name, "outra");
    assert!(after.removed);
    assert!(!list_with(&dir).removed);
    assert_eq!(list_with(&dir).projects, after.projects);
    assert_eq!(list_with(&dir).notice, after.notice);
    assert!(
        loja.join("README.md").is_file(),
        "a pasta do usuário foi tocada"
    );
}

#[test]
fn a_removed_id_is_never_reused() {
    let base = Dir::new();
    let dir = data(&base);
    let a = project(&base, "a");
    let b = project(&base, "b");
    let c = project(&base, "c");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&a));
    import(&guard, &dir, Some(&b));
    let id_b = read_projects(&list_with(&dir))
        .iter()
        .find(|p| p.name == "b")
        .expect("b")
        .id;
    let after = remove_with(&dir, id_b);
    assert!(after.removed);
    assert!(
        read_projects(&after).iter().all(|p| p.id != id_b),
        "premissa: b saiu da lista"
    );

    import(&guard, &dir, Some(&c));
    let id_c = read_projects(&list_with(&dir))
        .iter()
        .find(|p| p.name == "c")
        .expect("c")
        .id;

    assert!(id_c > id_b, "c reaproveitou o id de b: {id_c} e {id_b}");
}

#[test]
fn removing_an_unknown_id_leaves_the_list_and_says_so() {
    let base = Dir::new();
    let dir = data(&base);
    let loja = project(&base, "loja");
    let guard = ImportGuard::new();
    import(&guard, &dir, Some(&loja));
    let before = list_with(&dir);

    let after = remove_with(&dir, 999);

    assert_eq!(after.projects, before.projects);
    assert_eq!(after.notice, Some(NOTICE_NOT_FOUND));
    assert!(!after.removed);
}

#[test]
fn a_hostile_folder_name_is_escaped_in_name_and_root() {
    let base = Dir::new();
    let dir = data(&base);
    let hostile = project(&base, "a\nb<script>\u{202e}x");
    let guard = ImportGuard::new();
    assert_eq!(import(&guard, &dir, Some(&hostile)).kind, Kind::Listing);

    let list = list_with(&dir);

    assert_eq!(read_projects(&list).len(), 1, "{list:?}");
    let shown = &read_projects(&list)[0];
    assert_eq!(shown.name, "a\\u{a}b<script>\\u{202e}x");
    assert_eq!(shown.root, escaped(&canon(&hostile)));
    for text in [&shown.name, &shown.root] {
        assert!(
            !text.contains('\n') && !text.contains('\u{202e}'),
            "controle ou bidi sem escape: {text:?}"
        );
    }
}

#[test]
fn a_root_with_no_file_name_is_its_own_name() {
    let slash = view_of(&Project {
        id: ProjectId::new(1),
        root: PathBuf::from("/"),
    })
    .expect("visível");
    let nested = view_of(&Project {
        id: ProjectId::new(2),
        root: PathBuf::from("/home/ana/loja"),
    })
    .expect("visível");

    assert_eq!(
        (slash.id, slash.name.as_str(), slash.root.as_str()),
        (1, "/", "/")
    );
    assert_eq!((nested.id, nested.name.as_str()), (2, "loja"));
    assert_eq!(nested.root, "/home/ana/loja");
}

#[test]
fn ids_a_javascript_number_cannot_hold_exactly_are_not_shown() {
    let limit: i64 = (1 << 53) - 1;
    let shown = |id: i64| {
        view_of(&Project {
            id: ProjectId::new(id),
            root: PathBuf::from("/p"),
        })
        .is_some()
    };

    assert!(shown(limit), "o maior id exato tem de aparecer");
    assert!(shown(-limit), "o menor id exato tem de aparecer");
    assert!(!shown(limit + 1), "2^53 já colide com 2^53 + 1");
    assert!(!shown(-limit - 1));
    assert!(!shown(i64::MAX) && !shown(i64::MIN));
}

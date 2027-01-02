//! Contrato do registro de projetos (ADR 0008). Só a API pública, mais o `rusqlite` para montar bancos
//! que o próprio store nunca produziria (versão nova, lixo, linhas demais). Pasta temporária por teste,
//! sem crate nova (`tempfile` não foi aprovada; mesmo desenho do `testutil` do herald-core).

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use herald_store::{Error, ProjectId, Store, DB_FILE, MAX_PROJECTS};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// Pasta temporária única, apagada no fim.
struct Tmp(PathBuf);

impl Tmp {
    fn new() -> Self {
        // `create_dir` falha se o nome já existe e não segue link: nada plantado em /tmp é reaproveitado.
        let root = loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let candidate = std::env::temp_dir().join(format!(
                "herald-store-test-{}-{n}-{nanos:x}",
                std::process::id()
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("criar a pasta do teste {}: {e}", candidate.display()),
            }
        };
        Self(root)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// Pasta de dados que o store ainda tem de criar.
    fn data(&self) -> PathBuf {
        self.0.join("data")
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(dir: &Path) -> Store {
    Store::open(dir).expect("abrir o registro")
}

fn raw(dir: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.join(DB_FILE)).expect("abrir o banco direto")
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

/// Cria um banco cru com `schema` e confere que o `Store::open` o recusa sem alterar o conteúdo.
fn refused_untouched(schema: &str, label: &str) -> Result<(), String> {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).map_err(|e| format!("{label}: pasta: {e}"))?;
    raw(&dir)
        .execute_batch(schema)
        .map_err(|e| format!("{label}: banco cru: {e}"))?;
    let before = fs::read(dir.join(DB_FILE)).map_err(|e| format!("{label}: ler antes: {e}"))?;
    let got = Store::open(&dir).err();
    if got != Some(Error::NotADatabase) {
        return Err(format!("{label}: esperado NotADatabase, veio {got:?}"));
    }
    let after = fs::read(dir.join(DB_FILE)).map_err(|e| format!("{label}: ler depois: {e}"))?;
    if after != before {
        return Err(format!("{label}: o banco recusado foi alterado"));
    }
    Ok(())
}

fn refused_each(cases: Vec<(&str, String)>) -> Vec<String> {
    cases
        .into_iter()
        .filter_map(|(label, schema)| refused_untouched(&schema, label).err())
        .collect()
}

/// Cria um banco cru com `schema` e confere que o `Store::open` o aceita com lista vazia.
fn accepted(schema: &str, label: &str) -> Result<(), String> {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).map_err(|e| format!("{label}: pasta: {e}"))?;
    raw(&dir)
        .execute_batch(schema)
        .map_err(|e| format!("{label}: banco cru: {e}"))?;
    let store = Store::open(&dir).map_err(|e| format!("{label}: abrir: {e}"))?;
    let list = store.list().map_err(|e| format!("{label}: listar: {e}"))?;
    if !list.is_empty() {
        return Err(format!("{label}: lista não vazia: {list:?}"));
    }
    Ok(())
}

const PROJECTS: &str =
    "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL UNIQUE);";
const PROFILES: &str = "CREATE TABLE profiles(project_id INTEGER PRIMARY KEY, data BLOB NOT NULL, first_send INTEGER NOT NULL DEFAULT 0);";
const SETTINGS: &str = "CREATE TABLE settings(key TEXT PRIMARY KEY, value BLOB NOT NULL);";

#[test]
fn projects_survive_closing_and_reopening_the_store() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    let store = open(&dir);
    let id = store.add(Path::new("/home/ana/loja")).expect("add");
    drop(store);

    let reopened = open(&dir);
    let list = reopened.list().expect("list");
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].id, id);
    assert_eq!(list[0].root, Path::new("/home/ana/loja"));
}

#[test]
fn adding_the_same_root_twice_keeps_one_row_with_the_same_id() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    let first = store.add(Path::new("/home/ana/loja")).expect("1ª");
    let second = store.add(Path::new("/home/ana/loja")).expect("2ª");
    let other = store.add(Path::new("/home/ana/blog")).expect("outra raiz");

    assert_eq!(first, second);
    assert_ne!(first, other);
    assert_eq!(store.list().expect("list").len(), 2);
}

#[test]
fn the_list_comes_by_increasing_id() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    for name in ["/p/c", "/p/a", "/p/b"] {
        store.add(Path::new(name)).expect("add");
    }
    let ids: Vec<i64> = store
        .list()
        .expect("list")
        .iter()
        .map(|p| p.id.get())
        .collect();
    let roots: Vec<PathBuf> = store
        .list()
        .expect("list")
        .into_iter()
        .map(|p| p.root)
        .collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "fora de ordem");
    assert_eq!(
        roots,
        [Path::new("/p/c"), Path::new("/p/a"), Path::new("/p/b")]
    );
}

#[test]
fn a_root_with_non_utf8_bytes_or_sql_metacharacters_comes_back_identical() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    let roots = [
        PathBuf::from(OsStr::from_bytes(b"/tmp/\xff\xfe")),
        PathBuf::from("/tmp/a'b\";-- DROP TABLE projects"),
        PathBuf::from("/tmp/%_[x]"),
    ];
    for root in &roots {
        store.add(root).expect("add");
    }
    let back: Vec<PathBuf> = store
        .list()
        .expect("list")
        .into_iter()
        .map(|p| p.root)
        .collect();
    assert_eq!(back, roots, "volta diferente");
    // A tabela continua de pé depois do `DROP` que estava dentro do caminho.
    store.add(Path::new("/tmp/depois")).expect("add depois");
}

#[test]
fn get_returns_the_project_and_an_unknown_id_is_not_found() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    let id = store.add(Path::new("/home/ana/loja")).expect("add");

    let project = store.get(id).expect("get");
    assert_eq!(project.id, id);
    assert_eq!(project.root, Path::new("/home/ana/loja"));
    for unknown in [0, 7, -1, i64::MAX] {
        assert_eq!(
            store.get(ProjectId::new(unknown)).unwrap_err(),
            Error::NotFound,
            "id {unknown}"
        );
    }
}

#[test]
fn removing_a_project_drops_the_row_and_leaves_the_folder_on_disk() {
    let tmp = Tmp::new();
    let folder = tmp.path().join("meu-projeto");
    fs::create_dir(&folder).expect("pasta do usuário");
    fs::write(folder.join("README.md"), b"oi").expect("arquivo do usuário");
    let store = open(&tmp.data());
    let id = store.add(&folder).expect("add");
    assert_eq!(
        store.list().expect("list").len(),
        1,
        "premissa: a linha existe"
    );

    store.remove(id).expect("remove");

    assert!(store.list().expect("list").is_empty());
    assert_eq!(store.get(id).unwrap_err(), Error::NotFound);
    assert_eq!(
        fs::read(folder.join("README.md")).expect("a pasta do usuário continua"),
        b"oi"
    );
}

#[test]
fn removing_an_unknown_id_is_not_found_and_changes_nothing() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    store.add(Path::new("/p/a")).expect("add");

    assert_eq!(
        store.remove(ProjectId::new(999)).unwrap_err(),
        Error::NotFound
    );
    assert_eq!(store.list().expect("list").len(), 1);
}

#[test]
fn an_id_is_never_reused_after_removal() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    let first = store.add(Path::new("/p/a")).expect("add");
    store.remove(first).expect("remove");
    let second = store.add(Path::new("/p/b")).expect("add");

    assert!(second.get() > first.get(), "{first:?} {second:?}");
}

/// `n` linhas direto no banco, como se o arquivo tivesse sido editado por fora.
fn fill(dir: &Path, n: usize) {
    raw(dir)
        .execute_batch(&format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {n}) \
             INSERT INTO projects(root) SELECT CAST('/p/' || i AS BLOB) FROM n;"
        ))
        .expect("encher o banco");
}

#[test]
fn the_cap_refuses_the_1001st_project_but_lets_an_existing_root_through() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    drop(open(&dir)); // cria o esquema
    fill(&dir, MAX_PROJECTS);
    let store = open(&dir);
    assert_eq!(store.list().expect("list").len(), MAX_PROJECTS, "premissa");

    assert_eq!(store.add(Path::new("/p/novo")).unwrap_err(), Error::Full);
    let again = store.add(Path::new("/p/1")).expect("raiz já registrada");
    assert_eq!(again.get(), 1);
}

#[test]
fn the_1000th_project_still_fits() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    drop(open(&dir));
    fill(&dir, MAX_PROJECTS - 1);
    let store = open(&dir);

    store.add(Path::new("/p/ultimo")).expect("o 1.000º cabe");
    assert_eq!(store.add(Path::new("/p/a-mais")).unwrap_err(), Error::Full);
}

#[test]
fn a_file_edited_by_hand_with_more_rows_than_the_cap_lists_only_the_cap() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    drop(open(&dir));
    fill(&dir, MAX_PROJECTS + 5);

    let list = open(&dir).list().expect("list");
    assert_eq!(list.len(), MAX_PROJECTS);
    assert_eq!(list.last().expect("último").id.get(), MAX_PROJECTS as i64);
}

#[test]
fn a_new_store_has_a_private_folder_and_file() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    open(&dir).add(Path::new("/p/a")).expect("add");

    assert_eq!(mode(&dir), 0o700, "pasta");
    assert_eq!(mode(&dir.join(DB_FILE)), 0o600, "arquivo");
    let loose: Vec<String> = fs::read_dir(&dir)
        .expect("ler a pasta")
        .map(|e| e.expect("entrada").path())
        .filter(|p| mode(p) & 0o077 != 0)
        .map(|p| p.display().to_string())
        .collect();
    assert!(loose.is_empty(), "legível por grupo ou outros: {loose:?}");
}

#[test]
fn an_existing_folder_with_open_permissions_is_tightened_to_0700() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("chmod");

    drop(open(&dir));

    assert_eq!(mode(&dir), 0o700);
}

#[test]
fn a_database_from_a_newer_version_is_refused_and_left_untouched() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    raw(&dir)
        .execute_batch(
            "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL); PRAGMA user_version = 99;",
        )
        .expect("banco da versão 99");
    let before = fs::read(dir.join(DB_FILE)).expect("ler antes");

    assert_eq!(Store::open(&dir).unwrap_err(), Error::NewerVersion);

    assert_eq!(fs::read(dir.join(DB_FILE)).expect("ler depois"), before);
}

#[test]
fn a_file_that_is_not_a_database_is_refused_and_left_untouched() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    let garbage = b"isto nao e um banco sqlite, e sim texto qualquer. ".repeat(100);
    fs::write(dir.join(DB_FILE), &garbage).expect("lixo");

    assert_eq!(Store::open(&dir).unwrap_err(), Error::NotADatabase);

    assert_eq!(fs::read(dir.join(DB_FILE)).expect("ler depois"), garbage);
}

#[test]
fn a_foreign_database_with_tables_and_user_version_0_is_refused_and_left_untouched() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    // Tabela que NÃO se chama `projects`: senão o `CREATE TABLE` do store falharia sozinho.
    raw(&dir)
        .execute_batch("CREATE TABLE outra(x); INSERT INTO outra VALUES (1);")
        .expect("banco de outro programa");
    let before = fs::read(dir.join(DB_FILE)).expect("ler antes");

    assert_eq!(Store::open(&dir).unwrap_err(), Error::NotADatabase);

    assert_eq!(fs::read(dir.join(DB_FILE)).expect("ler depois"), before);
}

#[test]
fn a_foreign_database_with_a_view_and_user_version_0_is_refused_and_left_untouched() {
    let errados = refused_each(vec![(
        "view em v0",
        "CREATE VIEW v AS SELECT 1;".to_string(),
    )]);
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn a_foreign_database_declaring_version_1_is_refused_and_left_untouched() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    raw(&dir)
        .execute_batch("CREATE TABLE outra(x); PRAGMA user_version = 1;")
        .expect("banco estrangeiro com versão 1");
    let before = fs::read(dir.join(DB_FILE)).expect("ler antes");

    assert_eq!(Store::open(&dir).unwrap_err(), Error::NotADatabase);

    assert_eq!(fs::read(dir.join(DB_FILE)).expect("ler depois"), before);
}

#[test]
fn a_version_1_database_with_a_foreign_table_or_wrong_columns_is_refused() {
    let cases = vec![
        (
            "tabela estranha",
            format!("{PROJECTS} CREATE TABLE outra(x); PRAGMA user_version = 1;"),
        ),
        (
            "colunas erradas",
            "CREATE TABLE projects(x BLOB NOT NULL); PRAGMA user_version = 1;".to_string(),
        ),
        (
            "sem projects",
            "PRAGMA user_version = 1;".to_string(),
        ),
        (
            "view estranha",
            format!("{PROJECTS} CREATE VIEW outra AS SELECT 1; PRAGMA user_version = 1;"),
        ),
        (
            "view chamada profiles",
            format!("{PROJECTS} CREATE VIEW profiles AS SELECT 1; PRAGMA user_version = 1;"),
        ),
        (
            "trigger estranho",
            format!(
                "{PROJECTS} CREATE TRIGGER t AFTER INSERT ON projects BEGIN DELETE FROM projects; END; PRAGMA user_version = 1;"
            ),
        ),
        (
            "índice explícito",
            format!("{PROJECTS} CREATE INDEX idx ON projects(root); PRAGMA user_version = 1;"),
        ),
    ];
    let errados = refused_each(cases);
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn a_version_1_database_with_wrong_types_or_no_autoincrement_is_refused() {
    let cases = vec![
        (
            "root TEXT",
            "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root TEXT NOT NULL UNIQUE); PRAGMA user_version = 1;".to_string(),
        ),
        (
            "sem AUTOINCREMENT",
            "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE); PRAGMA user_version = 1;".to_string(),
        ),
        (
            "root nullable",
            "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB UNIQUE); PRAGMA user_version = 1;".to_string(),
        ),
        (
            "sem UNIQUE em root",
            "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL); PRAGMA user_version = 1;".to_string(),
        ),
        (
            "AUTOINCREMENT em literal CHECK",
            "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE, CHECK(root <> 'AUTOINCREMENT')); PRAGMA user_version = 1;".to_string(),
        ),
        (
            "AUTOINCREMENT em nome entre aspas",
            "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE, CONSTRAINT \"AUTOINCREMENT\" CHECK(1)); PRAGMA user_version = 1;".to_string(),
        ),
    ];
    let errados = refused_each(cases);
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn a_version_2_database_with_missing_or_foreign_tables_is_refused() {
    let cases = vec![
        (
            "sem profiles/settings",
            format!("{PROJECTS} PRAGMA user_version = 2;"),
        ),
        (
            "sem projects",
            format!("{PROFILES} {SETTINGS} PRAGMA user_version = 2;"),
        ),
        (
            "sem tabela nenhuma",
            "PRAGMA user_version = 2;".to_string(),
        ),
        (
            "tabela estranha",
            format!(
                "{PROJECTS} {PROFILES} {SETTINGS} CREATE TABLE outra(x); PRAGMA user_version = 2;"
            ),
        ),
        (
            "view estranha",
            format!(
                "{PROJECTS} {PROFILES} {SETTINGS} CREATE VIEW v AS SELECT 1; PRAGMA user_version = 2;"
            ),
        ),
        (
            "trigger em projects",
            format!(
                "{PROJECTS} {PROFILES} {SETTINGS} CREATE TRIGGER t AFTER INSERT ON projects BEGIN DELETE FROM projects WHERE id = NEW.id; END; PRAGMA user_version = 2;"
            ),
        ),
        (
            "índice explícito",
            format!(
                "{PROJECTS} {PROFILES} {SETTINGS} CREATE INDEX idx ON projects(root); PRAGMA user_version = 2;"
            ),
        ),
    ];
    let errados = refused_each(cases);
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn a_version_2_database_with_wrong_columns_defaults_or_no_autoincrement_is_refused() {
    let cases = vec![
        (
            "projects.id sem AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "projects.root TEXT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root TEXT NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "projects.root nullable",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "projects.root sem UNIQUE",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "projects UNIQUE em id em vez de root",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT UNIQUE, root BLOB NOT NULL); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "AUTOINCREMENT só em comentário de bloco",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY /* AUTOINCREMENT */, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "projects.root gerada (hidden)",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL GENERATED ALWAYS AS (X'2f') VIRTUAL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "AUTOINCREMENT só em comentário de linha",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY -- AUTOINCREMENT\n, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "AUTOINCREMENT em nome com crase",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE, CONSTRAINT `AUTOINCREMENT` CHECK(1)); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "AUTOINCREMENT em nome com colchete",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE, CONSTRAINT [AUTOINCREMENT] CHECK(1)); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "AUTOINCREMENT em literal com aspa dobrada",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE, CHECK(root <> 'x'' AUTOINCREMENT')); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "AUTOINCREMENT só em literal CHECK",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE, CHECK(root <> 'AUTOINCREMENT')); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "AUTOINCREMENT só em nome entre aspas",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY, root BLOB NOT NULL UNIQUE, CONSTRAINT \"AUTOINCREMENT\" CHECK(1)); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "projects com coluna gerada",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL UNIQUE, extra TEXT GENERATED ALWAYS AS ('x') VIRTUAL); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "profiles.data TEXT",
            format!(
                "{PROJECTS} CREATE TABLE profiles(project_id INTEGER PRIMARY KEY, data TEXT NOT NULL, first_send INTEGER NOT NULL DEFAULT 0); {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "profiles.first_send sem default",
            format!(
                "{PROJECTS} CREATE TABLE profiles(project_id INTEGER PRIMARY KEY, data BLOB NOT NULL, first_send INTEGER NOT NULL); {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "profiles.first_send com default errado",
            format!(
                "{PROJECTS} CREATE TABLE profiles(project_id INTEGER PRIMARY KEY, data BLOB NOT NULL, first_send INTEGER NOT NULL DEFAULT 1); {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "profiles.project_id sem PK",
            format!(
                "{PROJECTS} CREATE TABLE profiles(project_id INTEGER, data BLOB NOT NULL, first_send INTEGER NOT NULL DEFAULT 0); {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "profiles.data UNIQUE extra",
            format!(
                "{PROJECTS} CREATE TABLE profiles(project_id INTEGER PRIMARY KEY, data BLOB NOT NULL UNIQUE, first_send INTEGER NOT NULL DEFAULT 0); {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "settings.value TEXT",
            format!(
                "{PROJECTS} {PROFILES} CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL); PRAGMA user_version = 2;"
            ),
        ),
        (
            "settings.key sem PK",
            format!(
                "{PROJECTS} {PROFILES} CREATE TABLE settings(key TEXT NOT NULL, value BLOB NOT NULL); PRAGMA user_version = 2;"
            ),
        ),
        (
            "settings.value UNIQUE extra",
            format!(
                "{PROJECTS} {PROFILES} CREATE TABLE settings(key TEXT PRIMARY KEY, value BLOB NOT NULL UNIQUE); PRAGMA user_version = 2;"
            ),
        ),
    ];
    let errados = refused_each(cases);
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn a_version_2_database_with_the_expected_schema_opens() {
    let cases = vec![
        (
            "canônico",
            format!("{PROJECTS} {PROFILES} {SETTINGS} PRAGMA user_version = 2;"),
        ),
        (
            "nomes em caixa mista",
            "CREATE TABLE Projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL UNIQUE); \
             CREATE TABLE PROFILES(project_id INTEGER PRIMARY KEY, data BLOB NOT NULL, first_send INTEGER NOT NULL DEFAULT 0); \
             CREATE TABLE Settings(key TEXT PRIMARY KEY, value BLOB NOT NULL); \
             PRAGMA user_version = 2;"
            .to_string(),
        ),
        (
            "PRIMARY KEY ASC AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY ASC AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "PRIMARY KEY ASC ON CONFLICT ABORT AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY ASC ON CONFLICT ABORT AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "PRIMARY KEY ON CONFLICT ROLLBACK AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY ON CONFLICT ROLLBACK AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "PRIMARY KEY ON CONFLICT ABORT AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY ON CONFLICT ABORT AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "PRIMARY KEY ON CONFLICT FAIL AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY ON CONFLICT FAIL AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "PRIMARY KEY ON CONFLICT IGNORE AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY ON CONFLICT IGNORE AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "PRIMARY KEY ON CONFLICT REPLACE AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY ON CONFLICT REPLACE AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
        (
            "comentário entre PRIMARY KEY e AUTOINCREMENT",
            format!(
                "CREATE TABLE projects(id INTEGER PRIMARY KEY /* entre */ AUTOINCREMENT, root BLOB NOT NULL UNIQUE); {PROFILES} {SETTINGS} PRAGMA user_version = 2;"
            ),
        ),
    ];
    let errados: Vec<String> = cases
        .into_iter()
        .filter_map(|(label, schema)| accepted(&schema, label).err())
        .collect();
    assert!(errados.is_empty(), "{errados:#?}");
}

#[test]
fn a_version_1_database_with_mixed_case_table_names_migrates() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    raw(&dir)
        .execute_batch(
            "CREATE TABLE Projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL UNIQUE); \
             INSERT INTO projects(root) VALUES (X'2f702f61'); \
             PRAGMA user_version = 1;",
        )
        .expect("banco v1 com Projects");
    let store = open(&dir);
    let list = store.list().expect("list");
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].root, Path::new("/p/a"));
    drop(store);
    let conn = raw(&dir);
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("versão");
    assert_eq!(version, 2);
}

#[test]
fn the_database_itself_refuses_the_same_root_twice() {
    // O `add` consulta antes de inserir, então nenhum teste de `add` chega à constraint: aqui o banco é
    // exercido sem passar pelo store, e só o `UNIQUE` do esquema pode recusar.
    let tmp = Tmp::new();
    let dir = tmp.data();
    drop(open(&dir));
    let conn = raw(&dir);
    conn.execute(
        "INSERT INTO projects(root) VALUES (?1)",
        [b"/p/a".as_slice()],
    )
    .expect("1ª inserção");

    let second = conn.execute(
        "INSERT INTO projects(root) VALUES (?1)",
        [b"/p/a".as_slice()],
    );

    assert!(second.is_err(), "o esquema aceitou a mesma raiz duas vezes");
}

#[test]
fn an_existing_database_file_with_open_permissions_is_tightened_to_0600() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    drop(open(&dir));
    let file = dir.join(DB_FILE);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("afrouxar");
    assert_eq!(mode(&file), 0o644, "premissa: o arquivo está aberto");

    drop(open(&dir));

    assert_eq!(mode(&file), 0o600);
}

#[test]
fn a_database_path_that_is_a_symlink_is_refused_and_its_target_is_left_alone() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    let outside = tmp.path().join("outside.db");
    fs::write(&outside, b"").expect("arquivo de fora");
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o644)).expect("modo");
    std::os::unix::fs::symlink(&outside, dir.join(DB_FILE)).expect("link");

    let result = Store::open(&dir);

    assert_eq!(result.unwrap_err(), Error::Unavailable);
    assert_eq!(mode(&outside), 0o644, "o chmod seguiu o link");
    assert_eq!(
        fs::read(&outside).expect("ler"),
        b"",
        "o SQLite escreveu no alvo"
    );
}

#[test]
fn two_stores_opening_a_new_database_at_once_both_succeed() {
    // Uma conexão segura a escrita; o `open` do store lê a versão 0 e fica esperando o `BEGIN IMMEDIATE`.
    // Quando a outra termina de criar o esquema, o `open` tem de reler a versão dentro da transação e
    // seguir, não tentar criar de novo nem tomar a tabela dela por banco estrangeiro.
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    let other = raw(&dir);
    other
        .execute_batch("BEGIN IMMEDIATE")
        .expect("segurar a escrita");

    let dir_for_thread = dir.clone();
    let opener = std::thread::spawn(move || Store::open(&dir_for_thread));
    std::thread::sleep(std::time::Duration::from_millis(400));
    other
        .execute_batch(
            "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL UNIQUE); \
             PRAGMA user_version = 1; COMMIT;",
        )
        .expect("criar o esquema e soltar");

    let result = opener.join().expect("thread");

    assert!(result.is_ok(), "o 2º open falhou: {:?}", result.err());
}

#[test]
fn a_commit_blocked_by_a_reader_fails_and_leaves_the_store_usable() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    let store = open(&dir);
    let reader = raw(&dir);
    // Uma leitura aberta segura a trava compartilhada: o `BEGIN IMMEDIATE` e o `INSERT` do store passam,
    // e só o `COMMIT` (que precisa da trava exclusiva) fica sem poder.
    reader
        .execute_batch("BEGIN; SELECT * FROM projects;")
        .expect("segurar a leitura");

    let result = store.add(Path::new("/p/a"));

    assert_eq!(result.unwrap_err(), Error::Unavailable);
    reader.execute_batch("COMMIT").expect("soltar a leitura");
    assert!(
        store.list().expect("list").is_empty(),
        "o add que falhou não pode ter gravado"
    );
    store
        .add(Path::new("/p/a"))
        .expect("sem o ROLLBACK a transação ficaria aberta e este add falharia");
    assert_eq!(store.list().expect("list").len(), 1);
}

#[test]
fn a_write_blocked_by_another_connection_fails_with_unavailable_instead_of_hanging() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    let store = open(&dir);
    let other = raw(&dir);
    other
        .execute_batch("BEGIN IMMEDIATE")
        .expect("segurar a escrita");

    let started = std::time::Instant::now();
    let result = store.add(Path::new("/p/a"));
    let waited = started.elapsed();

    assert_eq!(result.unwrap_err(), Error::Unavailable);
    // O `busy_timeout` do store é 2 s. Abaixo de 1 s: o timeout foi tirado a zero, ou o `BEGIN` não é
    // `IMMEDIATE` (o SQLite não espera num `BEGIN` comum que já pegou a leitura). Acima de 4 s: o padrão
    // de 5 s do rusqlite, ou seja, o `busy_timeout` do store não está valendo.
    assert!(
        waited >= std::time::Duration::from_secs(1) && waited < std::time::Duration::from_secs(4),
        "esperou {waited:?}"
    );
    other.execute_batch("ROLLBACK").expect("soltar");
    store
        .add(Path::new("/p/a"))
        .expect("depois de solto, grava");
}

#[test]
fn profiles_and_settings_survive_closing_and_reopening() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    let store = open(&dir);
    let id = store.add(Path::new("/p/loja")).expect("add");
    assert_eq!(store.profile(id).expect("profile"), None);
    assert_eq!(store.setting("provider").expect("setting"), None);

    store
        .save_sent_profile(id, None, b"perfil enviado")
        .expect("salvar perfil enviado");
    assert!(store.first_send_done(id).expect("estado"));
    assert_eq!(
        store.replace_profile(id, b"perfil enviado", b"perfil editado depois"),
        Ok(true)
    );
    assert!(
        store.first_send_done(id).expect("estado"),
        "editar o perfil não desfaz o 1º envio confirmado"
    );
    store
        .save_setting("provider", b"bytes do provedor")
        .expect("salvar setting");
    assert_eq!(
        store.profile(id).expect("profile"),
        Some(b"perfil editado depois".to_vec())
    );
    assert_eq!(
        store.setting("provider").expect("setting"),
        Some(b"bytes do provedor".to_vec())
    );
    store
        .save_sent_profile(id, Some(b"perfil editado depois"), b"novo")
        .expect("substituir perfil");
    store
        .save_setting("provider", &[0, 255, 1])
        .expect("substituir setting");
    drop(store);

    let reopened = open(&dir);
    assert_eq!(
        reopened.profile(id).expect("profile"),
        Some(b"novo".to_vec())
    );
    assert!(reopened.first_send_done(id).expect("estado"));
    assert_eq!(
        reopened.setting("provider").expect("setting"),
        Some(vec![0, 255, 1])
    );
}

#[test]
fn saving_a_profile_for_an_unknown_project_is_not_found() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    let id = store.add(Path::new("/p/loja")).expect("add");
    assert_eq!(
        store
            .save_sent_profile(ProjectId::new(999), None, b"x")
            .unwrap_err(),
        Error::NotFound
    );
    assert_eq!(store.profile(ProjectId::new(999)).expect("profile"), None);
    assert_eq!(store.save_sent_profile(id, None, b"x"), Ok(true));
}

#[test]
fn a_sent_profile_is_saved_only_over_what_was_there_when_it_was_sent() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    let id = store.add(Path::new("/p/loja")).expect("add");

    assert_eq!(
        store.save_sent_profile(id, Some(b"sumiu"), b"resposta"),
        Ok(false),
        "esperava um perfil e não há nenhum"
    );
    assert_eq!(store.profile(id).expect("profile"), None);
    assert!(!store.first_send_done(id).expect("estado"));

    assert_eq!(store.save_sent_profile(id, None, b"primeiro"), Ok(true));
    assert!(store.first_send_done(id).expect("estado"));

    assert_eq!(
        store.save_sent_profile(id, None, b"resposta"),
        Ok(false),
        "não havia perfil no envio, agora há"
    );
    assert_eq!(
        store.save_sent_profile(id, Some(b"outro"), b"resposta"),
        Ok(false),
        "o perfil mudou desde o envio"
    );
    assert_eq!(
        store.profile(id).expect("profile"),
        Some(b"primeiro".to_vec())
    );

    assert_eq!(
        store.save_sent_profile(id, Some(b"primeiro"), b"resposta"),
        Ok(true)
    );
    assert_eq!(
        store.profile(id).expect("profile"),
        Some(b"resposta".to_vec())
    );
}

#[test]
fn replacing_a_profile_needs_the_bytes_that_were_read() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    let store = open(&dir);
    let id = store.add(Path::new("/p/loja")).expect("add");
    let other = store.add(Path::new("/p/site")).expect("add");

    assert_eq!(store.replace_profile(id, b"a", b"b"), Ok(false));
    assert_eq!(
        store.profile(id).expect("profile"),
        None,
        "trocar não cria perfil"
    );

    // Uma linha sem o 1º envio confirmado, como a que um banco antigo pode ter.
    raw(&dir)
        .execute(
            "INSERT INTO profiles(project_id, data) VALUES (?1, X'61')",
            [1],
        )
        .expect("linha");
    store.save_sent_profile(other, None, b"a").expect("outro");

    assert_eq!(store.replace_profile(id, b"a", b"b"), Ok(true));
    assert_eq!(store.profile(id).expect("profile"), Some(b"b".to_vec()));
    assert!(
        !store.first_send_done(id).expect("estado"),
        "editar não confirma o 1º envio"
    );
    assert_eq!(
        store.profile(other).expect("profile"),
        Some(b"a".to_vec()),
        "o mesmo conteúdo em outro projeto não é trocado"
    );

    assert_eq!(store.replace_profile(id, b"a", b"c"), Ok(false));
    assert_eq!(store.profile(id).expect("profile"), Some(b"b".to_vec()));
}

#[test]
fn removing_a_project_deletes_its_profile_and_keeps_the_other() {
    let tmp = Tmp::new();
    let store = open(&tmp.data());
    let a = store.add(Path::new("/p/a")).expect("add a");
    let b = store.add(Path::new("/p/b")).expect("add b");
    store
        .save_sent_profile(a, None, b"perfil a")
        .expect("perfil a");
    store
        .save_sent_profile(b, None, b"perfil b")
        .expect("perfil b");

    store.remove(a).expect("remover a");

    assert_eq!(store.profile(a).expect("perfil a"), None);
    assert_eq!(
        store.profile(b).expect("perfil b"),
        Some(b"perfil b".to_vec())
    );
    assert_eq!(
        store.remove(ProjectId::new(999)).unwrap_err(),
        Error::NotFound
    );
    assert_eq!(
        store.profile(b).expect("perfil b"),
        Some(b"perfil b".to_vec())
    );
}

#[test]
fn a_version_1_database_migrates_without_losing_projects() {
    let tmp = Tmp::new();
    let dir = tmp.data();
    fs::create_dir(&dir).expect("pasta");
    {
        let conn = raw(&dir);
        conn.execute_batch(
            "CREATE TABLE projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL UNIQUE); \
             INSERT INTO projects(root) VALUES (X'2f702f61'), (X'2f702f62'); \
             PRAGMA user_version = 1;",
        )
        .expect("banco da versão 1");
    }

    let store = open(&dir);
    let roots: Vec<_> = store
        .list()
        .expect("list")
        .into_iter()
        .map(|p| p.root)
        .collect();
    assert_eq!(roots, vec![PathBuf::from("/p/a"), PathBuf::from("/p/b")]);
    let id = store.list().expect("list")[0].id;
    raw(&dir)
        .execute(
            "INSERT INTO profiles(project_id, data) VALUES (1, X'61')",
            [],
        )
        .expect("perfil sem a marca");
    assert!(!store.first_send_done(id).expect("estado"));
    store
        .save_sent_profile(id, Some(b"a"), b"perfil enviado")
        .expect("salvar enviado");
    assert!(store.first_send_done(id).expect("estado"));
    store.save_setting("chave", b"valor").expect("setting");
    drop(store);

    let conn = raw(&dir);
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("versão");
    assert_eq!(version, 2, "a migração tem de gravar a versão 2");
    drop(conn);

    let reopened = open(&dir);
    assert_eq!(
        reopened.profile(id).expect("profile"),
        Some(b"perfil enviado".to_vec())
    );
    assert!(reopened.first_send_done(id).expect("estado"));
    assert_eq!(
        reopened.setting("chave").expect("setting"),
        Some(b"valor".to_vec())
    );
    assert_eq!(reopened.list().expect("list").len(), 2);
}

#[test]
fn error_texts_never_carry_sqlite_wording() {
    for error in [
        Error::Unavailable,
        Error::NotFound,
        Error::Full,
        Error::NewerVersion,
        Error::NotADatabase,
    ] {
        let text = error.to_string();
        assert!(!text.to_lowercase().contains("sqlite"), "{error:?}: {text}");
        assert!(!text.is_empty());
    }
}

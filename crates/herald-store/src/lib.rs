//! Registro de projetos, perfis e configurações do herald em SQLite (ADR 0006, ADR 0008, ADR 0010).
//!
//! Guarda o caminho da raiz de cada projeto (bytes), o perfil do produto validado (JSON opaco) e
//! configurações chave-valor (como o provedor). Nada de conteúdo de arquivo do repositório, prompt
//! nem resposta bruta da IA (T13). Não conhece o Tauri nem o `herald-core`: a casca canonicaliza o
//! caminho antes de chamar `add`, deriva e escapa o nome de exibição depois de `list`, e valida o
//! JSON antes de gravar. Nenhum tipo do `rusqlite` aparece na API, e o texto de erro do SQLite
//! nunca sai daqui.

#[cfg(not(unix))]
compile_error!("herald-store só suporta Unix (permissões 0700 e 0600; ADR 0006: Linux)");

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

/// Quantos projetos o registro aceita.
pub const MAX_PROJECTS: usize = 1_000;

/// Nome do arquivo do banco dentro da pasta de dados.
pub const DB_FILE: &str = "projects.db";

/// Versão do esquema gravada em `PRAGMA user_version`.
const SCHEMA_VERSION: i64 = 2;

/// Quanto uma escrita espera outra conexão soltar o banco antes de desistir.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// Identificador de um projeto. Não é reaproveitado depois de `remove`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectId(i64);

impl ProjectId {
    /// Valor numérico, para a casca devolver à webview.
    #[must_use]
    pub fn get(self) -> i64 {
        self.0
    }

    /// Vem da webview: não prova que o projeto existe (`get` e `remove` conferem).
    #[must_use]
    pub fn new(value: i64) -> Self {
        Self(value)
    }
}

/// Um projeto registrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub root: PathBuf,
}

/// Erros do registro. Texto fixo: nunca o texto do SQLite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Não foi possível abrir, ler ou gravar o banco.
    Unavailable,
    /// O projeto não existe.
    NotFound,
    /// O registro já tem `MAX_PROJECTS` projetos.
    Full,
    /// O banco foi criado por uma versão mais nova do herald.
    NewerVersion,
    /// O arquivo existe e não é um banco do herald.
    NotADatabase,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Unavailable => "o registro de projetos está indisponível",
            Self::NotFound => "projeto não encontrado",
            Self::Full => "o registro de projetos está cheio",
            Self::NewerVersion => "o registro de projetos é de uma versão mais nova do herald",
            Self::NotADatabase => "o arquivo do registro de projetos não é válido",
        };
        f.write_str(text)
    }
}

impl std::error::Error for Error {}

/// Qualquer falha do SQLite depois de aberto vira `Unavailable`: o texto dele não sai deste crate.
fn unavailable(_: rusqlite::Error) -> Error {
    Error::Unavailable
}

/// Falha ao ler o cabeçalho do arquivo: lixo ou corrompido é `NotADatabase`, o resto é `Unavailable`.
fn header_error(error: &rusqlite::Error) -> Error {
    match error {
        rusqlite::Error::SqliteFailure(failure, _)
            if matches!(
                failure.code,
                rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt
            ) =>
        {
            Error::NotADatabase
        }
        _ => Error::Unavailable,
    }
}

/// Coluna esperada de uma tabela do esquema, como `PRAGMA table_info` a devolve.
struct Column {
    name: &'static str,
    kind: &'static str,
    not_null: bool,
    default: Option<&'static str>,
    pk: i64,
}

const PROJECTS_COLUMNS: [Column; 2] = [
    Column {
        name: "id",
        kind: "INTEGER",
        not_null: false,
        default: None,
        pk: 1,
    },
    Column {
        name: "root",
        kind: "BLOB",
        not_null: true,
        default: None,
        pk: 0,
    },
];

const PROFILES_COLUMNS: [Column; 3] = [
    Column {
        name: "project_id",
        kind: "INTEGER",
        not_null: false,
        default: None,
        pk: 1,
    },
    Column {
        name: "data",
        kind: "BLOB",
        not_null: true,
        default: None,
        pk: 0,
    },
    Column {
        name: "first_send",
        kind: "INTEGER",
        not_null: true,
        default: Some("0"),
        pk: 0,
    },
];

const SETTINGS_COLUMNS: [Column; 2] = [
    Column {
        name: "key",
        kind: "TEXT",
        not_null: false,
        default: None,
        pk: 1,
    },
    Column {
        name: "value",
        kind: "BLOB",
        not_null: true,
        default: None,
        pk: 0,
    },
];

/// Só os objetos esperados (tabelas), sem view, trigger nem índice explícito.
fn has_only_tables(conn: &Connection, expected: &[&str]) -> Result<bool, Error> {
    let mut stmt = conn
        .prepare(
            "SELECT type, name FROM sqlite_master \
             WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\'",
        )
        .map_err(|e| header_error(&e))?;
    let objects: Vec<(String, String)> = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| header_error(&e))?
        .collect::<Result<_, _>>()
        .map_err(|e| header_error(&e))?;
    Ok(objects.len() == expected.len()
        && objects.iter().all(|(kind, name)| {
            kind == "table" && expected.iter().any(|want| name.eq_ignore_ascii_case(want))
        }))
}

fn table_has_columns(conn: &Connection, table: &str, expected: &[Column]) -> Result<bool, Error> {
    let mut stmt = conn
        .prepare(
            "SELECT name, type, \"notnull\", dflt_value, pk, hidden \
             FROM pragma_table_xinfo(?1) ORDER BY cid",
        )
        .map_err(|e| header_error(&e))?;
    let columns: Vec<(String, String, bool, Option<String>, i64, i64)> = stmt
        .query_map([table], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? != 0,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })
        .map_err(|e| header_error(&e))?
        .collect::<Result<_, _>>()
        .map_err(|e| header_error(&e))?;
    Ok(columns.len() == expected.len()
        && columns.iter().zip(expected).all(
            |((name, kind, not_null, default, pk, hidden), want)| {
                *hidden == 0
                    && name.eq_ignore_ascii_case(want.name)
                    && kind.eq_ignore_ascii_case(want.kind)
                    && *not_null == want.not_null
                    && default.as_deref() == want.default
                    && *pk == want.pk
            },
        ))
}

fn table_indexes(
    conn: &Connection,
    table: &str,
) -> Result<Vec<(String, bool, String, bool)>, Error> {
    let mut stmt = conn
        .prepare(
            "SELECT name, \"unique\", origin, partial \
             FROM pragma_index_list(?1) ORDER BY seq",
        )
        .map_err(|e| header_error(&e))?;
    let indexes = stmt
        .query_map([table], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)? != 0,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)? != 0,
            ))
        })
        .map_err(|e| header_error(&e))?
        .collect::<Result<_, _>>()
        .map_err(|e| header_error(&e))?;
    Ok(indexes)
}

fn index_columns(conn: &Connection, index: &str) -> Result<Vec<Option<String>>, Error> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")
        .map_err(|e| header_error(&e))?;
    let columns = stmt
        .query_map([index], |row| row.get::<_, Option<String>>(0))
        .map_err(|e| header_error(&e))?
        .collect::<Result<_, _>>()
        .map_err(|e| header_error(&e))?;
    Ok(columns)
}

/// Os índices da tabela são exatamente os esperados: único, origem, não parcial e colunas.
fn indexes_match(
    conn: &Connection,
    table: &str,
    expected: &[(bool, &str, &[&str])],
) -> Result<bool, Error> {
    let indexes = table_indexes(conn, table)?;
    if indexes.len() != expected.len() {
        return Ok(false);
    }
    for (name, unique, origin, partial) in indexes {
        let columns = index_columns(conn, &name)?;
        let matched = expected
            .iter()
            .any(|(want_unique, want_origin, want_columns)| {
                *want_unique == unique
                    && origin == *want_origin
                    && !partial
                    && columns.len() == want_columns.len()
                    && columns
                        .iter()
                        .zip(want_columns.iter())
                        .all(|(got, want)| got.as_deref() == Some(*want))
            });
        if !matched {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Tokens do SQL, em maiúsculas, descartando comentários e literais/identificadores entre aspas.
fn sql_tokens(sql: &str) -> Vec<String> {
    let bytes = sql.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i < bytes.len() && !(bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/')) {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b'\'' | b'"' | b'`' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == quote {
                        if bytes.get(i + 1) == Some(&quote) {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'[' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
            }
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                tokens.push(String::from_utf8_lossy(&bytes[start..i]).to_ascii_uppercase());
            }
            _ => i += 1,
        }
    }
    tokens
}

fn has_autoincrement(tokens: &[String]) -> bool {
    for (index, token) in tokens.iter().enumerate() {
        if token != "PRIMARY" || tokens.get(index + 1).map(String::as_str) != Some("KEY") {
            continue;
        }
        let mut next = index + 2;
        if matches!(tokens.get(next).map(String::as_str), Some("ASC" | "DESC")) {
            next += 1;
        }
        if tokens.get(next).map(String::as_str) == Some("ON")
            && tokens.get(next + 1).map(String::as_str) == Some("CONFLICT")
            && matches!(
                tokens.get(next + 2).map(String::as_str),
                Some("ROLLBACK" | "ABORT" | "FAIL" | "IGNORE" | "REPLACE")
            )
        {
            next += 3;
        }
        if tokens.get(next).map(String::as_str) == Some("AUTOINCREMENT") {
            return true;
        }
    }
    false
}

fn projects_has_autoincrement(conn: &Connection) -> Result<bool, Error> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master \
             WHERE type = 'table' AND name = 'projects' COLLATE NOCASE",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| header_error(&e))?;
    Ok(sql.is_some_and(|sql| has_autoincrement(&sql_tokens(&sql))))
}

fn validate_projects(conn: &Connection) -> Result<(), Error> {
    if !table_has_columns(conn, "projects", &PROJECTS_COLUMNS)?
        || !indexes_match(conn, "projects", &[(true, "u", &["root"])])?
        || !projects_has_autoincrement(conn)?
    {
        return Err(Error::NotADatabase);
    }
    Ok(())
}

/// Confere o esquema inteiro da versão atual: as três tabelas, as colunas com tipo, `NOT NULL`,
/// default e chave primária (sem coluna gerada), os índices únicos esperados e `AUTOINCREMENT` em
/// `projects` (id não pode ser reaproveitado).
fn validate_schema(conn: &Connection) -> Result<(), Error> {
    if !has_only_tables(conn, &["projects", "profiles", "settings"])? {
        return Err(Error::NotADatabase);
    }
    validate_projects(conn)?;
    if !table_has_columns(conn, "profiles", &PROFILES_COLUMNS)?
        || !indexes_match(conn, "profiles", &[])?
        || !table_has_columns(conn, "settings", &SETTINGS_COLUMNS)?
        || !indexes_match(conn, "settings", &[(true, "pk", &["key"])])?
    {
        return Err(Error::NotADatabase);
    }
    Ok(())
}

/// Roda `f` numa transação que já segura a escrita (`BEGIN IMMEDIATE`): dois processos não decidem
/// sobre o mesmo estado ao mesmo tempo. Qualquer erro desfaz tudo.
fn immediate<T>(
    conn: &Connection,
    f: impl FnOnce(&Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    conn.execute_batch("BEGIN IMMEDIATE").map_err(unavailable)?;
    let result = f(conn).and_then(|value| {
        conn.execute_batch("COMMIT").map_err(unavailable)?;
        Ok(value)
    });
    if result.is_err() {
        // Se o `COMMIT` falhou a transação ainda está aberta; se o `BEGIN` do próximo chamador a
        // encontrasse aberta, ele falharia.
        let _ = conn.execute_batch("ROLLBACK");
    }
    result
}

fn user_version(conn: &Connection) -> Result<i64, rusqlite::Error> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
}

/// Cria a pasta com `0700` (e aperta uma que já existia) e o arquivo com `0600`, antes de o SQLite
/// abrir. Arquivo que existe e não é regular (link, pasta) é recusado.
fn prepare(dir: &Path) -> Result<PathBuf, Error> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|_| Error::Unavailable)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|_| Error::Unavailable)?;

    let path = dir.join(DB_FILE);
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(_) => return Err(Error::Unavailable),
    }
    let meta = fs::symlink_metadata(&path).map_err(|_| Error::Unavailable)?;
    if !meta.is_file() {
        return Err(Error::Unavailable);
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .map_err(|_| Error::Unavailable)?;
    Ok(path)
}

/// O registro aberto.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Abre (ou cria) o registro em `dir/projects.db`.
    ///
    /// # Errors
    /// `Unavailable`, `NewerVersion` ou `NotADatabase`; o arquivo não é alterado nos dois últimos.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        let path = prepare(dir)?;
        let conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(unavailable)?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(unavailable)?;

        // Leitura sem escrever: arquivo que não é SQLite falha aqui, sem ser tocado.
        let version = user_version(&conn).map_err(|e| header_error(&e))?;
        if version > SCHEMA_VERSION {
            return Err(Error::NewerVersion);
        }
        if version < SCHEMA_VERSION {
            immediate(&conn, Self::create_schema)?;
        } else {
            validate_schema(&conn)?;
        }
        Ok(Self { conn })
    }

    /// Dentro da transação: rele a versão (outro processo pode ter criado o esquema entre a leitura
    /// e o `BEGIN`) e recusa um banco que já tem tabelas e não é nosso. Um banco v1 (só `projects`)
    /// ganha `profiles` e `settings` sem tocar nos projetos.
    fn create_schema(conn: &Connection) -> Result<(), Error> {
        let version = user_version(conn).map_err(|e| header_error(&e))?;
        if version > SCHEMA_VERSION {
            return Err(Error::NewerVersion);
        }
        if version == SCHEMA_VERSION {
            return validate_schema(conn);
        }
        if version == 1 {
            if !has_only_tables(conn, &["projects"])? {
                return Err(Error::NotADatabase);
            }
            validate_projects(conn)?;
            conn.execute_batch(&format!(
                "CREATE TABLE profiles(\
                     project_id INTEGER PRIMARY KEY, \
                     data BLOB NOT NULL, \
                     first_send INTEGER NOT NULL DEFAULT 0\
                 ); \
                 CREATE TABLE settings(\
                     key TEXT PRIMARY KEY, \
                     value BLOB NOT NULL\
                 ); \
                 PRAGMA user_version = {SCHEMA_VERSION};"
            ))
            .map_err(unavailable)?;
            return Ok(());
        }
        if version != 0 {
            return Err(Error::NotADatabase);
        }
        if !has_only_tables(conn, &[])? {
            return Err(Error::NotADatabase);
        }
        conn.execute_batch(&format!(
            "CREATE TABLE projects(\
                 id INTEGER PRIMARY KEY AUTOINCREMENT, \
                 root BLOB NOT NULL UNIQUE\
             ); \
             CREATE TABLE profiles(\
                 project_id INTEGER PRIMARY KEY, \
                 data BLOB NOT NULL, \
                 first_send INTEGER NOT NULL DEFAULT 0\
             ); \
             CREATE TABLE settings(\
                 key TEXT PRIMARY KEY, \
                 value BLOB NOT NULL\
             ); \
             PRAGMA user_version = {SCHEMA_VERSION};"
        ))
        .map_err(unavailable)
    }

    /// Registra a raiz; se já existe, devolve o id existente (também com o teto cheio).
    ///
    /// # Errors
    /// `Full` ou `Unavailable`.
    pub fn add(&self, root: &Path) -> Result<ProjectId, Error> {
        let bytes = root.as_os_str().as_bytes();
        immediate(&self.conn, |conn| {
            let existing: Option<i64> = conn
                .query_row("SELECT id FROM projects WHERE root = ?1", [bytes], |row| {
                    row.get(0)
                })
                .optional()
                .map_err(unavailable)?;
            if let Some(id) = existing {
                return Ok(ProjectId(id));
            }
            let count: i64 = conn
                .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))
                .map_err(unavailable)?;
            if !usize::try_from(count).is_ok_and(|n| n < MAX_PROJECTS) {
                return Err(Error::Full);
            }
            conn.execute("INSERT INTO projects(root) VALUES (?1)", [bytes])
                .map_err(unavailable)?;
            Ok(ProjectId(conn.last_insert_rowid()))
        })
    }

    /// Até `MAX_PROJECTS` projetos, por id crescente.
    ///
    /// # Errors
    /// `Unavailable`.
    pub fn list(&self) -> Result<Vec<Project>, Error> {
        let limit = i64::try_from(MAX_PROJECTS).unwrap_or(i64::MAX);
        let mut statement = self
            .conn
            .prepare("SELECT id, root FROM projects ORDER BY id LIMIT ?1")
            .map_err(unavailable)?;
        let rows = statement
            .query_map([limit], |row| {
                let id: i64 = row.get(0)?;
                let root: Vec<u8> = row.get(1)?;
                Ok(Project {
                    id: ProjectId(id),
                    root: PathBuf::from(OsString::from_vec(root)),
                })
            })
            .map_err(unavailable)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(unavailable)
    }

    /// Um projeto pelo id.
    ///
    /// # Errors
    /// `NotFound` ou `Unavailable`.
    pub fn get(&self, id: ProjectId) -> Result<Project, Error> {
        let root: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT root FROM projects WHERE id = ?1", [id.0], |row| {
                row.get(0)
            })
            .optional()
            .map_err(unavailable)?;
        root.map(|bytes| Project {
            id,
            root: PathBuf::from(OsString::from_vec(bytes)),
        })
        .ok_or(Error::NotFound)
    }

    /// Apaga só a linha do registro (e o perfil do projeto, se houver) na mesma transação; nunca
    /// toca na pasta do usuário.
    ///
    /// # Errors
    /// `NotFound` ou `Unavailable`.
    pub fn remove(&self, id: ProjectId) -> Result<(), Error> {
        immediate(&self.conn, |conn| {
            let removed = conn
                .execute("DELETE FROM projects WHERE id = ?1", [id.0])
                .map_err(unavailable)?;
            if removed == 0 {
                return Err(Error::NotFound);
            }
            conn.execute("DELETE FROM profiles WHERE project_id = ?1", [id.0])
                .map_err(unavailable)?;
            Ok(())
        })
    }

    /// O perfil do produto gravado do projeto, se houver. O JSON já foi validado pela casca.
    ///
    /// # Errors
    /// `Unavailable`.
    pub fn profile(&self, id: ProjectId) -> Result<Option<Vec<u8>>, Error> {
        self.conn
            .query_row(
                "SELECT data FROM profiles WHERE project_id = ?1",
                [id.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(unavailable)
    }

    /// Troca o perfil guardado por `data` se ele ainda for, byte a byte, `read`, **sem** marcar o
    /// primeiro envio nem criar perfil. `false`: nada foi gravado. Comparar e gravar são um só
    /// comando SQL, então outro processo não escreve no meio.
    ///
    /// # Errors
    /// `Unavailable`.
    pub fn replace_profile(&self, id: ProjectId, read: &[u8], data: &[u8]) -> Result<bool, Error> {
        let changed = self
            .conn
            .execute(
                "UPDATE profiles SET data = ?3 WHERE project_id = ?1 AND data = ?2",
                params![id.0, read, data],
            )
            .map_err(unavailable)?;
        Ok(changed == 1)
    }

    /// Grava o perfil devolvido por uma geração que já passou pela confirmação do 1º envio (`T2`) e
    /// marca o projeto como confirmado. Só grava se o perfil atual for o `expected`, os bytes lidos
    /// quando o envio saiu (`None`: não havia perfil); senão devolve `false` e não muda nada.
    /// A leitura e a gravação são a mesma transação. Projeto que não existe é `NotFound`.
    ///
    /// # Errors
    /// `NotFound` ou `Unavailable`.
    pub fn save_sent_profile(
        &self,
        id: ProjectId,
        expected: Option<&[u8]>,
        data: &[u8],
    ) -> Result<bool, Error> {
        immediate(&self.conn, |conn| {
            let exists: Option<i64> = conn
                .query_row("SELECT 1 FROM projects WHERE id = ?1", [id.0], |row| {
                    row.get(0)
                })
                .optional()
                .map_err(unavailable)?;
            if exists.is_none() {
                return Err(Error::NotFound);
            }
            let current: Option<Vec<u8>> = conn
                .query_row(
                    "SELECT data FROM profiles WHERE project_id = ?1",
                    [id.0],
                    |row| row.get(0),
                )
                .optional()
                .map_err(unavailable)?;
            if current.as_deref() != expected || expected.is_none() {
                return Ok(false);
            }
            conn.execute(
                "INSERT INTO profiles(project_id, data, first_send) VALUES (?1, ?2, 1) \
                 ON CONFLICT(project_id) DO UPDATE SET data = excluded.data, first_send = 1",
                params![id.0, data],
            )
            .map_err(unavailable)?;
            Ok(true)
        })
    }

    /// O projeto já teve um primeiro envio confirmado e gravado?
    ///
    /// # Errors
    /// `Unavailable`.
    pub fn first_send_done(&self, id: ProjectId) -> Result<bool, Error> {
        let done: Option<i64> = self
            .conn
            .query_row(
                "SELECT first_send FROM profiles WHERE project_id = ?1",
                [id.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(unavailable)?;
        Ok(done.is_some_and(|value| value != 0))
    }

    /// Um valor de configuração (por exemplo, o provedor) pelo nome.
    ///
    /// # Errors
    /// `Unavailable`.
    pub fn setting(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(unavailable)
    }

    /// Grava (ou substitui) um valor de configuração.
    ///
    /// # Errors
    /// `Unavailable`.
    pub fn save_setting(&self, key: &str, value: &[u8]) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO settings(key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(unavailable)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    /// Sem `ORDER BY` o SQLite devolve em ordem de rowid porque o plano é uma varredura da tabela, e
    /// nenhum teste de ordem de fora pega a falta da cláusula. `reverse_unordered_selects` inverte a
    /// ordem de tudo o que NÃO tem `ORDER BY`: com a cláusula o resultado não muda, sem ela inverte.
    #[test]
    fn the_list_is_ordered_by_id_even_when_the_planner_would_not() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let dir = std::env::temp_dir().join(format!(
            "herald-store-unit-{}-{}-{nanos:x}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let store = Store::open(&dir).expect("abrir o registro");
        for root in ["/p/a", "/p/b", "/p/c"] {
            store.add(Path::new(root)).expect("add");
        }
        store
            .conn
            .execute_batch("PRAGMA reverse_unordered_selects = ON")
            .expect("pragma");

        let ids: Vec<i64> = store
            .list()
            .expect("list")
            .iter()
            .map(|p| p.id.get())
            .collect();
        drop(store);
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(ids.len(), 3, "premissa: 3 projetos");
        assert!(
            ids.windows(2).all(|w| w[0] < w[1]),
            "fora de ordem: {ids:?}"
        );
    }
}

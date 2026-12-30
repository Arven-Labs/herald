//! Adaptador entre o registro de projetos (`herald-store`, ADR 0008) e a tela (ADR 0006, fatia 3b).
//! Lógica sem Tauri, com a pasta de dados injetada: os testes rodam no CI sem janela. Não depende de
//! `lib.rs` (a orquestração do scan fica lá). Cada função abre o store, usa e larga a conexão: não há
//! estado de conexão na sessão, então nenhuma trava fica presa durante um scan e consertar o arquivo
//! basta para o aviso sumir na ação seguinte.
//!
//! Tudo que volta à webview sai daqui já escapado (`escape` do núcleo) e os avisos são `&'static str`:
//! o compilador garante que nenhum texto do SQLite chega à tela (ADR 0008 §5).

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use herald_core::escape::escape;
use herald_store::{Error, Project, ProjectId, Store};
use serde::Serialize;

/// A pasta de dados do app, ou o motivo de não haver uma utilizável. É o único estado que o Tauri
/// gerencia: cada comando abre o store nela.
pub type DataDir = Result<PathBuf, Error>;

/// Aviso fixo: o teto de projetos do registro está cheio (`Full`).
pub const NOTICE_FULL: &str =
    "limite de 1.000 projetos: este não foi registrado; remova algum da lista e importe de novo";
/// Aviso fixo: o registro não pôde ser usado (abrir, ler ou gravar falhou). Vale para causas que
/// passam (outro herald segurando o banco) e para as que não passam (pasta de outro usuário,
/// `projects.db` que é link, falha de `app_data_dir()`), então não promete que tentar de novo
/// resolve nem diz o que foi ou não salvo.
pub const NOTICE_UNAVAILABLE: &str = "não foi possível usar o registro de projetos. Se repetir, confira a pasta de dados do app e reinicie o herald";
/// Aviso fixo: o registro foi criado por uma versão mais nova do herald.
pub const NOTICE_NEWER_VERSION: &str =
    "o registro foi criado por uma versão mais nova do herald: atualize o app";
/// Aviso fixo: o arquivo do registro não é um registro do herald.
pub const NOTICE_NOT_A_DATABASE: &str =
    "o arquivo projects.db, na pasta de dados do app, não é um registro do herald: mova ou apague o arquivo";
/// Aviso fixo: o projeto pedido já não está no registro.
pub const NOTICE_NOT_FOUND: &str = "esse projeto já não estava no registro";
/// Aviso fixo: a remoção foi gravada, mas a lista não pôde ser relida depois dela.
pub const NOTICE_REMOVED_NOT_RELISTED: &str =
    "o projeto foi removido do registro, mas a lista não pôde ser relida";

/// Um projeto como a tela o vê: textos já escapados, nunca bytes de caminho.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectView {
    pub id: i64,
    pub name: String,
    pub root: String,
}

/// A lista que a tela mostra, com o aviso fixo (se houver).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectList {
    /// `None`: o registro não pôde ser lido (não confundir com lista lida e vazia).
    pub projects: Option<Vec<ProjectView>>,
    pub notice: Option<&'static str>,
    /// `true` só quando `remove` apagou a linha, mesmo que a releitura da lista tenha falhado.
    pub removed: bool,
}

/// Por que a raiz de um projeto não pôde ser lida do registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootError {
    Store(Error),
    /// A linha do banco traz um caminho que não é absoluto (arquivo editado à mão).
    NotAbsolute,
}

/// Transforma o resultado de `app_data_dir()` na pasta de dados do app. Recusa caminho que não é
/// absoluto: o SQLite embutido compila com URI e um `dir` começado por `file:` viraria URI (P-13 7).
pub fn data_dir<E>(found: Result<PathBuf, E>) -> DataDir {
    match found {
        Ok(path) if path.is_absolute() => Ok(path),
        _ => Err(Error::Unavailable),
    }
}

/// O aviso fixo de um erro do registro.
#[must_use]
pub fn notice_for(error: Error) -> &'static str {
    match error {
        Error::Full => NOTICE_FULL,
        Error::Unavailable => NOTICE_UNAVAILABLE,
        Error::NewerVersion => NOTICE_NEWER_VERSION,
        Error::NotADatabase => NOTICE_NOT_A_DATABASE,
        Error::NotFound => NOTICE_NOT_FOUND,
    }
}

/// Maior id que um `number` do JavaScript guarda com exatidão (2^53 − 1). Acima disso dois ids
/// viram o mesmo número na tela e **Remover** apagaria a linha errada; só um arquivo editado à mão
/// chega lá (`AUTOINCREMENT` começa em 1).
const MAX_EXACT_ID: u64 = (1 << 53) - 1;

/// O projeto como a tela o vê, ou `None` se o id não cabe com exatidão num `number` do JavaScript.
#[must_use]
pub fn view_of(project: &Project) -> Option<ProjectView> {
    let id = project.id.get();
    if id.unsigned_abs() > MAX_EXACT_ID {
        return None;
    }
    let root = project.root.as_os_str().as_bytes();
    // Sem `file_name` (a raiz `/`), o nome é a própria raiz.
    let name = project
        .root
        .file_name()
        .map_or_else(|| escape(root), |name| escape(name.as_bytes()));
    Some(ProjectView {
        id,
        name,
        root: escape(root),
    })
}

fn open_store(dir: &DataDir) -> Result<Store, Error> {
    match dir {
        Ok(path) => Store::open(path),
        Err(error) => Err(*error),
    }
}

fn views(projects: &[Project]) -> Vec<ProjectView> {
    projects.iter().filter_map(view_of).collect()
}

fn unavailable(error: Error) -> ProjectList {
    ProjectList {
        projects: Some(Vec::new()),
        notice: Some(notice_for(error)),
        removed: false,
    }
}

/// Os projetos registrados (`Some`, possivelmente vazio) ou `None` com o aviso do motivo.
#[must_use]
pub fn list(dir: &DataDir) -> ProjectList {
    match open_store(dir).and_then(|store| store.list()) {
        Ok(projects) => ProjectList {
            projects: Some(views(&projects)),
            notice: None,
            removed: false,
        },
        Err(error) => unavailable(error),
    }
}

/// Registra a raiz (já canônica). Devolve o aviso se não foi possível.
#[must_use]
pub fn register(dir: &DataDir, root: &Path) -> Option<&'static str> {
    open_store(dir)
        .and_then(|store| store.add(root))
        .err()
        .map(notice_for)
}

/// A raiz registrada de um projeto.
///
/// # Errors
/// `Store(NotFound)`, outro erro do registro, ou `NotAbsolute`.
pub fn root_of(dir: &DataDir, id: i64) -> Result<PathBuf, RootError> {
    let store = open_store(dir).map_err(RootError::Store)?;
    let project = store.get(ProjectId::new(id)).map_err(RootError::Store)?;
    // O arquivo do registro é editável por fora: a raiz relativa seria varrida a partir da pasta
    // atual do processo (P-13 11).
    if project.root.is_absolute() {
        Ok(project.root)
    } else {
        Err(RootError::NotAbsolute)
    }
}

/// Remove o projeto do registro (nunca toca na pasta) e devolve a lista atual. Um id que já não
/// existe não é erro para quem pediu (o resultado é o mesmo), mas o aviso diz isso.
#[must_use]
pub fn remove(dir: &DataDir, id: i64) -> ProjectList {
    let store = match open_store(dir) {
        Ok(store) => store,
        Err(error) => return unavailable(error),
    };
    let removed = store.remove(ProjectId::new(id));
    let did_remove = removed.is_ok();
    match (store.list(), removed) {
        (Ok(projects), removed) => ProjectList {
            projects: Some(views(&projects)),
            notice: removed.err().map(notice_for),
            removed: did_remove,
        },
        // A linha já foi apagada (autocommit): só a releitura falhou, e o texto não pode dizer que
        // nada foi salvo.
        (Err(_), Ok(())) => ProjectList {
            projects: None,
            notice: Some(NOTICE_REMOVED_NOT_RELISTED),
            removed: true,
        },
        (Err(error), Err(_)) => unavailable(error),
    }
}

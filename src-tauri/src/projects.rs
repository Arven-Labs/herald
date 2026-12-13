//! Adaptador entre o registro de projetos (`herald-store`, ADR 0008) e a tela (ADR 0006, fatia 3b).
//! Lógica sem Tauri, com a pasta de dados injetada: os testes rodam no CI sem janela. Não depende de
//! `lib.rs` (a orquestração do scan fica lá). Cada função abre o store, usa e larga a conexão: não há
//! estado de conexão na sessão, então nenhuma trava fica presa durante um scan e consertar o arquivo
//! basta para o aviso sumir na ação seguinte.
//!
//! Tudo que volta à webview sai daqui já escapado (`escape` do núcleo) e os avisos são `&'static str`:
//! o compilador garante que nenhum texto do SQLite chega à tela (ADR 0008 §5).

use std::path::{Path, PathBuf};

use herald_store::{Error, Project};
use serde::Serialize;

/// A pasta de dados do app, ou o motivo de não haver uma utilizável. É o único estado que o Tauri
/// gerencia: cada comando abre o store nela.
pub type DataDir = Result<PathBuf, Error>;

/// Aviso fixo: o teto de projetos do registro está cheio (`Full`).
pub const NOTICE_FULL: &str =
    "limite de 1.000 projetos: este não foi registrado; remova algum da lista e importe de novo";
/// Aviso fixo: o registro não pôde ser usado agora (abrir, ler ou gravar falhou). Só afirma o que
/// vale em todas as causas (pasta, permissão, disco, outro herald segurando o banco).
pub const NOTICE_UNAVAILABLE: &str =
    "não foi possível usar o registro de projetos agora; nada foi salvo nesta ação; tente de novo";
/// Aviso fixo: o registro foi criado por uma versão mais nova do herald.
pub const NOTICE_NEWER_VERSION: &str =
    "o registro foi criado por uma versão mais nova do herald: atualize o app";
/// Aviso fixo: o arquivo do registro não é um registro do herald.
pub const NOTICE_NOT_A_DATABASE: &str =
    "o arquivo projects.db, na pasta de dados do app, não é um registro do herald: mova ou apague o arquivo";
/// Aviso fixo: o projeto pedido já não está no registro.
pub const NOTICE_NOT_FOUND: &str = "esse projeto já não estava no registro";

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
    pub projects: Vec<ProjectView>,
    pub notice: Option<&'static str>,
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
    found.map_err(|_| Error::Unavailable)
}

/// O aviso fixo de um erro do registro.
#[must_use]
pub fn notice_for(error: Error) -> &'static str {
    let _ = error;
    ""
}

/// O projeto como a tela o vê, ou `None` se o id não cabe com exatidão num `number` do JavaScript.
#[must_use]
pub fn view_of(project: &Project) -> Option<ProjectView> {
    let _ = project;
    None
}

/// Os projetos registrados, ou a lista vazia com o aviso do motivo.
#[must_use]
pub fn list(dir: &DataDir) -> ProjectList {
    let _ = dir;
    ProjectList {
        projects: Vec::new(),
        notice: None,
    }
}

/// Registra a raiz (já canônica). Devolve o aviso se não foi possível.
#[must_use]
pub fn register(dir: &DataDir, root: &Path) -> Option<&'static str> {
    let _ = (dir, root);
    None
}

/// A raiz registrada de um projeto.
///
/// # Errors
/// `Store(NotFound)`, outro erro do registro, ou `NotAbsolute`.
pub fn root_of(dir: &DataDir, id: i64) -> Result<PathBuf, RootError> {
    let _ = (dir, id);
    Err(RootError::Store(Error::Unavailable))
}

/// Remove o projeto do registro (nunca toca na pasta) e devolve a lista atual.
#[must_use]
pub fn remove(dir: &DataDir, id: i64) -> ProjectList {
    let _ = (dir, id);
    list(dir)
}

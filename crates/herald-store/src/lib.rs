//! Registro de projetos do herald em SQLite (ADR 0006, fatia 3; ADR 0008).
//!
//! Guarda só o caminho da raiz de cada projeto (bytes), nada de conteúdo nem de nome de arquivo (ADR 0005,
//! T13). Não conhece o Tauri nem o `herald-core`: a casca canonicaliza o caminho antes de chamar `add` e
//! deriva e escapa o nome de exibição depois de `list`. Nenhum tipo do `rusqlite` aparece na API.
//!
//! ESQUELETO (rodada vermelha): toda função devolve o erro fixo ou o vazio, para os testes caírem por
//! asserção. A implementação vem no commit seguinte.

#[cfg(not(unix))]
compile_error!("herald-store só suporta Unix (permissões 0700 e 0600; ADR 0006: Linux)");

use std::fmt;
use std::path::{Path, PathBuf};

/// Quantos projetos o registro aceita.
pub const MAX_PROJECTS: usize = 1_000;

/// Nome do arquivo do banco dentro da pasta de dados.
pub const DB_FILE: &str = "projects.db";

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

/// O registro aberto.
#[derive(Debug)]
pub struct Store {
    // Esqueleto: nunca preenchido. Existe para o tipo ter `Drop` (os testes fazem `drop(store)`) e para
    // o `rusqlite` estar em uso.
    _conn: Option<rusqlite::Connection>,
}

impl Store {
    /// Abre (ou cria) o registro em `dir/projects.db`.
    ///
    /// # Errors
    /// `Unavailable`, `NewerVersion` ou `NotADatabase`; o arquivo não é alterado nos dois últimos.
    pub fn open(_dir: &Path) -> Result<Self, Error> {
        Err(Error::Unavailable)
    }

    /// Registra a raiz; se já existe, devolve o id existente (também com o teto cheio).
    ///
    /// # Errors
    /// `Full` ou `Unavailable`.
    pub fn add(&self, _root: &Path) -> Result<ProjectId, Error> {
        Err(Error::Unavailable)
    }

    /// Até `MAX_PROJECTS` projetos, por id crescente.
    ///
    /// # Errors
    /// `Unavailable`.
    pub fn list(&self) -> Result<Vec<Project>, Error> {
        Ok(Vec::new())
    }

    /// Um projeto pelo id.
    ///
    /// # Errors
    /// `NotFound` ou `Unavailable`.
    pub fn get(&self, _id: ProjectId) -> Result<Project, Error> {
        Err(Error::Unavailable)
    }

    /// Apaga só a linha do registro; nunca toca na pasta do usuário.
    ///
    /// # Errors
    /// `NotFound` ou `Unavailable`.
    pub fn remove(&self, _id: ProjectId) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

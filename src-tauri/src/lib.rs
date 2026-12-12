//! Lógica da casca Tauri do herald (ADR 0006, fatia 2a), sem tocar na janela: o seletor de pasta
//! é injetado em `import_with`, para os testes rodarem no CI sem ambiente gráfico. A casca
//! (`main.rs` e o comando do Tauri) só liga a janela a esta função.
//!
//! ESQUELETO: compila e falha por asserção; a implementação vem depois dos testes.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use herald_core::limits::{Limits, LimitsError};
use serde::{Deserialize, Serialize};

/// Texto fixo quando o seletor foi cancelado ou não abriu (a API só devolve `None` nos dois casos).
pub const CANCELLED: &str = "nenhuma pasta escolhida";
/// Texto fixo quando já há uma importação em andamento.
pub const BUSY: &str = "já há uma importação em andamento";

/// Tetos que a janela pode mudar; o que faltar fica no padrão do núcleo. Valida em `Limits::new`.
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsInput {
    pub max_file_bytes: Option<u64>,
    pub max_total_bytes: Option<u64>,
    pub max_permitted_files: Option<u64>,
    pub max_entries: Option<u64>,
    pub max_depth: Option<u64>,
    pub max_component_bytes: Option<u64>,
    pub max_path_bytes: Option<u64>,
    pub max_pruned_entries: Option<u64>,
    pub max_gitignore_bytes: Option<u64>,
    pub max_gitignore_total_bytes: Option<u64>,
    pub max_gitignore_globs: Option<u64>,
    pub max_gitignore_work: Option<u64>,
}

impl LimitsInput {
    /// Padrão do núcleo com os campos presentes trocados, e validado.
    ///
    /// # Errors
    /// O primeiro campo fora da faixa (`Limits::new`) ou que não cabe em `usize`.
    pub fn to_limits(&self) -> Result<Limits, LimitsError> {
        Ok(Limits::default())
    }
}

/// O que a janela recebe de volta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A varredura terminou (completa, incompleta ou com teto excedido: está no texto).
    Listing,
    Cancelled,
    Busy,
    InvalidLimits,
    RootUnreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportReply {
    pub kind: Kind,
    pub text: String,
}

/// Trava de "importação em andamento". Solta quando a guarda sai de escopo, em qualquer desfecho.
#[derive(Debug, Default)]
pub struct ImportGuard {
    busy: AtomicBool,
}

/// Prova de que a trava está presa; ao cair, solta.
#[derive(Debug)]
pub struct Held<'a> {
    guard: &'a ImportGuard,
}

impl ImportGuard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `None` se já há uma importação em andamento.
    pub fn try_acquire(&self) -> Option<Held<'_>> {
        let _ = &self.busy;
        None
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let _ = self.guard;
    }
}

/// Uma importação: trava, valida os tetos, pede a pasta, varre e devolve o texto da CLI.
pub fn import_with(
    _guard: &ImportGuard,
    _input: &LimitsInput,
    _pick: impl FnOnce() -> Option<PathBuf>,
) -> ImportReply {
    ImportReply {
        kind: Kind::RootUnreadable,
        text: String::new(),
    }
}

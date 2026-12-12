//! Casca Tauri do herald (ADR 0006, fatia 2a). A lógica fica em `import_with`, sem janela: o seletor
//! de pasta é injetado, para os testes rodarem no CI sem ambiente gráfico. `run` e o comando
//! `import_folder` só ligam a janela a ela.
//!
//! Fronteira de confiança (ADR 0005, T8): a webview exibe nomes de arquivo de um repositório não
//! confiável. Ela **não escolhe caminho**: o seletor abre no Rust e o único dado que ela manda são
//! tetos opcionais (`deny_unknown_fields` recusa qualquer outro campo, inclusive `path`). Todo
//! caminho que volta a ela passa pelo `escape` do núcleo.

use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use herald_core::escape::escape;
use herald_core::limits::{Limits, LimitsError, LimitsSpec};
use herald_core::render::render;
use herald_core::scan::scan;
use serde::{Deserialize, Serialize};
use tauri_plugin_dialog::DialogExt;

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

fn to_usize(field: &'static str, value: u64) -> Result<usize, LimitsError> {
    usize::try_from(value).map_err(|_| LimitsError::TooLarge(field))
}

impl LimitsInput {
    /// Padrão do núcleo com os campos presentes trocados, e validado.
    ///
    /// # Errors
    /// O primeiro campo fora da faixa (`Limits::new`) ou que não cabe em `usize`.
    pub fn to_limits(&self) -> Result<Limits, LimitsError> {
        let mut spec = LimitsSpec::default();
        if let Some(v) = self.max_file_bytes {
            spec.max_file_bytes = v;
        }
        if let Some(v) = self.max_total_bytes {
            spec.max_total_bytes = v;
        }
        if let Some(v) = self.max_permitted_files {
            spec.max_permitted_files = to_usize("max_permitted_files", v)?;
        }
        if let Some(v) = self.max_entries {
            spec.max_entries = to_usize("max_entries", v)?;
        }
        if let Some(v) = self.max_depth {
            spec.max_depth = to_usize("max_depth", v)?;
        }
        if let Some(v) = self.max_component_bytes {
            spec.max_component_bytes = to_usize("max_component_bytes", v)?;
        }
        if let Some(v) = self.max_path_bytes {
            spec.max_path_bytes = to_usize("max_path_bytes", v)?;
        }
        if let Some(v) = self.max_pruned_entries {
            spec.max_pruned_entries = to_usize("max_pruned_entries", v)?;
        }
        if let Some(v) = self.max_gitignore_bytes {
            spec.max_gitignore_bytes = v;
        }
        if let Some(v) = self.max_gitignore_total_bytes {
            spec.max_gitignore_total_bytes = v;
        }
        if let Some(v) = self.max_gitignore_globs {
            spec.max_gitignore_globs = v;
        }
        if let Some(v) = self.max_gitignore_work {
            spec.max_gitignore_work = v;
        }
        Limits::new(spec)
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

fn reply(kind: Kind, text: impl Into<String>) -> ImportReply {
    ImportReply {
        kind,
        text: text.into(),
    }
}

/// Trava de "importação em andamento". Solta quando a guarda sai de escopo, em qualquer desfecho.
#[derive(Debug, Default)]
pub struct ImportGuard {
    busy: AtomicBool,
}

/// Prova de que a trava está presa; ao cair (fim, erro ou pânico), solta.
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
        self.busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Held { guard: self })
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.guard.busy.store(false, Ordering::Release);
    }
}

fn invalid_limits_text(error: LimitsError) -> String {
    // Só o nome do campo (nosso) e um motivo fixo: o valor digitado nunca volta para a tela.
    let (field, why) = match error {
        LimitsError::Zero(field) => (field, "precisa ser maior que zero"),
        LimitsError::TooLarge(field) => (field, "passa do máximo permitido"),
    };
    format!("teto inválido ({field}): {why}")
}

/// Uma importação: trava, valida os tetos, pede a pasta, varre e devolve o texto da CLI.
pub fn import_with(
    guard: &ImportGuard,
    input: &LimitsInput,
    pick: impl FnOnce() -> Option<PathBuf>,
) -> ImportReply {
    let Some(_held) = guard.try_acquire() else {
        return reply(Kind::Busy, BUSY);
    };
    let limits = match input.to_limits() {
        Ok(limits) => limits,
        Err(error) => return reply(Kind::InvalidLimits, invalid_limits_text(error)),
    };
    let Some(chosen) = pick() else {
        return reply(Kind::Cancelled, CANCELLED);
    };
    let unreadable = || {
        reply(
            Kind::RootUnreadable,
            format!(
                "a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem acesso): {}",
                escape(chosen.as_os_str().as_bytes())
            ),
        )
    };
    // A raiz pode ser symlink (escolha do usuário, ADR 0006); o texto mostra o destino resolvido e é
    // ele que se varre, como na CLI.
    let Ok(root) = std::fs::canonicalize(&chosen) else {
        return unreadable();
    };
    let Ok(result) = scan(&root, &limits) else {
        return unreadable();
    };
    reply(Kind::Listing, render(root.as_os_str().as_bytes(), &result))
}

/// O único comando que a webview pode chamar (`build.rs` e `capabilities/default.json`). O seletor
/// abre aqui, numa thread de bloqueio: `blocking_pick_folder` não pode rodar na thread da janela.
#[tauri::command]
async fn import_folder(
    app: tauri::AppHandle,
    guard: tauri::State<'_, Arc<ImportGuard>>,
    limits: LimitsInput,
) -> Result<ImportReply, String> {
    let guard = Arc::clone(guard.inner());
    tauri::async_runtime::spawn_blocking(move || {
        import_with(&guard, &limits, || {
            app.dialog()
                .file()
                .blocking_pick_folder()
                .and_then(|path| path.into_path().ok())
        })
    })
    .await
    .map_err(|_| "a importação falhou".to_string())
}

/// Abre a janela. Só o plugin de diálogo é registrado, e nenhuma capability o expõe à webview.
///
/// # Panics
/// Se o Tauri não conseguir abrir a janela (sem ambiente gráfico, por exemplo).
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(ImportGuard::new()))
        .invoke_handler(tauri::generate_handler![import_folder])
        .run(tauri::generate_context!())
        .expect("não foi possível abrir a janela do herald");
}

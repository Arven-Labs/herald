//! Casca Tauri do herald (ADR 0006, fatias 2a e 3b; ADR 0010, fatia 4c). A lógica fica em
//! `import_with`, `import_registering`, `open_with` e em `ai::*`, sem janela: o seletor de pasta, o
//! chaveiro e a pasta de dados são injetados, para os testes rodarem no CI sem ambiente gráfico.
//! `run` e os comandos (`import_folder`, `list_projects`, `open_project`, `remove_project` e os da
//! análise) só ligam a janela a elas.
//!
//! Fronteira de confiança (ADR 0005, T8; ADR 0007): a webview exibe nomes de arquivo de um
//! repositório não confiável. Ela **não escolhe caminho**: o seletor abre no Rust, um projeto
//! registrado se abre pelo `id` (inteiro) e os demais dados são tetos opcionais
//! (`deny_unknown_fields` recusa qualquer outro campo, inclusive `path`). Todo caminho que volta a
//! ela passa pelo `escape` do núcleo.

pub mod ai;
pub mod capture;
pub mod export;
pub mod projects;

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use herald_ai::keyring::Keyring;
use herald_analysis::{
    complete_marketing, complete_profile, complete_section, Language, MarketingPack, Preview,
    ProductProfile, ProviderConfig, Section, Style,
};
use herald_core::escape::isolated;
use herald_core::limits::{Limits, LimitsError, LimitsSpec};
use herald_core::render::render;
use herald_core::scan::scan;
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use herald_store::Error as StoreError;

use crate::ai::{AiState, ApiKeyReply, ProviderView};
use crate::export::{ExportGuard, EXPORT_FAILED, EXPORT_TITLE};
use crate::projects::{DataDir, ProjectList, RootError};

/// Texto fixo quando o seletor foi cancelado ou não abriu (a API só devolve `None` nos dois casos).
pub const CANCELLED: &str = "nenhuma pasta escolhida";
/// Texto fixo quando já há uma importação em andamento.
pub const BUSY: &str = "já há uma importação em andamento";

/// Texto fixo quando a listagem não cabe na tela.
pub const TOO_LARGE: &str =
    "a listagem é grande demais para a tela: escolha uma pasta menor ou use `herald scan` na CLI";
/// Maior texto (em bytes) que a casca entrega à webview: 4 MiB. HIPÓTESE: o valor não foi medido; o
/// auditor estimou por leitura que o pior caso passa de 100 MB de texto (aritmética, não medida), e
/// o JSON do IPC ainda dobra `\n`, `\t` e `\`. Limita só o que vai à webview: `scan` e `render` já
/// rodaram inteiros (a memória do P-11 item 1 não muda).
pub const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;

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

/// Um valor que não cabe em `usize` (só em 32 bits) vira `usize::MAX`, que `Limits::new` recusa como
/// `TooLarge` com o nome certo do campo.
fn to_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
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
            spec.max_permitted_files = to_usize(v);
        }
        if let Some(v) = self.max_entries {
            spec.max_entries = to_usize(v);
        }
        if let Some(v) = self.max_depth {
            spec.max_depth = to_usize(v);
        }
        if let Some(v) = self.max_component_bytes {
            spec.max_component_bytes = to_usize(v);
        }
        if let Some(v) = self.max_path_bytes {
            spec.max_path_bytes = to_usize(v);
        }
        if let Some(v) = self.max_pruned_entries {
            spec.max_pruned_entries = to_usize(v);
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
    /// O texto passaria de `MAX_REPLY_BYTES`: a tela não o recebe.
    TooLarge,
    /// O id pedido não está no registro.
    ProjectNotFound,
    /// O registro de projetos não pôde ser usado (o texto é um dos avisos fixos).
    Unavailable,
}

/// `notice` é um aviso fixo sobre o registro (teto cheio, registro indisponível): a listagem saiu
/// mesmo assim, mas o projeto não foi gravado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportReply {
    pub kind: Kind,
    pub text: String,
    pub notice: Option<&'static str>,
}

fn reply(kind: Kind, text: impl Into<String>) -> ImportReply {
    ImportReply {
        kind,
        text: text.into(),
        notice: None,
    }
}

/// Texto fixo quando o id pedido não está no registro.
pub const PROJECT_NOT_FOUND: &str = "esse projeto não está no registro";
/// Texto fixo quando o caminho registrado resolve para outro lugar (um componente virou link). A
/// raiz é gravada canônica pela importação, mas o store aceita qualquer caminho (P-13 11): uma linha
/// editada à mão com caminho não canônico também cai aqui. Não manda reimportar às cegas: no caso
/// do ataque, reimportar o mesmo caminho registraria o destino do link.
pub const ROOT_CHANGED: &str = "o caminho registrado agora leva a outro lugar (um link foi criado depois do registro): o herald não o abre. Remova o projeto da lista e, se o destino for o esperado, importe-o de novo pelo seletor";
/// Texto fixo quando a raiz que o registro guarda para o projeto não é um caminho absoluto.
pub const ROOT_NOT_ABSOLUTE: &str =
    "a raiz registrada para este projeto não é um caminho absoluto: remova o projeto da lista";

/// Trava de "importação em andamento". Solta quando a guarda sai de escopo, em qualquer desfecho.
#[derive(Debug, Default)]
pub struct ImportGuard {
    busy: AtomicBool,
}

/// Prova de que a trava está presa; ao cair (fim, erro ou pânico), solta.
#[derive(Debug)]
#[must_use = "a trava solta assim que a guarda cai: guarde-a numa variável nomeada"]
pub struct Held<'a> {
    guard: &'a ImportGuard,
}

impl ImportGuard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `None` se já há uma importação em andamento.
    #[must_use = "descartar o resultado solta a trava na hora: guarde-o numa variável nomeada"]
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

pub(crate) fn invalid_limits_text(error: LimitsError) -> String {
    // Só o nome do campo (nosso) e um motivo fixo: o valor digitado nunca volta para a tela.
    let (field, why) = match error {
        LimitsError::Zero(field) => (field, "precisa ser maior que zero"),
        LimitsError::TooLarge(field) => (field, "passa do máximo permitido"),
    };
    format!("teto inválido ({field}): {why}")
}

/// Texto fixo da raiz que não abriu como pasta (caminho escolhido escapado e entre FSI/PDI).
pub(crate) fn unreadable_root(chosen: &Path) -> String {
    format!(
        "a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem acesso): {}",
        isolated(chosen.as_os_str().as_bytes())
    )
}

/// Uma importação: trava, valida os tetos, pede a pasta, varre e devolve o texto da CLI.
pub fn import_with(
    guard: &ImportGuard,
    input: &LimitsInput,
    pick: impl FnOnce() -> Option<PathBuf>,
) -> ImportReply {
    import_capped(guard, input, pick, MAX_REPLY_BYTES)
}

/// `import_with` com o teto de tamanho do texto explícito (os testes usam um pequeno).
pub fn import_capped(
    guard: &ImportGuard,
    input: &LimitsInput,
    pick: impl FnOnce() -> Option<PathBuf>,
    max_reply_bytes: usize,
) -> ImportReply {
    match import_core(guard, input, pick, max_reply_bytes) {
        Ok((_, done)) | Err(done) => done,
    }
}

/// A trava, os tetos, o seletor e o scan. `Ok` só quando o scan terminou (`Listing` ou `TooLarge`) e
/// traz a raiz canônica que foi varrida: é o que o registro grava. Qualquer outro desfecho (ocupado,
/// teto inválido, cancelado, raiz ilegível) é `Err`, então não há como registrá-lo por engano.
fn import_core(
    guard: &ImportGuard,
    input: &LimitsInput,
    pick: impl FnOnce() -> Option<PathBuf>,
    max_reply_bytes: usize,
) -> Result<(PathBuf, ImportReply), ImportReply> {
    let Some(_held) = guard.try_acquire() else {
        return Err(reply(Kind::Busy, BUSY));
    };
    let limits = match input.to_limits() {
        Ok(limits) => limits,
        Err(error) => return Err(reply(Kind::InvalidLimits, invalid_limits_text(error))),
    };
    let Some(chosen) = pick() else {
        return Err(reply(Kind::Cancelled, CANCELLED));
    };
    scan_chosen(&chosen, &limits, max_reply_bytes, false)
}

/// Do caminho escolhido (ou registrado) ao texto: canonicaliza, varre e renderiza. Compartilhado
/// pela importação e pela abertura de um projeto, então o texto da listagem é o mesmo. Com
/// `must_resolve_to_itself` (a abertura), o ÚNICO `canonicalize` é o que decide: se o caminho
/// resolve para outro, nada é varrido; se falha, sai o texto de raiz ilegível (falha fechada).
fn scan_chosen(
    chosen: &Path,
    limits: &Limits,
    max_reply_bytes: usize,
    must_resolve_to_itself: bool,
) -> Result<(PathBuf, ImportReply), ImportReply> {
    let unreadable = || reply(Kind::RootUnreadable, unreadable_root(chosen));
    // A raiz pode ser symlink (escolha do usuário, ADR 0006); o texto mostra o destino resolvido e é
    // ele que se varre, como na CLI.
    let Ok(root) = std::fs::canonicalize(chosen) else {
        return Err(unreadable());
    };
    if must_resolve_to_itself && root != chosen {
        return Err(reply(Kind::RootUnreadable, ROOT_CHANGED));
    }
    let Ok(result) = scan(&root, limits) else {
        return Err(unreadable());
    };
    let text = render(root.as_os_str().as_bytes(), &result);
    // Nunca uma lista parcial (ADR 0006): ou o texto inteiro cabe na tela, ou nada dele vai.
    if text.len() > max_reply_bytes {
        return Ok((root, reply(Kind::TooLarge, TOO_LARGE)));
    }
    Ok((root, reply(Kind::Listing, text)))
}

/// `import_with` mais o registro: se o scan terminou (`Listing` ou `TooLarge`), grava a raiz
/// canônica em `dir`. Se não foi possível gravar, a listagem sai mesmo assim, com o `notice`.
pub fn import_registering(
    guard: &ImportGuard,
    dir: &DataDir,
    input: &LimitsInput,
    pick: impl FnOnce() -> Option<PathBuf>,
) -> ImportReply {
    import_registering_capped(guard, dir, input, pick, MAX_REPLY_BYTES)
}

/// `import_registering` com o teto de tamanho do texto explícito (os testes usam um pequeno).
pub fn import_registering_capped(
    guard: &ImportGuard,
    dir: &DataDir,
    input: &LimitsInput,
    pick: impl FnOnce() -> Option<PathBuf>,
    max_reply_bytes: usize,
) -> ImportReply {
    match import_core(guard, input, pick, max_reply_bytes) {
        Ok((root, mut done)) => {
            done.notice = projects::register(dir, &root);
            done
        }
        Err(done) => done,
    }
}

/// Revarre a raiz registrada de um projeto e devolve a listagem, como a importação. A webview só
/// manda o id (inteiro) e os tetos: o caminho vem do registro.
pub fn open_with(guard: &ImportGuard, dir: &DataDir, id: i64, input: &LimitsInput) -> ImportReply {
    let Some(_held) = guard.try_acquire() else {
        return reply(Kind::Busy, BUSY);
    };
    let limits = match input.to_limits() {
        Ok(limits) => limits,
        Err(error) => return reply(Kind::InvalidLimits, invalid_limits_text(error)),
    };
    // O arquivo do registro é editável por fora: a raiz lida dele não é confiável, e uma raiz
    // relativa seria varrida a partir da pasta atual do processo.
    let root = match projects::root_of(dir, id) {
        Ok(root) => root,
        Err(RootError::Store(StoreError::NotFound)) => {
            return reply(Kind::ProjectNotFound, PROJECT_NOT_FOUND)
        }
        Err(RootError::Store(error)) => {
            return reply(Kind::Unavailable, projects::notice_for(error))
        }
        Err(RootError::NotAbsolute) => return reply(Kind::RootUnreadable, ROOT_NOT_ABSOLUTE),
    };
    // A importação grava a raiz já canônica. Se hoje ela resolve para outro caminho, um componente
    // virou link depois do registro: varrer o destino deixaria uma página comprometida listar, sem
    // gesto, uma pasta que o usuário nunca registrou. A comparação usa o mesmo `canonicalize` que
    // decide o que se varre (`scan_chosen`), e uma falha dele dá o texto de raiz ilegível.
    match scan_chosen(&root, &limits, MAX_REPLY_BYTES, true) {
        Ok((_, done)) | Err(done) => done,
    }
}

/// Os projetos registrados.
#[must_use]
pub fn list_with(dir: &DataDir) -> ProjectList {
    projects::list(dir)
}

/// Remove um projeto do registro e devolve a lista atual.
#[must_use]
pub fn remove_with(dir: &DataDir, id: i64) -> ProjectList {
    projects::remove(dir, id)
}

/// Um comando que a webview pode chamar (`build.rs` e `capabilities/default.json`). O seletor
/// abre aqui, numa thread de bloqueio: `blocking_pick_folder` não pode rodar na thread da janela.
#[tauri::command]
async fn import_folder<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    guard: tauri::State<'_, Arc<ImportGuard>>,
    dir: tauri::State<'_, Arc<DataDir>>,
    limits: LimitsInput,
) -> Result<ImportReply, String> {
    let guard = Arc::clone(guard.inner());
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || {
        import_registering(&guard, &dir, &limits, || {
            app.dialog()
                .file()
                .blocking_pick_folder()
                .and_then(|path| path.into_path().ok())
        })
    })
    .await
    .map_err(|_| "a importação falhou".to_string())
}

/// Lista os projetos registrados.
#[tauri::command]
async fn list_projects(dir: tauri::State<'_, Arc<DataDir>>) -> Result<ProjectList, String> {
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || list_with(&dir))
        .await
        .map_err(|_| "a leitura falhou".to_string())
}

/// Revarre um projeto registrado. Só o id e os tetos vêm da webview.
#[tauri::command]
async fn open_project(
    guard: tauri::State<'_, Arc<ImportGuard>>,
    dir: tauri::State<'_, Arc<DataDir>>,
    id: i64,
    limits: LimitsInput,
) -> Result<ImportReply, String> {
    let guard = Arc::clone(guard.inner());
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || open_with(&guard, &dir, id, &limits))
        .await
        .map_err(|_| "a abertura falhou".to_string())
}

/// Remove um projeto do registro (nunca a pasta) e devolve a lista atual.
#[tauri::command]
async fn remove_project(
    dir: tauri::State<'_, Arc<DataDir>>,
    id: i64,
) -> Result<ProjectList, String> {
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || remove_with(&dir, id))
        .await
        .map_err(|_| "a remoção falhou".to_string())
}

/// O provedor configurado e o estado da chave (nunca a chave).
#[tauri::command]
async fn get_provider(
    dir: tauri::State<'_, Arc<DataDir>>,
    state: tauri::State<'_, Arc<AiState>>,
) -> Result<Option<ProviderView>, String> {
    let dir = Arc::clone(dir.inner());
    let state = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        ai::provider_view_with(&dir, &state, Keyring::system)
    })
    .await
    .map_err(|_| "a leitura do provedor falhou".to_string())?
}

/// Valida e grava a configuração do provedor (sem chave).
#[tauri::command]
async fn save_provider(
    dir: tauri::State<'_, Arc<DataDir>>,
    config: ProviderConfig,
) -> Result<(), String> {
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || ai::save_provider_with(&dir, &config))
        .await
        .map_err(|_| "a gravação do provedor falhou".to_string())?
}

/// Guarda a chave no chaveiro; sem ele, só na memória da sessão (com aviso fixo).
#[tauri::command]
async fn set_api_key(
    dir: tauri::State<'_, Arc<DataDir>>,
    state: tauri::State<'_, Arc<AiState>>,
    key: String,
    expected: ProviderConfig,
) -> Result<ApiKeyReply, String> {
    let dir = Arc::clone(dir.inner());
    let state = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        ai::set_api_key_with(&dir, &state, &key, &expected, Keyring::system)
    })
    .await
    .map_err(|_| "a gravação da chave falhou".to_string())?
}

/// Apaga a chave do provedor configurado do chaveiro e da sessão.
#[tauri::command]
async fn clear_api_key(
    dir: tauri::State<'_, Arc<DataDir>>,
    state: tauri::State<'_, Arc<AiState>>,
    expected: ProviderConfig,
) -> Result<(), String> {
    let dir = Arc::clone(dir.inner());
    let state = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        ai::clear_api_key_with(&dir, &state, &expected, Keyring::system)
    })
    .await
    .map_err(|_| "a remoção da chave falhou".to_string())?
}

/// Revarre o projeto e devolve o que sairia ao provedor (lista permitida e token), sem enviar.
#[tauri::command]
async fn preview_profile(
    guard: tauri::State<'_, Arc<ImportGuard>>,
    dir: tauri::State<'_, Arc<DataDir>>,
    id: i64,
    limits: LimitsInput,
) -> Result<Preview, String> {
    let guard = Arc::clone(guard.inner());
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || {
        ai::preview_registered_with(&dir, &guard, id, &limits)
    })
    .await
    .map_err(|_| "a prévia do perfil falhou".to_string())?
}

/// A preparação comum à geração e à regeneração, fora da thread assíncrona.
async fn prepare_send(
    dir: Arc<DataDir>,
    guard: Arc<ImportGuard>,
    state: Arc<AiState>,
    id: i64,
    limits: LimitsInput,
    token: Option<String>,
    expected: ProviderConfig,
) -> Result<ai::PreparedSend, String> {
    tauri::async_runtime::spawn_blocking(move || {
        ai::prepare_send_with(
            &dir,
            &guard,
            &state,
            id,
            &limits,
            ai::Confirmed {
                token: token.as_deref(),
                provider: &expected,
            },
            Keyring::system,
        )
    })
    .await
    .map_err(|_| "a preparação do envio falhou".to_string())?
}

/// Pede ao provedor UMA seção do perfil e a devolve, **sem gravar nada** nem marcar o primeiro
/// envio: a tela mostra a proposta e, se aceita, ela vai pelo `save_profile`.
// Os argumentos são os do IPC: agrupá-los mudaria o formato que a webview manda.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn regenerate_section(
    dir: tauri::State<'_, Arc<DataDir>>,
    guard: tauri::State<'_, Arc<ImportGuard>>,
    state: tauri::State<'_, Arc<AiState>>,
    id: i64,
    section: Section,
    limits: LimitsInput,
    token: String,
    expected: ProviderConfig,
) -> Result<serde_json::Value, String> {
    let dir = Arc::clone(dir.inner());
    let guard = Arc::clone(guard.inner());
    let state = Arc::clone(state.inner());
    let prepared = prepare_send(dir, guard, state, id, limits, Some(token), expected).await?;
    complete_section(
        &prepared.provider,
        &prepared.collected,
        prepared.api_key.as_deref(),
        section,
    )
    .await
    .map_err(|error| error.to_string())
}

/// Gera o perfil do projeto pelo provedor configurado e grava; exige a prévia no primeiro envio.
#[tauri::command]
async fn generate_profile(
    dir: tauri::State<'_, Arc<DataDir>>,
    guard: tauri::State<'_, Arc<ImportGuard>>,
    state: tauri::State<'_, Arc<AiState>>,
    id: i64,
    limits: LimitsInput,
    token: Option<String>,
    expected: ProviderConfig,
) -> Result<ProductProfile, String> {
    let dir = Arc::clone(dir.inner());
    let dir_save = Arc::clone(&dir);
    let guard = Arc::clone(guard.inner());
    let state = Arc::clone(state.inner());
    let prepared = prepare_send(dir, guard, state, id, limits, token, expected).await?;
    let profile = complete_profile(
        &prepared.provider,
        &prepared.collected,
        prepared.api_key.as_deref(),
    )
    .await
    .map_err(|error| error.to_string())?;
    let before = prepared.saved_before;
    tauri::async_runtime::spawn_blocking(move || {
        ai::save_generated_with(&dir_save, id, before.as_deref(), &profile).map(|()| profile)
    })
    .await
    .map_err(|_| "a gravação do perfil falhou".to_string())?
}

/// O perfil guardado do projeto, se houver.
#[tauri::command]
async fn load_profile(
    dir: tauri::State<'_, Arc<DataDir>>,
    id: i64,
) -> Result<Option<ProductProfile>, String> {
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || ai::load_profile_with(&dir, id))
        .await
        .map_err(|_| "a leitura do perfil falhou".to_string())?
}

/// Valida e grava um perfil editado vindo da tela.
#[tauri::command]
async fn save_profile(
    dir: tauri::State<'_, Arc<DataDir>>,
    id: i64,
    profile: serde_json::Value,
    expected: serde_json::Value,
) -> Result<(), String> {
    let dir = Arc::clone(dir.inner());
    tauri::async_runtime::spawn_blocking(move || {
        ai::save_profile_input_with(&dir, id, profile, expected)
    })
    .await
    .map_err(|_| "a gravação do perfil falhou".to_string())?
}

/// Pede os textos de marketing a partir do perfil guardado. Não varre a pasta nem grava.
// Os argumentos são os do IPC, um nome por palavra: o Tauri converte `a_b` em `aB`.
#[tauri::command]
async fn generate_marketing(
    dir: tauri::State<'_, Arc<DataDir>>,
    state: tauri::State<'_, Arc<AiState>>,
    id: i64,
    language: Language,
    style: Style,
    provider: ProviderConfig,
    profile: serde_json::Value,
) -> Result<MarketingPack, String> {
    let dir = Arc::clone(dir.inner());
    let state = Arc::clone(state.inner());
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        ai::prepare_marketing_with(&dir, &state, id, &provider, profile, Keyring::system)
    })
    .await
    .map_err(|_| "a preparação do envio falhou".to_string())??;
    complete_marketing(
        &prepared.provider,
        &prepared.profile,
        prepared.api_key.as_deref(),
        language,
        style,
    )
    .await
    .map_err(|error| error.to_string())
}

/// Salva os textos numa pasta escolhida no seletor nativo. `None`: cancelado.
#[tauri::command]
async fn export_marketing<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    guard: tauri::State<'_, Arc<ExportGuard>>,
    product_name: String,
    language: Language,
    style: Style,
    pack: serde_json::Value,
    profile: serde_json::Value,
) -> Result<Option<String>, String> {
    let guard = Arc::clone(guard.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let pick = || {
            app.dialog()
                .file()
                .set_title(EXPORT_TITLE)
                .blocking_pick_folder()
                .and_then(|path| path.into_path().ok())
        };
        export::export_marketing_with(&guard, &product_name, language, style, pack, profile, pick)
    })
    .await
    .map_err(|_| EXPORT_FAILED.to_string())?
}

/// Captura uma página (`herald capture` na casca, fatia 5c-3): valida o que a webview mandou,
/// pede o destino no seletor nativo e grava o PNG. A webview não manda caminho.
#[tauri::command]
async fn capture_page<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    guard: tauri::State<'_, Arc<capture::CaptureGuard>>,
    input: capture::CaptureInput,
) -> Result<capture::CaptureReply, String> {
    let guard = Arc::clone(guard.inner());
    capture::run_blocking(move || {
        capture::capture_with(
            &guard,
            &input,
            |target| {
                app.dialog()
                    .file()
                    .set_title(capture::title_for(target))
                    .set_file_name(capture::CAPTURE_FILE_NAME)
                    .add_filter("PNG", &["png"])
                    .blocking_save_file()
                    .and_then(|path| path.into_path().ok())
            },
            herald_capture::capture,
        )
    })
    .await
}

/// Liga ao `builder` o plugin de diálogo (só o lado Rust o usa: nenhuma capability o expõe à webview),
/// a trava e os comandos. Separada de `run` para o teste de ACL montar o mesmo app com o runtime de
/// teste do Tauri. **O estado `Arc<DataDir>` não entra aqui:** quem monta o app o gerencia entre
/// `build()` e `run()` (o `setup` só roda dentro de `run`, e o teste de ACL nunca o chama).
pub fn configure<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(ImportGuard::new()))
        .manage(Arc::new(AiState::new()))
        .manage(Arc::new(ExportGuard::default()))
        .manage(Arc::new(capture::CaptureGuard::default()))
        .invoke_handler(tauri::generate_handler![
            import_folder,
            list_projects,
            open_project,
            remove_project,
            get_provider,
            save_provider,
            set_api_key,
            clear_api_key,
            preview_profile,
            generate_profile,
            regenerate_section,
            load_profile,
            save_profile,
            generate_marketing,
            export_marketing,
            capture_page
        ])
}

/// Abre a janela.
///
/// # Panics
/// Se o Tauri não conseguir abrir a janela (sem ambiente gráfico, por exemplo).
pub fn run() {
    let app = configure(tauri::Builder::default())
        .build(tauri::generate_context!())
        .expect("não foi possível montar o app do herald");
    // `app_data_dir()` precisa do app montado; o `setup` só roda dentro de `run`, tarde demais para
    // o estado existir quando a primeira janela já pode chamar um comando.
    let dir = projects::data_dir(app.path().app_data_dir());
    assert!(
        app.manage(Arc::new(dir)),
        "o estado da pasta de dados já estava gerenciado"
    );
    app.run(|_, _| {});
}

//! Lógica de análise e chave do provedor na casca (ADR 0010, fatia 4c).
//!
//! Sem janela: recebe a pasta de dados, a trava de varredura e o estado da chave de sessão
//! injetados, para os testes rodarem no CI. O chaveiro do sistema é aberto por uma closure (a
//! produção passa `Keyring::system`, os testes passam a store mock); os comandos Tauri chamam
//! estas funções dentro de `spawn_blocking` porque o chaveiro e o SQLite são síncronos.
//!
//! A chave de API nunca volta à webview depois de guardada: [`ProviderView`] diz só se há chave e
//! onde ela está. Em erro ou `Debug`, a chave não aparece.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use herald_ai::keyring::{self, Keyring};
use herald_analysis::{
    preview, profile_from_bytes, profile_from_value, profile_to_bytes, provider_from_bytes,
    provider_to_bytes, Preview, ProductProfile, ProviderConfig, ProviderKind,
};
use herald_core::scan::Collected;
use herald_store::{Error as StoreError, ProjectId, Store};
use serde::Serialize;
use serde_json::Value;

use crate::projects::{self, DataDir, RootError};
use crate::{
    invalid_limits_text, unreadable_root, ImportGuard, LimitsInput, BUSY, PROJECT_NOT_FOUND,
    ROOT_CHANGED, ROOT_NOT_ABSOLUTE,
};

/// Nome da configuração do provedor na tabela `settings` do registro.
pub const PROVIDER_SETTING: &str = "provider";
/// Maior chave de API aceita, em bytes. Hipótese de folga; chaves reais são menores.
pub const MAX_API_KEY_BYTES: usize = 4096;

/// Texto fixo quando a análise precisa de um provedor configurado.
pub const PROVIDER_REQUIRED: &str =
    "configure o provedor (endereço e modelo) antes de gerar o perfil";
/// Texto fixo quando a chave não pôde ir ao chaveiro e vale só nesta sessão.
pub const NOTICE_KEY_SESSION: &str = "a chave não pôde ser guardada no chaveiro do sistema: ela vale só nesta sessão do herald; verifique o Secret Service para guardá-la";
/// Texto fixo para chave vazia, longa demais ou com caractere de controle.
pub const KEY_REJECTED: &str = "a chave de API está vazia ou tem caracteres inválidos";
/// Texto fixo quando o primeiro envio do projeto ainda não tem prévia confirmada.
pub const PREVIEW_REQUIRED: &str =
    "antes do primeiro envio deste projeto, veja e confirme o que vai sair";
/// Texto fixo quando o conteúdo permitido mudou depois da prévia.
pub const PREVIEW_STALE: &str =
    "o conteúdo permitido mudou desde a prévia: veja de novo o que vai sair antes de enviar";

/// Onde a chave do provedor está agora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStorage {
    /// No chaveiro do sistema.
    Keyring,
    /// Só na memória desta sessão (chaveiro indisponível ou bloqueado).
    Session,
    /// Nenhuma chave guardada.
    None,
}

/// Resposta de guardar a chave: onde ela ficou e, se só na sessão, o aviso fixo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiKeyReply {
    pub storage: KeyStorage,
    pub notice: Option<&'static str>,
}

/// O provedor configurado como a webview o vê, sem a chave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderView {
    pub provider: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
    pub key_storage: KeyStorage,
    pub keyring_available: bool,
}

/// A chave de sessão (só memória), por provedor. `Debug` redige a chave.
struct SessionKey {
    provider: ProviderKind,
    key: String,
}

/// Estado gerenciado do chaveiro de sessão.
#[derive(Default)]
pub struct AiState {
    session: Mutex<Option<SessionKey>>,
}

impl fmt::Debug for AiState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiState")
            .field("session", &"<redigido>")
            .finish()
    }
}

impl AiState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Option<SessionKey>> {
        self.session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn session_key(&self, provider: ProviderKind) -> Option<String> {
        let guard = self.lock();
        guard
            .as_ref()
            .filter(|session| session.provider == provider)
            .map(|session| session.key.clone())
    }

    fn set_session(&self, provider: ProviderKind, key: &str) {
        *self.lock() = Some(SessionKey {
            provider,
            key: key.to_string(),
        });
    }

    fn clear_session(&self, provider: ProviderKind) {
        let mut guard = self.lock();
        if guard
            .as_ref()
            .is_some_and(|session| session.provider == provider)
        {
            *guard = None;
        }
    }
}

/// O que vai à próxima etapa async da geração: provedor, conteúdo coletado e a chave (se houver).
pub struct PreparedSend {
    pub provider: ProviderConfig,
    pub collected: Collected,
    pub api_key: Option<String>,
}

impl fmt::Debug for PreparedSend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedSend")
            .field("provider", &self.provider)
            .field("collected", &self.collected)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redigido>"))
            .finish()
    }
}

fn store_error_text(error: StoreError) -> String {
    if error == StoreError::NotFound {
        PROJECT_NOT_FOUND.to_string()
    } else {
        projects::notice_for(error).to_string()
    }
}

fn open_store(dir: &DataDir) -> Result<Store, String> {
    match dir {
        Ok(path) => Store::open(path).map_err(store_error_text),
        Err(error) => Err(store_error_text(*error)),
    }
}

fn provider_from_store(store: &Store) -> Result<Option<ProviderConfig>, String> {
    let Some(bytes) = store.setting(PROVIDER_SETTING).map_err(store_error_text)? else {
        return Ok(None);
    };
    provider_from_bytes(&bytes)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn load_provider(dir: &DataDir) -> Result<Option<ProviderConfig>, String> {
    let store = open_store(dir)?;
    provider_from_store(&store)
}

/// Valida e grava a configuração do provedor (sem chave).
///
/// # Errors
/// Erro fixo de validação ou do registro.
pub fn save_provider_with(dir: &DataDir, config: &ProviderConfig) -> Result<(), String> {
    let bytes = provider_to_bytes(config).map_err(|error| error.to_string())?;
    let store = open_store(dir)?;
    store
        .save_setting(PROVIDER_SETTING, &bytes)
        .map_err(store_error_text)
}

fn valid_key(key: &str) -> bool {
    !key.trim().is_empty() && key.len() <= MAX_API_KEY_BYTES && !key.chars().any(|c| c.is_control())
}

/// Resolve a chave do provedor: chaveiro do sistema primeiro, depois a chave de sessão.
pub fn resolve_key_with<F>(provider: ProviderKind, state: &AiState, open: F) -> Option<String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    if let Ok(keyring) = open() {
        if let Ok(Some(key)) = keyring.get(provider.as_str()) {
            return Some(key);
        }
    }
    state.session_key(provider)
}

fn key_status_with<F>(provider: ProviderKind, state: &AiState, open: F) -> (bool, KeyStorage, bool)
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let session = state.session_key(provider).is_some();
    match open() {
        Ok(keyring) => match keyring.get(provider.as_str()) {
            Ok(Some(_)) => (true, KeyStorage::Keyring, true),
            Ok(None) => (
                session,
                if session {
                    KeyStorage::Session
                } else {
                    KeyStorage::None
                },
                true,
            ),
            Err(_) => (
                session,
                if session {
                    KeyStorage::Session
                } else {
                    KeyStorage::None
                },
                false,
            ),
        },
        Err(_) => (
            session,
            if session {
                KeyStorage::Session
            } else {
                KeyStorage::None
            },
            false,
        ),
    }
}

/// O provedor configurado e o estado da chave, ou `None` se ainda não há provedor.
///
/// # Errors
/// Registro indisponível ou configuração guardada inválida.
pub fn provider_view_with<F>(
    dir: &DataDir,
    state: &AiState,
    open: F,
) -> Result<Option<ProviderView>, String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let Some(config) = load_provider(dir)? else {
        return Ok(None);
    };
    let (has_key, key_storage, keyring_available) = key_status_with(config.provider, state, open);
    Ok(Some(ProviderView {
        provider: config.provider,
        base_url: config.base_url,
        model: config.model,
        has_key,
        key_storage,
        keyring_available,
    }))
}

/// Guarda a chave do provedor configurado no chaveiro; sem ele, só na memória da sessão.
///
/// # Errors
/// Chave inválida, provedor não configurado ou falha ao ler o registro.
pub fn set_api_key_with<F>(
    dir: &DataDir,
    state: &AiState,
    key: &str,
    open: F,
) -> Result<ApiKeyReply, String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    if !valid_key(key) {
        return Err(KEY_REJECTED.to_string());
    }
    let Some(config) = load_provider(dir)? else {
        return Err(PROVIDER_REQUIRED.to_string());
    };
    let provider = config.provider;
    if let Ok(keyring) = open() {
        if keyring.set(provider.as_str(), key).is_ok() {
            state.clear_session(provider);
            return Ok(ApiKeyReply {
                storage: KeyStorage::Keyring,
                notice: None,
            });
        }
    }
    state.set_session(provider, key);
    Ok(ApiKeyReply {
        storage: KeyStorage::Session,
        notice: Some(NOTICE_KEY_SESSION),
    })
}

/// Apaga a chave do provedor configurado do chaveiro e da sessão.
///
/// # Errors
/// Provedor não configurado, registro indisponível ou erro do chaveiro ao apagar.
pub fn clear_api_key_with<F>(dir: &DataDir, state: &AiState, open: F) -> Result<(), String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let Some(config) = load_provider(dir)? else {
        return Err(PROVIDER_REQUIRED.to_string());
    };
    state.clear_session(config.provider);
    if let Ok(keyring) = open() {
        keyring
            .remove(config.provider.as_str())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn registered_root(dir: &DataDir, id: i64) -> Result<PathBuf, String> {
    let root = match projects::root_of(dir, id) {
        Ok(root) => root,
        Err(RootError::Store(StoreError::NotFound)) => return Err(PROJECT_NOT_FOUND.to_string()),
        Err(RootError::Store(error)) => return Err(store_error_text(error)),
        Err(RootError::NotAbsolute) => return Err(ROOT_NOT_ABSOLUTE.to_string()),
    };
    let Ok(canon) = std::fs::canonicalize(&root) else {
        return Err(unreadable_root(&root));
    };
    if canon != root {
        return Err(ROOT_CHANGED.to_string());
    }
    Ok(canon)
}

fn collect_registered(
    dir: &DataDir,
    guard: &ImportGuard,
    id: i64,
    input: &LimitsInput,
) -> Result<(PathBuf, Collected), String> {
    let limits = input.to_limits().map_err(invalid_limits_text)?;
    let root = registered_root(dir, id)?;
    let held = guard.try_acquire().ok_or_else(|| BUSY.to_string())?;
    let collected = herald_core::collect(&root, &limits).map_err(|_| unreadable_root(&root))?;
    drop(held);
    Ok((root, collected))
}

/// Revarre a raiz do projeto e devolve a prévia do que sairia ao provedor.
///
/// # Errors
/// Projeto/raiz inválidos, limites inválidos, varredura ocupada/incompleta/acima do teto, sem
/// arquivos permitidos ou registro indisponível.
pub fn preview_registered_with(
    dir: &DataDir,
    guard: &ImportGuard,
    id: i64,
    input: &LimitsInput,
) -> Result<Preview, String> {
    let (_root, collected) = collect_registered(dir, guard, id, input)?;
    preview(&collected).map_err(|error| error.to_string())
}

/// Prepara o envio: valida a raiz, coleta o conteúdo permitido, exige a prévia no primeiro envio
/// (T2), carrega o provedor e resolve a chave.
///
/// # Errors
/// Erros fixos de projeto, limites, varredura, prévia ausente/vencida, provedor e registro.
pub fn prepare_send_with<F>(
    dir: &DataDir,
    guard: &ImportGuard,
    state: &AiState,
    id: i64,
    input: &LimitsInput,
    token: Option<&str>,
    open: F,
) -> Result<PreparedSend, String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let (_root, collected) = collect_registered(dir, guard, id, input)?;
    let current = preview(&collected).map_err(|error| error.to_string())?;
    let store = open_store(dir)?;
    let existing = store
        .profile(ProjectId::new(id))
        .map_err(store_error_text)?;
    match (existing.is_some(), token) {
        (false, None) => return Err(PREVIEW_REQUIRED.to_string()),
        (_, Some(token)) if token != current.token.as_str() => {
            return Err(PREVIEW_STALE.to_string())
        }
        _ => {}
    }
    let Some(provider) = provider_from_store(&store)? else {
        return Err(PROVIDER_REQUIRED.to_string());
    };
    let api_key = resolve_key_with(provider.provider, state, open);
    Ok(PreparedSend {
        provider,
        collected,
        api_key,
    })
}

/// Grava o perfil validado do projeto (substitui o anterior, se houver).
///
/// # Errors
/// Perfil inválido/grande demais, projeto inexistente ou registro indisponível.
pub fn save_generated_with(dir: &DataDir, id: i64, profile: &ProductProfile) -> Result<(), String> {
    let bytes = profile_to_bytes(profile).map_err(|error| error.to_string())?;
    let store = open_store(dir)?;
    store
        .save_profile(ProjectId::new(id), &bytes)
        .map_err(store_error_text)
}

/// Lê o perfil guardado do projeto, se houver.
///
/// # Errors
/// Registro indisponível ou perfil guardado fora do formato (banco editado à mão).
pub fn load_profile_with(dir: &DataDir, id: i64) -> Result<Option<ProductProfile>, String> {
    let store = open_store(dir)?;
    let Some(bytes) = store
        .profile(ProjectId::new(id))
        .map_err(store_error_text)?
    else {
        return Ok(None);
    };
    profile_from_bytes(&bytes)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// Valida e grava um perfil editado vindo da tela.
///
/// # Errors
/// Perfil inválido, projeto inexistente ou registro indisponível.
pub fn save_profile_input_with(dir: &DataDir, id: i64, value: Value) -> Result<(), String> {
    let profile = profile_from_value(value).map_err(|error| error.to_string())?;
    save_generated_with(dir, id, &profile)
}

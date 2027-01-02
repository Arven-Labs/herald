//! Lógica de análise e chave do provedor na casca (ADR 0010, fatia 4c).
//!
//! Sem janela: recebe a pasta de dados, a trava de varredura e o estado da chave de sessão
//! injetados, para os testes rodarem no CI. O chaveiro do sistema é aberto por uma closure (a
//! produção passa `Keyring::system`, os testes passam a store mock); os comandos Tauri chamam
//! estas funções dentro de `spawn_blocking` porque o chaveiro e o SQLite são síncronos.
//!
//! A chave de API nunca volta à webview depois de guardada: [`ProviderView`] diz só se há chave e
//! onde ela está. Em erro ou `Debug`, a chave não aparece. A chave é amarrada ao provedor **e** à
//! origem da URL base (`ProviderConfig::key_account`): apontar o provedor para outro host não
//! reutiliza a chave guardada nem a de sessão.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use herald_ai::keyring::{self, Keyring};
use herald_ai::openai::endpoint_origin;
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
/// Texto fixo quando guardar a chave precisa de um provedor configurado.
pub const PROVIDER_REQUIRED_KEY_SET: &str =
    "configure o provedor (endereço e modelo) antes de guardar a chave";
/// Texto fixo quando apagar a chave precisa de um provedor configurado.
pub const PROVIDER_REQUIRED_KEY_CLEAR: &str =
    "configure o provedor (endereço e modelo) antes de apagar a chave";
/// Texto fixo quando a chave não pôde ir ao chaveiro e vale só nesta sessão.
pub const NOTICE_KEY_SESSION: &str = "a chave não pôde ser guardada no chaveiro do sistema: ela vale só nesta sessão do herald; verifique o Secret Service para guardá-la";
/// Texto fixo para chave vazia, longa demais ou com caractere de controle.
pub const KEY_REJECTED: &str =
    "a chave de API está vazia, é longa demais ou tem caracteres inválidos";
/// Texto fixo quando o primeiro envio do projeto ainda não tem prévia confirmada.
pub const PREVIEW_REQUIRED: &str =
    "antes do primeiro envio deste projeto, veja e confirme o que vai sair";
/// Texto fixo quando o conteúdo permitido mudou depois da prévia.
pub const PREVIEW_STALE: &str =
    "o conteúdo permitido mudou desde a prévia: veja de novo o que vai sair antes de enviar";

/// Texto fixo quando o provedor salvo não é o que a tela mostrou ao usuário.
pub const PROVIDER_CHANGED: &str =
    "o provedor salvo mudou: nada foi enviado nem guardado; confira o endereço e o modelo";

/// Texto fixo quando o perfil salvo não é o que a edição leu.
pub const PROFILE_CHANGED: &str = "o perfil salvo mudou: nada foi gravado; copie o que quiser manter e clique em Cancelar para ver o atual";

/// Texto fixo quando o perfil salvo mudou enquanto o provedor gerava outro.
pub const GENERATION_DISCARDED: &str = "o perfil salvo mudou enquanto a resposta era gerada: a resposta nova foi descartada e o perfil salvo continua como está";

/// Texto fixo quando o perfil salvo não é o que a tela mostrou ao pedir os textos.
pub const MARKETING_PROFILE_CHANGED: &str =
    "o perfil salvo mudou: nada foi enviado; confira o perfil na tela e tente de novo";

/// O que vai à chamada dos textos: provedor, o perfil lido do registro e a chave (se houver).
pub struct PreparedMarketing {
    pub provider: ProviderConfig,
    pub profile: ProductProfile,
    pub api_key: Option<String>,
}

impl fmt::Debug for PreparedMarketing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedMarketing")
            .field("provider", &self.provider)
            // O perfil leva texto do repositório e ainda não passou pela varredura de segredo.
            .field("profile", &"<redigido>")
            .field("api_key", &self.api_key.as_ref().map(|_| "<redigido>"))
            .finish()
    }
}

/// Lê o perfil guardado, recusa se não é o que a tela mostrou, confere o provedor e resolve a
/// chave. Não varre a pasta nem grava.
///
/// # Errors
/// Projeto inexistente, perfil ausente ou diferente, provedor ausente ou diferente, ou registro
/// indisponível.
pub fn prepare_marketing_with<F>(
    dir: &DataDir,
    state: &AiState,
    id: i64,
    shown_provider: &ProviderConfig,
    shown_profile: Value,
    open: F,
) -> Result<PreparedMarketing, String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let store = open_store(dir)?;
    store.get(ProjectId::new(id)).map_err(store_error_text)?;
    let shown = profile_from_value(shown_profile).map_err(|error| error.to_string())?;
    // A comparação é sobre a mesma leitura que o envio usa.
    let saved = store
        .profile(ProjectId::new(id))
        .map_err(store_error_text)?
        .map(|bytes| profile_from_bytes(&bytes).map_err(|error| error.to_string()))
        .transpose()?;
    let Some(profile) = saved.filter(|saved| *saved == shown) else {
        return Err(MARKETING_PROFILE_CHANGED.to_string());
    };
    let (provider, api_key) = shown_destination(&store, shown_provider, state, open)?;
    Ok(PreparedMarketing {
        provider,
        profile,
        api_key,
    })
}

/// O provedor salvo, só se for o que a tela mostrou, e a chave da conta dele (provedor + origem).
fn shown_destination<F>(
    store: &Store,
    shown: &ProviderConfig,
    state: &AiState,
    open: F,
) -> Result<(ProviderConfig, Option<String>), String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let Some(provider) = provider_from_store(store)? else {
        return Err(PROVIDER_REQUIRED.to_string());
    };
    // A comparação é sobre a mesma leitura que o envio usa.
    if provider != *shown {
        return Err(PROVIDER_CHANGED.to_string());
    }
    let account = provider.key_account().map_err(|error| error.to_string())?;
    let api_key = resolve_key_with(&account, state, open);
    Ok((provider, api_key))
}

/// O que o usuário viu e confirmou antes do envio.
#[derive(Debug, Clone, Copy)]
pub struct Confirmed<'a> {
    /// Token da prévia; obrigatório enquanto o primeiro envio não foi confirmado.
    pub token: Option<&'a str>,
    /// O provedor que a tela mostrou como destino.
    pub provider: &'a ProviderConfig,
}

/// Texto fixo quando se pede para apagar a chave e o provedor salvo não é o mostrado.
pub const PROVIDER_CHANGED_CLEAR: &str =
    "o provedor salvo mudou: nada foi apagado; confira o endereço e o modelo";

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
    /// `esquema://host[:porta]` que o cliente vai contatar, já interpretado.
    pub origin: String,
    pub has_key: bool,
    pub key_storage: KeyStorage,
    pub keyring_available: bool,
}

/// A chave de sessão (só memória), amarrada à conta `provedor@origem`. `Debug` não é derivado.
struct SessionKey {
    account: String,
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

    fn session_key(&self, account: &str) -> Option<String> {
        let guard = self.lock();
        guard
            .as_ref()
            .filter(|session| session.account == account)
            .map(|session| session.key.clone())
    }

    fn set_session(&self, account: &str, key: &str) {
        *self.lock() = Some(SessionKey {
            account: account.to_string(),
            key: key.to_string(),
        });
    }

    fn clear_session(&self, account: &str) {
        let mut guard = self.lock();
        if guard
            .as_ref()
            .is_some_and(|session| session.account == account)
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
    /// Os bytes do perfil salvo quando o envio saiu (`None`: não havia perfil).
    pub saved_before: Option<Vec<u8>>,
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

/// Resolve a chave da conta do provedor: a chave de sessão (último `set_api_key` quando o
/// chaveiro falhou) vem antes do chaveiro; o `set_api_key` bem-sucedido no chaveiro limpa a de
/// sessão.
pub fn resolve_key_with<F>(account: &str, state: &AiState, open: F) -> Option<String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    if let Some(key) = state.session_key(account) {
        return Some(key);
    }
    open()
        .ok()
        .and_then(|keyring| keyring.get(account).ok().flatten())
}

fn key_status_with<F>(account: &str, state: &AiState, open: F) -> (bool, KeyStorage, bool)
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let session = state.session_key(account).is_some();
    match open() {
        Ok(_) if session => (true, KeyStorage::Session, true),
        Ok(keyring) => match keyring.get(account) {
            Ok(Some(_)) => (true, KeyStorage::Keyring, true),
            Ok(None) => (false, KeyStorage::None, true),
            Err(_) => (false, KeyStorage::None, false),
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
    let account = config.key_account().map_err(|error| error.to_string())?;
    let origin = endpoint_origin(&config.base_url).map_err(|error| error.to_string())?;
    let (has_key, key_storage, keyring_available) = key_status_with(&account, state, open);
    Ok(Some(ProviderView {
        provider: config.provider,
        base_url: config.base_url,
        model: config.model,
        origin,
        has_key,
        key_storage,
        keyring_available,
    }))
}

/// Guarda a chave do provedor configurado no chaveiro; sem ele, só na memória da sessão. A conta
/// é provedor + origem da URL base. `expected` é o provedor que a tela mostrou: outro processo
/// pode ter trocado o salvo, e a chave não vai para um destino que o usuário não viu.
///
/// # Errors
/// Chave inválida, provedor não configurado, provedor diferente do mostrado ou falha ao ler o
/// registro.
pub fn set_api_key_with<F>(
    dir: &DataDir,
    state: &AiState,
    key: &str,
    expected: &ProviderConfig,
    open: F,
) -> Result<ApiKeyReply, String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    if !valid_key(key) {
        return Err(KEY_REJECTED.to_string());
    }
    let Some(config) = load_provider(dir)? else {
        return Err(PROVIDER_REQUIRED_KEY_SET.to_string());
    };
    if config != *expected {
        return Err(PROVIDER_CHANGED.to_string());
    }
    let account = config.key_account().map_err(|error| error.to_string())?;
    if let Ok(keyring) = open() {
        if keyring.set(&account, key).is_ok() {
            state.clear_session(&account);
            return Ok(ApiKeyReply {
                storage: KeyStorage::Keyring,
                notice: None,
            });
        }
    }
    state.set_session(&account, key);
    Ok(ApiKeyReply {
        storage: KeyStorage::Session,
        notice: Some(NOTICE_KEY_SESSION),
    })
}

/// Apaga a chave da conta do provedor configurado do chaveiro e da sessão. Se o chaveiro não
/// abre ou não apaga, devolve erro (a sessão já foi limpa); sucesso só quando a remoção do
/// chaveiro também terminou.
///
/// `expected` é o provedor que a tela mostrou: se o salvo for outro, nada é apagado.
///
/// # Errors
/// Provedor não configurado ou diferente do mostrado, registro indisponível ou erro do chaveiro ao
/// abrir ou apagar.
pub fn clear_api_key_with<F>(
    dir: &DataDir,
    state: &AiState,
    expected: &ProviderConfig,
    open: F,
) -> Result<(), String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let Some(config) = load_provider(dir)? else {
        return Err(PROVIDER_REQUIRED_KEY_CLEAR.to_string());
    };
    if config != *expected {
        return Err(PROVIDER_CHANGED_CLEAR.to_string());
    }
    let account = config.key_account().map_err(|error| error.to_string())?;
    state.clear_session(&account);
    let keyring = open().map_err(|error| error.to_string())?;
    keyring.remove(&account).map_err(|error| error.to_string())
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
) -> Result<Collected, String> {
    let limits = input.to_limits().map_err(invalid_limits_text)?;
    let root = registered_root(dir, id)?;
    let held = guard.try_acquire().ok_or_else(|| BUSY.to_string())?;
    let collected = herald_core::collect(&root, &limits).map_err(|_| unreadable_root(&root))?;
    drop(held);
    Ok(collected)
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
    let collected = collect_registered(dir, guard, id, input)?;
    preview(&collected).map_err(|error| error.to_string())
}

/// Prepara o envio: valida a raiz, coleta o conteúdo permitido, exige a prévia enquanto o primeiro
/// envio do projeto não foi confirmado e gravado (T2), carrega o provedor, recusa se ele não é o
/// que a tela mostrou e resolve a chave da conta (provedor + origem da URL base).
///
/// # Errors
/// Erros fixos de projeto, limites, varredura, prévia ausente/vencida, provedor (ausente ou
/// diferente do mostrado) e registro.
pub fn prepare_send_with<F>(
    dir: &DataDir,
    guard: &ImportGuard,
    state: &AiState,
    id: i64,
    input: &LimitsInput,
    confirmed_by_user: Confirmed<'_>,
    open: F,
) -> Result<PreparedSend, String>
where
    F: FnOnce() -> Result<Keyring, keyring::Error>,
{
    let token = confirmed_by_user.token;
    // A primeira coisa da preparação: o que for salvo durante a varredura ou o prompt do chaveiro
    // também conta como mudança. Lido na volta, sempre bateria com o salvo.
    let saved_before = open_store(dir)?
        .profile(ProjectId::new(id))
        .map_err(store_error_text)?
        .filter(|_| id == 0);
    let collected = collect_registered(dir, guard, id, input)?;
    let current = preview(&collected).map_err(|error| error.to_string())?;
    let store = open_store(dir)?;
    let confirmed = store
        .first_send_done(ProjectId::new(id))
        .map_err(store_error_text)?;
    match (confirmed, token) {
        (false, None) => return Err(PREVIEW_REQUIRED.to_string()),
        (_, Some(token)) if token != current.token.as_str() => {
            return Err(PREVIEW_STALE.to_string())
        }
        _ => {}
    }
    let (provider, api_key) = shown_destination(&store, confirmed_by_user.provider, state, open)?;
    Ok(PreparedSend {
        provider,
        collected,
        api_key,
        saved_before,
    })
}

/// Grava o perfil validado devolvido por uma geração que passou pela confirmação do 1º envio e
/// marca o projeto como confirmado. `before` é o [`PreparedSend::saved_before`] do envio: se o
/// perfil salvo já é outro, a resposta é descartada.
///
/// # Errors
/// Perfil inválido/grande demais, perfil salvo diferente ([`GENERATION_DISCARDED`]), projeto
/// inexistente ou registro indisponível.
pub fn save_generated_with(
    dir: &DataDir,
    id: i64,
    before: Option<&[u8]>,
    profile: &ProductProfile,
) -> Result<(), String> {
    let bytes = profile_to_bytes(profile).map_err(|error| error.to_string())?;
    let store = open_store(dir)?;
    if store
        .save_sent_profile(ProjectId::new(id), before, &bytes)
        .map_err(store_error_text)?
    {
        Ok(())
    } else {
        Err(GENERATION_DISCARDED.to_string())
    }
}

/// Lê o perfil guardado do projeto, se houver.
///
/// # Errors
/// Registro indisponível ou perfil guardado fora do formato (banco editado à mão).
pub fn load_profile_with(dir: &DataDir, id: i64) -> Result<Option<ProductProfile>, String> {
    let store = open_store(dir)?;
    store.get(ProjectId::new(id)).map_err(store_error_text)?;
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

/// Valida e grava um perfil editado vindo da tela, **sem** marcar o primeiro envio como
/// confirmado (T2). `expected` é o perfil que a edição leu: se o salvo for outro, nada é gravado.
/// A comparação é pelo conteúdo, e a gravação só acontece se os bytes comparados continuarem lá.
///
/// # Errors
/// Perfil inválido, projeto inexistente, perfil salvo diferente ou ilegível
/// ([`PROFILE_CHANGED`]) ou registro indisponível.
pub fn save_profile_input_with(
    dir: &DataDir,
    id: i64,
    value: Value,
    expected: Value,
) -> Result<(), String> {
    save_profile_input_after(dir, id, value, expected, || {})
}

/// [`save_profile_input_with`] com um ponto entre a leitura e a gravação, onde o teste faz o papel
/// de outro processo.
///
/// # Errors
/// Os de [`save_profile_input_with`].
pub fn save_profile_input_after(
    dir: &DataDir,
    id: i64,
    value: Value,
    expected: Value,
    after_read: impl FnOnce(),
) -> Result<(), String> {
    let profile = profile_from_value(value).map_err(|error| error.to_string())?;
    let bytes = profile_to_bytes(&profile).map_err(|error| error.to_string())?;
    let expected = profile_from_value(expected).map_err(|error| error.to_string())?;
    let store = open_store(dir)?;
    let id = ProjectId::new(id);
    store.get(id).map_err(store_error_text)?;
    let changed = || PROFILE_CHANGED.to_string();
    let read = store
        .profile(id)
        .map_err(store_error_text)?
        .ok_or_else(changed)?;
    if profile_from_bytes(&read).ok() != Some(expected) {
        return Err(changed());
    }
    after_read();
    if store
        .replace_profile(id, &read, &bytes)
        .map_err(store_error_text)?
    {
        Ok(())
    } else {
        Err(changed())
    }
}

//! Contrato da análise na casca (ADR 0010, fatia 4c): provedor, chave de sessão, prévia,
//! confirmação do 1º envio e persistência do perfil. Sem janela e sem rede: o chaveiro é o mock
//! do `keyring-core` e o provedor configurado aponta para um loopback que ninguém chama aqui.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use herald_ai::keyring::{Error as KeyringError, Keyring};
use herald_analysis::{
    profile_from_value, ProductProfile, ProviderConfig, ProviderKind, MAX_PROFILE_BYTES,
};
use herald_app_lib::ai::{
    clear_api_key_with as clear_api_key_confirmed, load_profile_with, prepare_marketing_with,
    prepare_send_with as prepare_send_confirmed, preview_registered_with, provider_view_with,
    resolve_key_with, save_generated_with, save_profile_input_after, save_profile_input_with,
    save_provider_with, set_api_key_with as set_api_key_confirmed, AiState, ApiKeyReply, Confirmed,
    KeyStorage, PreparedSend, KEY_REJECTED, MARKETING_PROFILE_CHANGED, MAX_API_KEY_BYTES,
    NOTICE_KEY_SESSION, PREVIEW_REQUIRED, PREVIEW_STALE, PROFILE_CHANGED, PROVIDER_CHANGED,
    PROVIDER_CHANGED_CLEAR, PROVIDER_REQUIRED, PROVIDER_REQUIRED_KEY_CLEAR,
    PROVIDER_REQUIRED_KEY_SET, PROVIDER_SETTING,
};
use herald_app_lib::projects::DataDir;
use herald_app_lib::{ImportGuard, LimitsInput, BUSY, PROJECT_NOT_FOUND, ROOT_CHANGED};
use herald_store::{ProjectId, Store};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let candidate = std::env::temp_dir().join(format!(
                "herald-ai-test-{}-{n}-{nanos:x}",
                std::process::id()
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => break Self(candidate),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("criar pasta do teste {}: {e}", candidate.display()),
            }
        }
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let p = self.0.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("pasta pai");
        }
        fs::write(p, bytes).expect("gravar");
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn data_dir(base: &Dir) -> DataDir {
    Ok(base.path().join("data"))
}

fn store_of(dir: &DataDir) -> Store {
    Store::open(dir.as_ref().expect("data dir")).expect("abrir registro")
}

fn register(dir: &DataDir, folder: &Path) -> i64 {
    let canon = fs::canonicalize(folder).expect("canonicalizar projeto");
    store_of(dir).add(&canon).expect("registrar projeto").get()
}

fn project(base: &Dir) -> PathBuf {
    base.write(
        "repo/README.md",
        b"# produto\nconteudo unico SEGREDO_REPO_XYZ",
    );
    base.write("repo/docs/guia.md", b"abcd");
    base.write("repo/src/main.rs", b"nao vai");
    fs::canonicalize(base.path().join("repo")).expect("canonicalizar")
}

fn provider(base_url: &str) -> ProviderConfig {
    ProviderConfig {
        provider: ProviderKind::Ollama,
        base_url: base_url.to_string(),
        model: "modelo-teste".to_string(),
    }
}

fn account(base_url: &str) -> String {
    provider(base_url).key_account().expect("conta do provedor")
}

/// O provedor salvo, como a tela o mostraria. Sem um legível, um qualquer: os testes que caem
/// aqui esperam o erro que vem antes da comparação.
fn shown(dir: &DataDir) -> ProviderConfig {
    dir.as_ref()
        .ok()
        .and_then(|path| Store::open(path).ok())
        .and_then(|store| store.setting(PROVIDER_SETTING).ok().flatten())
        .and_then(|bytes| herald_analysis::provider_from_bytes(&bytes).ok())
        .unwrap_or_else(|| provider("http://127.0.0.1:9/v1"))
}

/// Os testes abaixo não tratam do destino: confirmam o que está salvo.
fn set_api_key_with<F>(
    dir: &DataDir,
    state: &AiState,
    key: &str,
    open: F,
) -> Result<ApiKeyReply, String>
where
    F: FnOnce() -> Result<Keyring, KeyringError>,
{
    set_api_key_confirmed(dir, state, key, &shown(dir), open)
}

fn clear_api_key_with<F>(dir: &DataDir, state: &AiState, open: F) -> Result<(), String>
where
    F: FnOnce() -> Result<Keyring, KeyringError>,
{
    clear_api_key_confirmed(dir, state, &shown(dir), open)
}

#[test]
fn a_key_is_not_cleared_for_a_provider_other_than_the_one_shown() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    let saved = provider("http://127.0.0.1:9/v1");
    let other = provider("http://127.0.0.1:10/v1");
    save_provider_with(&dir, &saved).expect("provedor");
    let mock = mock_store();
    set_api_key_confirmed(&dir, &state, "chave-guardada", &saved, || {
        Ok(keyring_of(&mock))
    })
    .expect("guardar");
    let stored = || {
        resolve_key_with(&account("http://127.0.0.1:9/v1"), &state, || {
            Ok(keyring_of(&mock))
        })
    };

    let refused = clear_api_key_confirmed(&dir, &state, &other, || Ok(keyring_of(&mock)));
    assert_eq!(refused, Err(PROVIDER_CHANGED_CLEAR.to_string()));
    assert_eq!(stored().as_deref(), Some("chave-guardada"), "nada apagado");

    clear_api_key_confirmed(&dir, &state, &saved, || Ok(keyring_of(&mock)))
        .expect("com o provedor mostrado, apaga");
    assert_eq!(stored(), None);

    // Sem chaveiro a chave fica na sessão, e a recusa também não a apaga. O mostrado difere só no
    // modelo: a comparação é do provedor inteiro, não do endereço.
    let locked = || Err(KeyringError::Unavailable);
    set_api_key_confirmed(&dir, &state, "chave-na-sessao", &saved, locked).expect("sessão");
    let other_model = ProviderConfig {
        model: "outro-modelo".to_string(),
        ..saved.clone()
    };
    let refused = clear_api_key_confirmed(&dir, &state, &other_model, locked);
    assert_eq!(refused, Err(PROVIDER_CHANGED_CLEAR.to_string()));
    assert_eq!(
        resolve_key_with(&account("http://127.0.0.1:9/v1"), &state, locked).as_deref(),
        Some("chave-na-sessao")
    );
    let refused = set_api_key_confirmed(&dir, &state, "chave-de-outro", &other_model, locked);
    assert_eq!(
        refused.map(|reply| reply.storage),
        Err(PROVIDER_CHANGED.to_string())
    );
}

fn prepare_send_with<F>(
    dir: &DataDir,
    guard: &ImportGuard,
    state: &AiState,
    id: i64,
    input: &LimitsInput,
    token: Option<&str>,
    open: F,
) -> Result<PreparedSend, String>
where
    F: FnOnce() -> Result<Keyring, KeyringError>,
{
    let provider = shown(dir);
    let confirmed = Confirmed {
        token,
        provider: &provider,
    };
    prepare_send_confirmed(dir, guard, state, id, input, confirmed, open)
}

#[test]
fn a_send_is_refused_when_the_saved_provider_is_not_the_one_shown() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let project = project(&base);
    let id = register(&dir, &project);
    let guard = ImportGuard::new();
    let state = AiState::new();
    let saved = provider("http://127.0.0.1:9/v1");
    save_provider_with(&dir, &saved).expect("provedor");
    let preview =
        preview_registered_with(&dir, &guard, id, &LimitsInput::default()).expect("prévia");
    let send = |shown: &ProviderConfig| {
        let confirmed = Confirmed {
            token: Some(&preview.token),
            provider: shown,
        };
        prepare_send_confirmed(
            &dir,
            &guard,
            &state,
            id,
            &LimitsInput::default(),
            confirmed,
            || Err(KeyringError::Unavailable),
        )
        .map(|prepared| prepared.provider)
    };
    assert_eq!(send(&saved), Ok(saved.clone()), "premissa: o salvo passa");

    let others = [
        provider("http://127.0.0.1:10/v1"),
        ProviderConfig {
            model: "outro-modelo".to_string(),
            ..saved.clone()
        },
        ProviderConfig {
            provider: ProviderKind::Openai,
            ..saved.clone()
        },
    ];
    let accepted: Vec<&ProviderConfig> = others
        .iter()
        .filter(|other| send(other) != Err(PROVIDER_CHANGED.to_string()))
        .collect();
    assert!(accepted.is_empty(), "{accepted:#?}");
}

#[test]
fn a_key_is_not_stored_for_a_provider_other_than_the_one_shown() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    let saved = provider("http://127.0.0.1:9/v1");
    let other = provider("http://127.0.0.1:10/v1");
    save_provider_with(&dir, &saved).expect("provedor");
    let mock = mock_store();

    let refused = set_api_key_confirmed(&dir, &state, "chave-de-outro", &other, || {
        Ok(keyring_of(&mock))
    });
    assert_eq!(
        refused.map(|reply| reply.storage),
        Err(PROVIDER_CHANGED.to_string())
    );
    for url in ["http://127.0.0.1:9/v1", "http://127.0.0.1:10/v1"] {
        assert_eq!(
            resolve_key_with(&account(url), &state, || Ok(keyring_of(&mock))),
            None,
            "{url}"
        );
    }

    set_api_key_confirmed(&dir, &state, "chave-certa", &saved, || {
        Ok(keyring_of(&mock))
    })
    .expect("com o provedor mostrado, guarda");
    assert_eq!(
        resolve_key_with(&account("http://127.0.0.1:9/v1"), &state, || Ok(
            keyring_of(&mock)
        ))
        .as_deref(),
        Some("chave-certa")
    );
}

#[test]
fn the_view_shows_the_host_the_client_will_contact() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    let cases = [
        ("https://api.exemplo.test/v1", "https://api.exemplo.test"),
        ("http://127.0.0.1:9/v1", "http://127.0.0.1:9"),
        // A barra invertida vale como `/`: o host é o da esquerda, não o que vem depois do `@`.
        (
            "https://evil.example\\@api.openai.com/v1",
            "https://evil.example",
        ),
        // Primeira letra cirílica: o host real é outro, e a forma ASCII o mostra.
        (
            "https://\u{430}pi.openai.com/v1",
            "https://xn--pi-6kc.openai.com",
        ),
    ];
    let wrong: Vec<(&str, String)> = cases
        .iter()
        .filter_map(|(url, origin)| {
            save_provider_with(&dir, &provider(url)).expect("provedor");
            let view = provider_view_with(&dir, &state, || Err(KeyringError::Unavailable))
                .expect("view")
                .expect("provedor salvo");
            (view.origin != *origin).then_some((*url, view.origin))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_marketing_send_takes_the_saved_profile_and_the_key_of_the_shown_origin() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    let state = AiState::new();
    let saved = provider("http://127.0.0.1:9/v1");
    save_provider_with(&dir, &saved).expect("provedor");
    seed(&dir, id, &named("guardado")).expect("perfil");
    let mock = mock_store();
    let prepare = || {
        prepare_marketing_with(&dir, &state, id, &saved, value(&named("guardado")), || {
            Ok(keyring_of(&mock))
        })
    };

    let without = prepare().expect("sem chave");
    assert_eq!(without.api_key, None);
    assert_eq!(without.profile, named("guardado"));
    assert_eq!(without.provider, saved);

    // Uma chave guardada para outra origem não vai.
    let other = provider("http://127.0.0.1:10/v1");
    save_provider_with(&dir, &other).expect("outro");
    set_api_key_confirmed(&dir, &state, "chave-da-outra", &other, || {
        Ok(keyring_of(&mock))
    })
    .expect("guardar");
    save_provider_with(&dir, &saved).expect("volta");
    assert_eq!(prepare().expect("outra origem").api_key, None);

    set_api_key_confirmed(&dir, &state, "chave-certa", &saved, || {
        Ok(keyring_of(&mock))
    })
    .expect("guardar");
    let with = prepare().expect("com chave");
    assert_eq!(with.api_key.as_deref(), Some("chave-certa"));
    let printed = format!("{with:?}");
    assert!(!printed.contains("chave-certa"));
    assert!(
        !printed.contains("guardado"),
        "o perfil não se imprime: {printed}"
    );
}

#[test]
fn the_marketing_send_is_refused_when_what_is_saved_is_not_what_was_shown() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    let state = AiState::new();
    let saved = provider("http://127.0.0.1:9/v1");
    let send = |id: i64, shown_provider: &ProviderConfig, shown: serde_json::Value| {
        prepare_marketing_with(&dir, &state, id, shown_provider, shown, || {
            Err(KeyringError::Unavailable)
        })
        .map(|_| ())
    };
    save_provider_with(&dir, &saved).expect("provedor");
    assert_eq!(
        send(id, &saved, value(&named("visto"))),
        Err(MARKETING_PROFILE_CHANGED.to_string()),
        "sem perfil"
    );
    seed(&dir, id, &named("visto")).expect("perfil");
    assert_eq!(send(id, &saved, value(&named("visto"))), Ok(()), "premissa");

    assert_eq!(
        send(id, &saved, value(&named("outro"))),
        Err(MARKETING_PROFILE_CHANGED.to_string())
    );
    assert_eq!(
        send(id, &saved, serde_json::json!({})),
        Err("o perfil do produto não está no formato esperado".to_string())
    );
    assert_eq!(
        send(
            id,
            &provider("http://127.0.0.1:10/v1"),
            value(&named("visto"))
        ),
        Err(PROVIDER_CHANGED.to_string())
    );
    assert_eq!(
        send(id + 1, &saved, value(&named("visto"))),
        Err(PROJECT_NOT_FOUND.to_string())
    );
    assert_eq!(
        MARKETING_PROFILE_CHANGED,
        "o perfil salvo mudou: nada foi enviado; confira o perfil na tela e tente de novo"
    );
}

#[test]
fn the_marketing_send_without_a_saved_provider_is_refused() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    seed(&dir, id, &named("visto")).expect("perfil");
    let refused = prepare_marketing_with(
        &dir,
        &AiState::new(),
        id,
        &provider("http://127.0.0.1:9/v1"),
        value(&named("visto")),
        || Err(KeyringError::Unavailable),
    )
    .map(|_| ());
    assert_eq!(refused, Err(PROVIDER_REQUIRED.to_string()));
}

fn mock_store() -> Arc<keyring_core::mock::Store> {
    keyring_core::mock::Store::new().expect("mock do chaveiro")
}

fn keyring_of(store: &Arc<keyring_core::mock::Store>) -> Keyring {
    let trait_store: Arc<keyring_core::CredentialStore> = store.clone();
    Keyring::from_store(trait_store)
}

fn mock_cred(
    store: &Arc<keyring_core::mock::Store>,
    account: &str,
) -> Arc<keyring_core::mock::Cred> {
    let guard = store.inner.lock().expect("trava do mock");
    let creds = guard.borrow();
    creds
        .iter()
        .find(|cred| cred.specifiers.0.as_str() == "herald" && cred.specifiers.1 == account)
        .cloned()
        .expect("credencial do mock")
}

fn no_access() -> keyring_core::Error {
    keyring_core::Error::NoStorageAccess(Box::new(std::io::Error::other("detalhe")))
}

fn sample_profile() -> ProductProfile {
    profile_from_value(serde_json::json!({
        "identity": {
            "product_name": {"text": "Herald", "basis": "confirmed"},
            "short_description": {"text": "curta", "basis": "inferred"},
            "detailed_description": {"text": "longa", "basis": "confirmed"},
            "product_category": {"text": "categoria", "basis": "assumption"}
        },
        "problem_and_solution": {
            "main_problem": {"text": "problema", "basis": "inferred"},
            "proposed_solution": {"text": "solucao", "basis": "inferred"},
            "main_use_cases": []
        },
        "features": {
            "main_features": [],
            "secondary_features": [],
            "most_marketable_features": []
        },
        "audience": {
            "target_audience": {"text": "publico", "basis": "inferred"},
            "customer_profiles": [],
            "user_pain_points": []
        },
        "positioning": {
            "differentiators": [],
            "evidenced_advantages": [],
            "suggested_positioning": {"text": "posicao", "basis": "assumption"},
            "marketing_angles": []
        },
        "marketing_recommendations": {
            "advertising_approaches": [],
            "content_themes": [],
            "features_to_promote_first": []
        }
    }))
    .expect("perfil de exemplo válido")
}

fn value(profile: &ProductProfile) -> serde_json::Value {
    serde_json::to_value(profile).expect("valor do perfil")
}

fn named(name: &str) -> ProductProfile {
    let mut profile = sample_profile();
    profile.identity.product_name.text = name.to_string();
    profile
}

/// Um projeto registrado, sem varredura nem provedor.
fn registered(base: &Dir) -> (DataDir, i64) {
    let dir = data_dir(base);
    let folder = project(base);
    let id = register(&dir, &folder);
    (dir, id)
}

fn stored(dir: &DataDir, id: i64) -> ProductProfile {
    load_profile_with(dir, id).expect("ler").expect("perfil")
}

/// Grava como uma geração enviada com o registro como ele está agora.
fn seed(dir: &DataDir, id: i64, profile: &ProductProfile) -> Result<(), String> {
    let before = store_of(dir).profile(ProjectId::new(id)).expect("ler");
    save_generated_with(dir, id, before.as_deref(), profile)
}

const DISCARDED: &str = "o perfil salvo mudou enquanto a resposta era gerada: a resposta nova foi descartada e o perfil salvo continua como está";

#[test]
fn an_edit_saved_while_the_answer_was_generated_is_kept() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    seed(&dir, id, &named("lido")).expect("perfil de antes");
    let mock = mock_store();
    let prepared = prepare_send_with(
        &dir,
        &ImportGuard::new(),
        &AiState::new(),
        id,
        &LimitsInput::default(),
        None,
        || Ok(keyring_of(&mock)),
    )
    .expect("envio preparado");

    save_profile_input_with(&dir, id, value(&named("minha")), value(&named("lido")))
        .expect("edição durante a espera");

    assert_eq!(
        save_generated_with(&dir, id, prepared.saved_before.as_deref(), &named("gerado")),
        Err(DISCARDED.to_string())
    );
    assert_eq!(stored(&dir, id), named("minha"));
}

#[test]
fn an_edit_saved_while_the_send_was_being_prepared_is_kept() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    seed(&dir, id, &named("lido")).expect("perfil de antes");
    let mock = mock_store();
    // O chaveiro é aberto no meio da preparação, depois da varredura.
    let prepared = prepare_send_with(
        &dir,
        &ImportGuard::new(),
        &AiState::new(),
        id,
        &LimitsInput::default(),
        None,
        || {
            save_profile_input_with(&dir, id, value(&named("minha")), value(&named("lido")))
                .expect("edição durante a preparação");
            Ok(keyring_of(&mock))
        },
    )
    .expect("envio preparado");
    assert_eq!(stored(&dir, id), named("minha"), "premissa: a edição valeu");

    assert_eq!(
        save_generated_with(&dir, id, prepared.saved_before.as_deref(), &named("gerado")),
        Err(DISCARDED.to_string())
    );
    assert_eq!(stored(&dir, id), named("minha"));
}

#[test]
fn of_two_first_generations_the_one_that_ends_second_is_refused() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let guard = ImportGuard::new();
    let state = AiState::new();
    let mock = mock_store();
    let preview =
        preview_registered_with(&dir, &guard, id, &LimitsInput::default()).expect("prévia");
    let prepare = || {
        prepare_send_with(
            &dir,
            &guard,
            &state,
            id,
            &LimitsInput::default(),
            Some(&preview.token),
            || Ok(keyring_of(&mock)),
        )
        .expect("envio preparado")
    };
    let first = prepare();
    let second = prepare();

    save_generated_with(&dir, id, first.saved_before.as_deref(), &named("primeira"))
        .expect("a que termina primeiro grava");
    assert_eq!(
        save_generated_with(&dir, id, second.saved_before.as_deref(), &named("segunda")),
        Err(DISCARDED.to_string())
    );
    assert_eq!(stored(&dir, id), named("primeira"));
}

#[test]
fn an_edit_made_over_a_profile_that_changed_is_refused_and_writes_nothing() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    seed(&dir, id, &named("lido")).expect("o que a tela leu");
    seed(&dir, id, &named("outra janela")).expect("outra janela gerou");

    assert_eq!(
        save_profile_input_with(&dir, id, value(&named("minha")), value(&named("lido")))
            .unwrap_err(),
        PROFILE_CHANGED
    );
    assert_eq!(stored(&dir, id), named("outra janela"));
    assert_eq!(
        save_profile_input_with(&dir, id, value(&named("minha")), serde_json::json!({}))
            .unwrap_err(),
        "o perfil do produto não está no formato esperado"
    );
    assert_eq!(stored(&dir, id), named("outra janela"));
}

#[test]
fn a_write_between_the_read_and_the_save_is_a_conflict() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    seed(&dir, id, &named("lido")).expect("o que a tela leu");

    let err = save_profile_input_after(
        &dir,
        id,
        value(&named("minha")),
        value(&named("lido")),
        || seed(&dir, id, &named("outra janela")).expect("no meio"),
    )
    .unwrap_err();
    assert_eq!(err, PROFILE_CHANGED);
    assert_eq!(stored(&dir, id), named("outra janela"));
}

#[test]
fn an_unreadable_stored_profile_is_a_conflict_and_stays_as_it_is() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    store_of(&dir)
        .save_sent_profile(ProjectId::new(id), None, b"lixo")
        .expect("banco editado à mão");

    assert_eq!(
        save_profile_input_with(&dir, id, value(&named("minha")), value(&named("lido")))
            .unwrap_err(),
        PROFILE_CHANGED
    );
    assert_eq!(
        store_of(&dir).profile(ProjectId::new(id)).expect("ler"),
        Some(b"lixo".to_vec())
    );
}

#[test]
fn the_same_profile_written_in_another_format_is_not_a_conflict() {
    let base = Dir::new();
    let (dir, id) = registered(&base);
    let pretty = serde_json::to_vec_pretty(&named("lido")).expect("json");
    store_of(&dir)
        .save_sent_profile(ProjectId::new(id), None, &pretty)
        .expect("outra formatação");

    save_profile_input_with(&dir, id, value(&named("minha")), value(&named("lido")))
        .expect("o conteúdo é o mesmo");
    assert_eq!(stored(&dir, id), named("minha"));
}

fn all_file_bytes(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).expect("metadata");
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                out.push((path.clone(), fs::read(&path).expect("ler arquivo do teste")));
            }
        }
    }
    out
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn provider_is_saved_validated_and_read_without_any_key() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    let fail = || Err::<Keyring, KeyringError>(KeyringError::Unavailable);

    let none = provider_view_with(&dir, &state, fail).expect("sem provedor");
    assert_eq!(none, None);

    let invalido = provider("http://exemplo.test/v1");
    let err = save_provider_with(&dir, &invalido).unwrap_err();
    assert_eq!(
        err,
        "o provedor remoto precisa de https; http só é aceito em localhost"
    );
    assert_eq!(
        provider_view_with(&dir, &state, || Err(KeyringError::Unavailable))
            .expect("continua sem provedor"),
        None
    );

    let config = provider("http://127.0.0.1:9/v1");
    save_provider_with(&dir, &config).expect("salvar provedor");
    let mock = mock_store();
    let view = provider_view_with(&dir, &state, || Ok(keyring_of(&mock)))
        .expect("ler provedor")
        .expect("provedor salvo");
    assert_eq!(view.provider, ProviderKind::Ollama);
    assert_eq!(view.base_url, "http://127.0.0.1:9/v1");
    assert_eq!(view.model, "modelo-teste");
    assert!(!view.has_key);
    assert_eq!(view.key_storage, KeyStorage::None);
    assert!(view.keyring_available);
    let json = serde_json::to_string(&view).expect("JSON");
    assert!(json.contains("\"has_key\":false"), "{json}");
    assert!(json.contains("\"key_storage\":\"none\""), "{json}");
}

#[test]
fn keyring_stores_resolves_shows_and_clears_the_key_without_leaking_it() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let conta = account("http://127.0.0.1:9/v1");
    let mock = mock_store();
    let sentinel = "chave-segredo-SENTINELA-1";

    let reply = set_api_key_with(&dir, &state, sentinel, || Ok(keyring_of(&mock)))
        .expect("guardar no chaveiro");
    assert_eq!(reply.storage, KeyStorage::Keyring);
    assert_eq!(reply.notice, None);
    assert!(!serde_json::to_string(&reply)
        .expect("JSON")
        .contains(sentinel));

    let view = provider_view_with(&dir, &state, || Ok(keyring_of(&mock)))
        .expect("view")
        .expect("provedor");
    assert!(view.has_key);
    assert_eq!(view.key_storage, KeyStorage::Keyring);
    assert!(!serde_json::to_string(&view)
        .expect("JSON")
        .contains(sentinel));
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some(sentinel)
    );

    clear_api_key_with(&dir, &state, || Ok(keyring_of(&mock))).expect("apagar do chaveiro");
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))),
        None
    );
    let view = provider_view_with(&dir, &state, || Ok(keyring_of(&mock)))
        .expect("view")
        .expect("provedor");
    assert!(!view.has_key);
    assert_eq!(view.key_storage, KeyStorage::None);
}

#[test]
fn without_keyring_the_key_stays_in_session_memory_and_never_on_disk() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let conta = account("http://127.0.0.1:9/v1");
    let sentinel = "chave-sessao-SENTINELA-2";

    let reply = set_api_key_with(&dir, &state, sentinel, || Err(KeyringError::Unavailable))
        .expect("sessão");
    assert_eq!(reply.storage, KeyStorage::Session);
    assert_eq!(reply.notice, Some(NOTICE_KEY_SESSION));
    assert_eq!(
        NOTICE_KEY_SESSION,
        "a chave não pôde ser guardada no chaveiro do sistema: ela vale só nesta sessão do herald; verifique o Secret Service para guardá-la"
    );
    let json = serde_json::to_string(&reply).expect("JSON");
    assert!(json.contains("\"storage\":\"session\""), "{json}");
    assert!(!json.contains(sentinel), "{json}");
    assert!(!format!("{state:?}").contains(sentinel), "{state:?}");

    assert_eq!(
        resolve_key_with(&conta, &state, || Err(KeyringError::Unavailable)).as_deref(),
        Some(sentinel)
    );
    let view = provider_view_with(&dir, &state, || Err(KeyringError::Unavailable))
        .expect("view")
        .expect("provedor");
    assert!(view.has_key);
    assert_eq!(view.key_storage, KeyStorage::Session);
    assert!(!view.keyring_available);
    assert!(!serde_json::to_string(&view)
        .expect("JSON")
        .contains(sentinel));

    for (path, bytes) in all_file_bytes(base.path().join("data").as_path()) {
        assert!(
            !contains_bytes(&bytes, sentinel.as_bytes()),
            "a chave foi para o disco em {}",
            path.display()
        );
    }
    let arquivos = all_file_bytes(base.path().join("data").as_path());
    assert!(
        !arquivos.is_empty(),
        "premissa: há arquivos na pasta de dados"
    );
    assert!(
        arquivos
            .iter()
            .any(|(_, bytes)| contains_bytes(bytes, b"modelo-teste")),
        "premissa: a varredura enxerga o projects.db (o provedor está gravado)"
    );
    assert!(
        arquivos
            .iter()
            .all(|(_, bytes)| !contains_bytes(bytes, sentinel.as_bytes())),
        "a chave de sessão não pode estar em nenhum arquivo"
    );

    let err = clear_api_key_with(&dir, &state, || Err(KeyringError::Locked)).unwrap_err();
    assert_eq!(
        err, "o chaveiro do sistema está bloqueado ou recusou o acesso",
        "chaveiro inacessível tem de devolver erro, não sucesso"
    );
    assert_eq!(
        resolve_key_with(&conta, &state, || Err(KeyringError::Unavailable)),
        None,
        "a sessão foi limpa mesmo com o erro do chaveiro"
    );
}

#[test]
fn session_key_takes_precedence_over_a_key_left_in_the_keyring() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let conta = account("http://127.0.0.1:9/v1");
    let mock = mock_store();
    keyring_of(&mock)
        .set(&conta, "chave-antiga-do-chaveiro")
        .expect("chave antiga no chaveiro");

    let reply = set_api_key_with(&dir, &state, "chave-nova-da-sessao", || {
        Err(KeyringError::Locked)
    })
    .expect("sessão");
    assert_eq!(reply.storage, KeyStorage::Session);
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-nova-da-sessao")
    );
    let view = provider_view_with(&dir, &state, || Ok(keyring_of(&mock)))
        .expect("view")
        .expect("provedor");
    assert!(view.has_key);
    assert_eq!(view.key_storage, KeyStorage::Session);
    assert!(view.keyring_available);

    clear_api_key_with(&dir, &state, || Ok(keyring_of(&mock))).expect("limpar");
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))),
        None
    );
}

#[test]
fn changing_the_provider_origin_does_not_reuse_the_key() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    let primeiro = "http://127.0.0.1:9/v1";
    let outro = "http://127.0.0.1:10/v1";
    let conta_primeiro = account(primeiro);
    let conta_outro = account(outro);
    assert_ne!(conta_primeiro, conta_outro);

    save_provider_with(&dir, &provider(primeiro)).expect("provedor A");
    let mock = mock_store();
    set_api_key_with(&dir, &state, "chave-do-destino-A", || Ok(keyring_of(&mock)))
        .expect("chave no chaveiro");
    assert_eq!(
        resolve_key_with(&conta_primeiro, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-do-destino-A")
    );

    save_provider_with(&dir, &provider(outro)).expect("provedor B");
    assert_eq!(
        resolve_key_with(&conta_outro, &state, || Ok(keyring_of(&mock))),
        None,
        "trocar a origem não pode reutilizar a chave do destino antigo"
    );
    let view = provider_view_with(&dir, &state, || Ok(keyring_of(&mock)))
        .expect("view")
        .expect("provedor");
    assert!(!view.has_key, "a chave não vale para a origem nova");

    save_provider_with(&dir, &provider(primeiro)).expect("volta ao provedor A");
    assert_eq!(
        resolve_key_with(&conta_primeiro, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-do-destino-A"),
        "voltar à origem original acha a chave dela"
    );

    // O mesmo vale para a chave de sessão (chaveiro indisponível): fica amarrada à conta.
    let state_sessao = AiState::new();
    save_provider_with(&dir, &provider(outro)).expect("provedor B");
    set_api_key_with(&dir, &state_sessao, "chave-sessao-B", || {
        Err(KeyringError::Unavailable)
    })
    .expect("sessão em B");
    assert_eq!(
        resolve_key_with(&conta_outro, &state_sessao, || Err(
            KeyringError::Unavailable
        ))
        .as_deref(),
        Some("chave-sessao-B")
    );
    save_provider_with(&dir, &provider(primeiro)).expect("provedor A de novo");
    assert_eq!(
        resolve_key_with(&conta_primeiro, &state_sessao, || Err(
            KeyringError::Unavailable
        )),
        None,
        "a chave de sessão de B não vale para A"
    );
}

#[test]
fn session_status_does_not_read_the_keyring_when_a_session_key_exists() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let conta = account("http://127.0.0.1:9/v1");
    let mock = mock_store();
    keyring_of(&mock)
        .set(&conta, "chave-antiga")
        .expect("cria a credencial no mock");
    set_api_key_with(&dir, &state, "chave-sessao", || {
        Err(KeyringError::Unavailable)
    })
    .expect("sessão");
    mock_cred(&mock, &conta).set_error(no_access());

    let view = provider_view_with(&dir, &state, || Ok(keyring_of(&mock)))
        .expect("view")
        .expect("provedor");
    assert!(view.has_key);
    assert_eq!(view.key_storage, KeyStorage::Session);
    assert!(
        view.keyring_available,
        "com sessão, o status não lê a credencial do chaveiro"
    );
}

#[test]
fn invalid_key_is_refused_before_opening_the_keyring() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let opened = Cell::new(0_u32);
    let longa = "k".repeat(MAX_API_KEY_BYTES + 1);
    let mut erros = Vec::new();
    for key in ["", "   ", "abc\ndef", longa.as_str()] {
        match set_api_key_with(&dir, &state, key, || {
            opened.set(opened.get() + 1);
            Err(KeyringError::Unavailable)
        }) {
            Err(e) if e == KEY_REJECTED => {}
            outro => erros.push(format!("{:?} para chave {key:?}", outro.map(|_| ()))),
        }
    }
    assert!(erros.is_empty(), "{erros:#?}");
    assert_eq!(opened.get(), 0, "chave inválida não abre o chaveiro");
    assert_eq!(
        KEY_REJECTED,
        "a chave de API está vazia, é longa demais ou tem caracteres inválidos"
    );

    let no_limite = "k".repeat(MAX_API_KEY_BYTES);
    let reply = set_api_key_with(&dir, &state, &no_limite, || {
        opened.set(opened.get() + 1);
        Err(KeyringError::Unavailable)
    })
    .expect("4096 bytes é o limite exato aceito");
    assert_eq!(reply.storage, KeyStorage::Session);
    assert_eq!(opened.get(), 1, "chave no limite exata abre o chaveiro");
    opened.set(0);

    let sem_provedor_base = Dir::new();
    let sem_provedor = data_dir(&sem_provedor_base);
    let err = set_api_key_with(&sem_provedor, &state, "chave-valida", || {
        opened.set(opened.get() + 1);
        Err(KeyringError::Unavailable)
    })
    .unwrap_err();
    assert_eq!(err, PROVIDER_REQUIRED_KEY_SET);
    assert_eq!(
        PROVIDER_REQUIRED_KEY_SET,
        "configure o provedor (endereço e modelo) antes de guardar a chave"
    );
    assert_eq!(opened.get(), 0, "sem provedor não abre o chaveiro");

    let err = clear_api_key_with(&sem_provedor, &state, || {
        opened.set(opened.get() + 1);
        Err(KeyringError::Unavailable)
    })
    .unwrap_err();
    assert_eq!(err, PROVIDER_REQUIRED_KEY_CLEAR);
    assert_eq!(
        PROVIDER_REQUIRED_KEY_CLEAR,
        "configure o provedor (endereço e modelo) antes de apagar a chave"
    );
    assert_eq!(
        opened.get(),
        0,
        "sem provedor não abre o chaveiro ao apagar"
    );
}

#[test]
fn keyring_error_branches_and_session_transition() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let conta = account("http://127.0.0.1:9/v1");
    let mock = mock_store();

    // Sessão existente; gravar no chaveiro com sucesso tem de limpá-la.
    set_api_key_with(&dir, &state, "chave-sessao", || {
        Err(KeyringError::Unavailable)
    })
    .expect("sessão");
    assert_eq!(
        resolve_key_with(&conta, &state, || Err(KeyringError::Unavailable)).as_deref(),
        Some("chave-sessao")
    );
    let reply = set_api_key_with(&dir, &state, "chave-chaveiro", || Ok(keyring_of(&mock)))
        .expect("chaveiro");
    assert_eq!(reply.storage, KeyStorage::Keyring);
    assert_eq!(
        resolve_key_with(&conta, &state, || Err(KeyringError::Unavailable)),
        None,
        "gravar no chaveiro limpa a chave de sessão"
    );
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-chaveiro")
    );

    // Chaveiro abre, mas a gravação falha: cai para a sessão.
    let cred = mock_cred(&mock, &conta);
    cred.set_error(no_access());
    let reply = set_api_key_with(&dir, &state, "chave-fallback", || Ok(keyring_of(&mock)))
        .expect("fallback de sessão");
    assert_eq!(reply.storage, KeyStorage::Session);
    assert_eq!(reply.notice, Some(NOTICE_KEY_SESSION));
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-fallback")
    );

    // Clear com o chaveiro inacessível: a sessão sai, o erro é devolvido e a chave antiga do
    // chaveiro continua lá (o usuário foi avisado).
    let err = clear_api_key_with(&dir, &state, || Err(KeyringError::Locked)).unwrap_err();
    assert_eq!(
        err,
        "o chaveiro do sistema está bloqueado ou recusou o acesso"
    );
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-chaveiro")
    );

    // Leitura do chaveiro falhando: status none/false e nenhuma chave resolvida.
    cred.set_error(no_access());
    let view = provider_view_with(&dir, &state, || Ok(keyring_of(&mock)))
        .expect("view")
        .expect("provedor");
    assert!(!view.has_key);
    assert_eq!(view.key_storage, KeyStorage::None);
    assert!(!view.keyring_available);
    cred.set_error(no_access());
    assert_eq!(
        resolve_key_with(&conta, &state, || Ok(keyring_of(&mock))),
        None
    );

    // Remoção falhando no chaveiro: clear devolve erro.
    cred.set_error(no_access());
    let err = clear_api_key_with(&dir, &state, || Ok(keyring_of(&mock))).unwrap_err();
    assert_eq!(
        err,
        "o chaveiro do sistema está bloqueado ou recusou o acesso"
    );
}

#[test]
fn providers_and_origins_have_separate_key_accounts() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    let ollama = provider("http://127.0.0.1:9/v1");
    let openai = ProviderConfig {
        provider: ProviderKind::Openai,
        ..ollama.clone()
    };
    let conta_ollama = ollama.key_account().expect("conta ollama");
    let conta_openai = openai.key_account().expect("conta openai");
    assert_ne!(conta_ollama, conta_openai);
    assert!(conta_openai.starts_with("openai@"));
    let mock = mock_store();

    save_provider_with(&dir, &ollama).expect("provedor ollama");
    set_api_key_with(&dir, &state, "chave-ollama-sessao", || {
        Err(KeyringError::Unavailable)
    })
    .expect("sessão ollama");
    assert_eq!(
        resolve_key_with(&conta_ollama, &state, || Err(KeyringError::Unavailable)).as_deref(),
        Some("chave-ollama-sessao")
    );

    save_provider_with(&dir, &openai).expect("provedor openai");
    assert_eq!(
        resolve_key_with(&conta_openai, &state, || Err(KeyringError::Unavailable)),
        None,
        "chave de sessão do Ollama não vale para o OpenAI"
    );
    let view = provider_view_with(&dir, &state, || Err(KeyringError::Unavailable))
        .expect("view")
        .expect("provedor");
    assert!(!view.has_key);
    assert_eq!(view.key_storage, KeyStorage::None);

    clear_api_key_with(&dir, &state, || Ok(keyring_of(&mock))).expect("clear openai");
    assert_eq!(
        resolve_key_with(&conta_ollama, &state, || Err(KeyringError::Unavailable)).as_deref(),
        Some("chave-ollama-sessao"),
        "limpar a conta OpenAI não apaga a sessão do Ollama"
    );

    set_api_key_with(&dir, &state, "chave-openai", || Ok(keyring_of(&mock)))
        .expect("chaveiro openai");
    assert_eq!(
        resolve_key_with(&conta_openai, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-openai")
    );
    save_provider_with(&dir, &ollama).expect("volta ao ollama");
    set_api_key_with(&dir, &state, "chave-ollama-chaveiro", || {
        Ok(keyring_of(&mock))
    })
    .expect("chaveiro ollama");
    assert_eq!(
        resolve_key_with(&conta_ollama, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-ollama-chaveiro")
    );

    clear_api_key_with(&dir, &state, || Ok(keyring_of(&mock))).expect("clear ollama");
    assert_eq!(
        resolve_key_with(&conta_ollama, &state, || Ok(keyring_of(&mock))),
        None
    );
    assert_eq!(
        resolve_key_with(&conta_openai, &state, || Ok(keyring_of(&mock))).as_deref(),
        Some("chave-openai"),
        "limpar o Ollama não apaga a chave do OpenAI"
    );
}

#[test]
fn a_corrupted_provider_setting_is_refused_with_a_fixed_text() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let state = AiState::new();
    store_of(&dir)
        .save_setting(PROVIDER_SETTING, b"nao-e-provider-json")
        .expect("gravar lixo no settings");
    let opened = Cell::new(0_u32);

    let err = provider_view_with(&dir, &state, || {
        opened.set(opened.get() + 1);
        Err(KeyringError::Unavailable)
    })
    .unwrap_err();
    assert_eq!(
        err,
        "provedor inválido: confira o nome, o endereço e o modelo"
    );
    let err = set_api_key_with(&dir, &state, "chave-valida", || {
        opened.set(opened.get() + 1);
        Err(KeyringError::Unavailable)
    })
    .unwrap_err();
    assert_eq!(
        err,
        "provedor inválido: confira o nome, o endereço e o modelo"
    );
    assert_eq!(opened.get(), 0, "config inválida não abre o chaveiro");
}

#[test]
fn preview_requires_complete_scan_and_respects_the_guard_and_limits() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let project = project(&base);
    let id = register(&dir, &project);
    let guard = ImportGuard::new();

    let preview =
        preview_registered_with(&dir, &guard, id, &LimitsInput::default()).expect("prévia");
    let paths: Vec<&str> = preview.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["README.md", "docs/guia.md"]);
    assert_eq!(preview.token.len(), 16);
    assert!(!format!("{preview:?}").contains("SEGREDO_REPO_XYZ"));

    let invalido = LimitsInput {
        max_entries: Some(0),
        ..LimitsInput::default()
    };
    let err = preview_registered_with(&dir, &guard, id, &invalido).unwrap_err();
    assert!(err.starts_with("teto inválido (max_entries):"), "{err}");

    let held = guard.try_acquire().expect("trava livre");
    let err = preview_registered_with(&dir, &guard, id, &LimitsInput::default()).unwrap_err();
    assert_eq!(err, BUSY);
    drop(held);

    let err = preview_registered_with(&dir, &guard, 999, &LimitsInput::default()).unwrap_err();
    assert_eq!(err, PROJECT_NOT_FOUND);

    let small = LimitsInput {
        max_entries: Some(1),
        ..LimitsInput::default()
    };
    let err = preview_registered_with(&dir, &guard, id, &small).unwrap_err();
    assert_eq!(
        err,
        "a varredura passou de um teto: nada foi enviado; aumente os tetos ou importe uma pasta menor"
    );

    symlink("nao-existe", project.join(".gitignore")).expect("link no .gitignore");
    let err = preview_registered_with(&dir, &guard, id, &LimitsInput::default()).unwrap_err();
    assert_eq!(
        err,
        "a varredura não terminou por inteiro (algo não pôde ser lido ou um .gitignore não foi lido): nada foi enviado"
    );
}

#[test]
fn first_send_needs_a_matching_preview_and_later_sends_do_not() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let project = project(&base);
    let id = register(&dir, &project);
    let guard = ImportGuard::new();
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let mock = mock_store();
    let key = "chave-sentinela-3";
    set_api_key_with(&dir, &state, key, || Ok(keyring_of(&mock))).expect("chave");

    let preview =
        preview_registered_with(&dir, &guard, id, &LimitsInput::default()).expect("prévia");

    let err = prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        None,
        || Ok(keyring_of(&mock)),
    )
    .unwrap_err();
    assert_eq!(err, PREVIEW_REQUIRED);

    let err = prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        Some("token-errado"),
        || Ok(keyring_of(&mock)),
    )
    .unwrap_err();
    assert_eq!(err, PREVIEW_STALE);

    let prepared = prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        Some(&preview.token),
        || Ok(keyring_of(&mock)),
    )
    .expect("envio preparado");
    assert_eq!(prepared.provider.model, "modelo-teste");
    assert_eq!(prepared.api_key.as_deref(), Some(key));
    assert!(!format!("{prepared:?}").contains(key), "{prepared:?}");
    assert!(!format!("{prepared:?}").contains("SEGREDO_REPO_XYZ"));
    assert_eq!(prepared.collected.contents().len(), 2);

    let profile = sample_profile();
    seed(&dir, id, &profile).expect("salvar perfil");

    // Já há perfil salvo: a próxima geração não precisa de prévia (T2), mas relê o conteúdo.
    fs::write(project.join("docs/guia.md"), b"abce").expect("mudar conteúdo");
    let prepared = prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        None,
        || Ok(keyring_of(&mock)),
    )
    .expect("2º envio sem prévia");
    assert!(
        prepared
            .collected
            .contents()
            .iter()
            .any(|c| c.text() == "abce"),
        "o conteúdo novo tem de ser relido"
    );
    let err = prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        Some(&preview.token),
        || Ok(keyring_of(&mock)),
    )
    .unwrap_err();
    assert_eq!(err, PREVIEW_STALE, "token velho continua recusado");
}

#[test]
fn an_edit_keeps_the_first_send_confirmation() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let project = project(&base);
    let id = register(&dir, &project);
    let guard = ImportGuard::new();
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");

    let profile = sample_profile();
    let preview =
        preview_registered_with(&dir, &guard, id, &LimitsInput::default()).expect("prévia");

    let err = prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        None,
        || Err(KeyringError::Unavailable),
    )
    .unwrap_err();
    assert_eq!(err, PREVIEW_REQUIRED);
    prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        Some(&preview.token),
        || Err(KeyringError::Unavailable),
    )
    .expect("com a prévia, o 1º envio prepara");

    seed(&dir, id, &profile).expect("marca o 1º envio confirmado");
    prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        None,
        || Err(KeyringError::Unavailable),
    )
    .expect("depois do 1º envio confirmado, não pede prévia");

    let mut editado = profile.clone();
    editado.identity.product_name.text = "Herald editado".to_string();
    save_profile_input_with(&dir, id, value(&editado), value(&profile))
        .expect("salvar edição depois do 1º envio");
    prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        None,
        || Err(KeyringError::Unavailable),
    )
    .expect("editar o perfil não desfaz a confirmação do 1º envio");
}

#[test]
fn without_key_the_prepared_send_has_no_key_and_writes_no_repo_content() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let project = project(&base);
    let id = register(&dir, &project);
    let guard = ImportGuard::new();
    let state = AiState::new();
    save_provider_with(&dir, &provider("http://127.0.0.1:9/v1")).expect("provedor");
    let preview =
        preview_registered_with(&dir, &guard, id, &LimitsInput::default()).expect("prévia");
    let prepared = prepare_send_with(
        &dir,
        &guard,
        &state,
        id,
        &LimitsInput::default(),
        Some(&preview.token),
        || Err(KeyringError::Unavailable),
    )
    .expect("sem chave ainda prepara");
    assert_eq!(prepared.api_key, None);

    let profile = sample_profile();
    seed(&dir, id, &profile).expect("salvar perfil");
    let loaded = load_profile_with(&dir, id)
        .expect("ler perfil")
        .expect("perfil salvo");
    assert_eq!(loaded, profile);

    let arquivos = all_file_bytes(base.path().join("data").as_path());
    assert!(
        !arquivos.is_empty(),
        "premissa: há arquivos na pasta de dados"
    );
    assert!(
        arquivos
            .iter()
            .any(|(_, bytes)| contains_bytes(bytes, b"Herald")),
        "premissa: a varredura enxerga o perfil gravado no projects.db"
    );
    for (path, bytes) in arquivos {
        assert!(
            !contains_bytes(&bytes, b"SEGREDO_REPO_XYZ"),
            "conteúdo do repositório foi para o disco em {}",
            path.display()
        );
    }
}

#[test]
fn edited_profile_is_validated_replaced_and_tied_to_an_existing_project() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let project = project(&base);
    let id = register(&dir, &project);

    assert_eq!(load_profile_with(&dir, id).expect("ler"), None);
    let valido = value(&sample_profile());
    let err = save_profile_input_with(&dir, id, serde_json::json!({}), valido.clone()).unwrap_err();
    assert_eq!(err, "o perfil do produto não está no formato esperado");

    let mut vazio = valido.clone();
    vazio["identity"]["product_name"]["text"] = serde_json::json!("\u{0085}");
    assert_eq!(
        save_profile_input_with(&dir, id, vazio, valido.clone()).unwrap_err(),
        "perfil inválido (identity.product_name): texto vazio"
    );
    let mut nulo = valido.clone();
    nulo["problem_and_solution"]["main_use_cases"] = serde_json::json!([
        {"text": "a\u{0}b", "basis": "assumption"}
    ]);
    assert_eq!(
        save_profile_input_with(&dir, id, nulo, valido.clone()).unwrap_err(),
        "perfil inválido (problem_and_solution.main_use_cases[0]): contém caractere inválido"
    );
    assert_eq!(
        load_profile_with(&dir, id).expect("ler"),
        None,
        "perfil com campo vazio ou NUL não pode ser gravado"
    );
    assert_eq!(
        save_profile_input_with(&dir, id, valido.clone(), valido.clone()).unwrap_err(),
        PROFILE_CHANGED,
        "editar não cria um perfil que não existe"
    );
    assert_eq!(load_profile_with(&dir, id).expect("ler"), None);
    assert_eq!(
        load_profile_with(&dir, 999).unwrap_err(),
        PROJECT_NOT_FOUND,
        "projeto inexistente é erro, não 'sem perfil'"
    );

    let mut grande = serde_json::to_value(sample_profile()).expect("valor do perfil");
    grande["identity"]["product_name"]["text"] = serde_json::json!("x".repeat(MAX_PROFILE_BYTES));
    let err = save_profile_input_with(&dir, id, grande, valido.clone()).unwrap_err();
    assert_eq!(err, "o perfil do produto não está no formato esperado");
    assert_eq!(
        load_profile_with(&dir, id).expect("ler"),
        None,
        "perfil acima do teto não pode ser gravado"
    );

    let mut profile = sample_profile();
    seed(&dir, id, &profile).expect("perfil inicial");
    let lido = value(&profile);
    profile.identity.product_name.text = "Herald editado".to_string();
    save_profile_input_with(&dir, id, value(&profile), lido).expect("perfil editado");
    let loaded = load_profile_with(&dir, id)
        .expect("ler")
        .expect("perfil editado");
    assert_eq!(loaded.identity.product_name.text, "Herald editado");
    assert_eq!(loaded, profile);

    assert_eq!(
        save_profile_input_with(&dir, 999, value(&profile), value(&profile)).unwrap_err(),
        PROJECT_NOT_FOUND,
        "projeto removido não é conflito"
    );
    let err = seed(&dir, 999, &profile).unwrap_err();
    assert_eq!(err, PROJECT_NOT_FOUND);
    assert_eq!(
        load_profile_with(&dir, 999).unwrap_err(),
        PROJECT_NOT_FOUND,
        "id que não está no registro não é o mesmo que projeto sem perfil"
    );
}

#[test]
fn a_root_that_resolves_elsewhere_is_refused_before_collecting() {
    let base = Dir::new();
    let dir = data_dir(&base);
    let project = project(&base);
    let id = register(&dir, &project);
    let guard = ImportGuard::new();

    let em_outro_lugar = base.path().join("outro");
    fs::rename(&project, &em_outro_lugar).expect("mover o projeto");
    symlink(&em_outro_lugar, &project).expect("link no lugar da raiz");

    let err = preview_registered_with(&dir, &guard, id, &LimitsInput::default()).unwrap_err();
    assert_eq!(err, ROOT_CHANGED);
}

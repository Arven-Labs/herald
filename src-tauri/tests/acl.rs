//! O ACL do Tauri EXECUTADO (ADR 0005, T8): o mesmo app (`configure`) e o contexto REAL
//! (`tauri.conf.json` + `capabilities/` + `build.rs`) sobre o runtime de teste do Tauri. Uma
//! mensagem de IPC vinda da janela `main` é recusada ou aceita pelo ACL de verdade, sem janela
//! gráfica e sem abrir o seletor: o `import_folder` é chamado com um campo desconhecido, que só é
//! recusado DEPOIS do ACL, pela leitura dos argumentos.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use herald_app_lib::ai::{PROVIDER_REQUIRED_KEY_CLEAR, PROVIDER_REQUIRED_KEY_SET};
use herald_app_lib::capture::CAPTURE_INVALID_URL;
use herald_app_lib::configure;
use herald_app_lib::projects::DataDir;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindowBuilder};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// Pergunta ao app real, com uma pasta de dados temporária gerenciada (nunca a pasta de dados real).
fn ask(cmd: &str, body: serde_json::Value) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "herald-acl-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = ask_with(cmd, body, Some(dir.clone()));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Como `ask`, mas devolve o JSON da resposta em `Ok` (para comandos que respondem um valor).
fn ask_reply(cmd: &str, body: serde_json::Value) -> Result<serde_json::Value, String> {
    let dir = std::env::temp_dir().join(format!(
        "herald-acl-reply-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = ask_reply_with(cmd, body, Some(dir.clone()));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn ask_reply_with(
    cmd: &str,
    body: serde_json::Value,
    dir: Option<PathBuf>,
) -> Result<serde_json::Value, String> {
    let app = configure(mock_builder())
        .build(tauri::generate_context!())
        .expect("montar o app com o contexto real");
    if let Some(dir) = dir {
        let state: DataDir = Ok(dir);
        app.manage(Arc::new(state));
    }
    let webview = app.get_webview_window("main").unwrap_or_else(|| {
        WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("criar a janela main")
    });
    get_ipc_response(
        &webview,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("url"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map_err(|value| value.to_string())?
    .deserialize::<serde_json::Value>()
    .map_err(|error| error.to_string())
}

/// Como `ask`, mas `None` NÃO gerencia o estado: prende a ordem `build` → `manage` → `run`.
fn ask_with(cmd: &str, body: serde_json::Value, dir: Option<PathBuf>) -> Result<(), String> {
    let app = configure(mock_builder())
        .build(tauri::generate_context!())
        .expect("montar o app com o contexto real");
    if let Some(dir) = dir {
        let state: DataDir = Ok(dir);
        app.manage(Arc::new(state));
    }
    let webview = app.get_webview_window("main").unwrap_or_else(|| {
        WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("criar a janela main")
    });
    get_ipc_response(
        &webview,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("url"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[test]
fn every_plugin_command_the_page_could_try_is_refused_by_the_acl() {
    let cmds = [
        "plugin:dialog|open",
        "plugin:dialog|save",
        "plugin:dialog|message",
        "plugin:dialog|ask",
        "plugin:event|emit",
        "plugin:event|listen",
        "plugin:fs|read_file",
        "plugin:window|close",
        "plugin:webview|create_webview_window",
    ];
    let mut wrong = Vec::new();
    for cmd in cmds {
        match ask(cmd, serde_json::json!({})) {
            Err(e) if e.contains("not allowed") => {}
            other => wrong.push(format!("{cmd}: {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn an_app_command_outside_the_manifest_is_refused_by_the_acl() {
    // Sem o `AppManifest` do `build.rs` o Tauri não confere comando do app: este cairia em
    // "command not found", não em "not allowed".
    let result = ask("not_registered", serde_json::json!({}));

    assert!(
        matches!(&result, Err(e) if e.contains("not allowed")),
        "{result:?}"
    );
}

#[test]
fn the_import_command_passes_the_acl_and_stops_at_its_arguments() {
    let result = ask(
        "import_folder",
        serde_json::json!({ "limits": { "path": "/" } }),
    );

    // Passou do ACL (não é "not allowed") e parou na leitura dos argumentos (`deny_unknown_fields`):
    // o seletor nunca abre.
    assert!(
        matches!(&result, Err(e) if !e.contains("not allowed") && e.contains("unknown field")),
        "{result:?}"
    );
}

#[test]
fn list_projects_passes_the_acl_and_runs_against_the_managed_data_dir() {
    // Sem argumentos: o Tauri lê cada argumento pela chave, então uma chave a mais é ignorada
    // (tauri 2.13.0, `ipc/command.rs`, `CommandArg for D`) e o comando roda inteiro.
    let plain = ask("list_projects", serde_json::json!({}));
    let extra = ask("list_projects", serde_json::json!({ "path": "/" }));

    assert!(plain.is_ok(), "{plain:?}");
    assert!(extra.is_ok(), "{extra:?}");
}

#[test]
fn the_id_commands_pass_the_acl_and_stop_at_their_arguments() {
    let mut wrong = Vec::new();
    for (cmd, body, wanted) in [
        (
            "open_project",
            serde_json::json!({ "id": "x" }),
            "invalid args `id`",
        ),
        (
            "open_project",
            serde_json::json!({ "id": 1, "limits": { "path": "/" } }),
            "unknown field",
        ),
        (
            "remove_project",
            serde_json::json!({ "id": "x" }),
            "invalid args `id`",
        ),
    ] {
        match ask(cmd, body) {
            Err(e) if !e.contains("not allowed") && e.contains(wanted) => {}
            other => wrong.push(format!("{cmd}: {other:?} (esperava `{wanted}`)")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_analysis_commands_pass_the_acl_and_reach_their_argument_or_data_checks() {
    let mut wrong = Vec::new();
    for (cmd, body, esperado) in [
        ("get_provider", serde_json::json!({}), None),
        (
            "load_profile",
            serde_json::json!({ "id": 1 }),
            Some("esse projeto não está no registro"),
        ),
        (
            "save_provider",
            serde_json::json!({
                "config": { "provider": "ollama", "base_url": "http://exemplo.test/v1", "model": "m" }
            }),
            Some("o provedor remoto precisa de https; http só é aceito em localhost"),
        ),
        (
            "set_api_key",
            serde_json::json!({
                "key": "chave-de-teste",
                "expected": { "provider": "ollama", "base_url": "http://127.0.0.1:9/v1", "model": "m" },
            }),
            Some(PROVIDER_REQUIRED_KEY_SET),
        ),
        (
            "clear_api_key",
            serde_json::json!({
                "expected": { "provider": "ollama", "base_url": "http://127.0.0.1:9/v1", "model": "m" },
            }),
            Some(PROVIDER_REQUIRED_KEY_CLEAR),
        ),
        (
            "preview_profile",
            serde_json::json!({ "id": 1, "limits": {} }),
            Some("esse projeto não está no registro"),
        ),
        (
            "generate_profile",
            serde_json::json!({
                "id": 1,
                "limits": {},
                "expected": { "provider": "ollama", "base_url": "http://127.0.0.1:9/v1", "model": "m" },
            }),
            Some("esse projeto não está no registro"),
        ),
        (
            "regenerate_section",
            serde_json::json!({
                "id": 1,
                "section": "audience",
                "limits": {},
                "token": "t",
                "expected": { "provider": "ollama", "base_url": "http://127.0.0.1:9/v1", "model": "m" },
            }),
            Some("esse projeto não está no registro"),
        ),
        (
            "generate_marketing",
            serde_json::json!({
                "id": 1,
                "language": "en",
                "style": "benefit",
                "provider": { "provider": "ollama", "base_url": "http://127.0.0.1:9/v1", "model": "m" },
                "profile": {},
            }),
            Some("esse projeto não está no registro"),
        ),
        // Pacote inválido: passa do ACL e dos argumentos e para antes do seletor.
        (
            "export_marketing",
            serde_json::json!({
                "productName": "Loja",
                "language": "en",
                "style": "benefit",
                "pack": {},
                "profile": null,
            }),
            Some("os textos a exportar não estão no formato esperado"),
        ),
        // O perfil é lido antes do pacote: os dois casos param antes do seletor em qualquer código.
        (
            "export_marketing",
            serde_json::json!({
                "productName": "Loja",
                "language": "en",
                "style": "benefit",
                "pack": {},
                "profile": {},
            }),
            Some("o perfil do produto não está no formato esperado"),
        ),
        (
            "export_marketing",
            serde_json::json!({
                "productName": "Loja",
                "language": "en",
                "style": "benefit",
                "pack": {},
            }),
            Some("invalid args `profile`"),
        ),
        (
            "save_profile",
            serde_json::json!({ "id": 1, "profile": {}, "expected": {} }),
            Some("o perfil do produto não está no formato esperado"),
        ),
    ] {
        match (ask(cmd, body), esperado) {
            (Ok(()), None) => {}
            (Err(e), Some(texto)) if !e.contains("not allowed") && e.contains(texto) => {}
            (other, esperado) => wrong.push(format!("{cmd}: {other:?} (esperava {esperado:?})")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_capture_command_passes_the_acl_and_stops_at_its_arguments() {
    // URL inválida: passa do ACL e da leitura dos argumentos, e para na validação, antes de abrir
    // o seletor (que travaria o teste).
    let refused = ask_reply(
        "capture_page",
        serde_json::json!({
            "input": {
                "url": "sem-esquema",
                "local_app": false,
                "width": 1280,
                "height": 800,
                "full_page": false,
            }
        }),
    );
    assert_eq!(
        refused,
        Ok(serde_json::json!({
            "kind": "refused",
            "text": CAPTURE_INVALID_URL,
            "warnings": [],
        }))
    );

    // Campo desconhecido dentro de `input` (`path`): recusado pela leitura dos argumentos, e não
    // pelo ACL (o Tauri ignora chaves extras no nível de cima do corpo).
    let unknown = ask_reply(
        "capture_page",
        serde_json::json!({
            "input": {
                "url": "http://exemplo.test/",
                "local_app": false,
                "width": 1280,
                "height": 800,
                "full_page": false,
                "path": "/tmp/x.png",
            }
        }),
    );
    assert!(
        matches!(&unknown, Err(e) if !e.contains("not allowed") && e.contains("unknown field")),
        "{unknown:?}"
    );

    // Sem `input`: argumento ausente, também depois do ACL.
    let missing = ask_reply("capture_page", serde_json::json!({}));
    assert!(
        matches!(&missing, Err(e) if !e.contains("not allowed") && e.contains("invalid args")),
        "{missing:?}"
    );
}

#[test]
fn a_command_that_reads_the_data_dir_fails_when_nobody_managed_it() {
    // Prende a ordem `build()` → `manage()` → `run()` de `run`: o `setup` do Tauri só roda dentro de
    // `run` (tauri 2.13.0, `app.rs:1533`), então o estado tem de ser posto antes. Sem ele, o comando
    // falha com este texto (`state.rs:64`).
    let result = ask_with("list_projects", serde_json::json!({}), None);

    assert!(
        matches!(&result, Err(e) if e.contains("state not managed")),
        "{result:?}"
    );
}

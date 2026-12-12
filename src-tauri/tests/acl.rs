//! O ACL do Tauri EXECUTADO (ADR 0005, T8): o mesmo app (`configure`) e o contexto REAL
//! (`tauri.conf.json` + `capabilities/` + `build.rs`) sobre o runtime de teste do Tauri. Uma
//! mensagem de IPC vinda da janela `main` é recusada ou aceita pelo ACL de verdade, sem janela
//! gráfica e sem abrir o seletor: o `import_folder` é chamado com um campo desconhecido, que só é
//! recusado DEPOIS do ACL, pela leitura dos argumentos.

use herald_app_lib::configure;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindowBuilder};

fn ask(cmd: &str, body: serde_json::Value) -> Result<(), String> {
    let app = configure(mock_builder())
        .build(tauri::generate_context!())
        .expect("montar o app com o contexto real");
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

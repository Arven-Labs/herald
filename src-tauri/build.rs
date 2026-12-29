//! Gera o contexto do Tauri e as permissões de cada comando do app. Sem o `AppManifest`, o Tauri
//! só confere o ACL dos comandos de plugin: qualquer comando do app ficaria aberto à webview
//! (tauri 2.13.0, `webview/mod.rs`, ao redor da linha 2231). Com ele, cada comando listado aqui
//! precisa de `allow-<nome>` numa capability, e comando novo nasce fechado.

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "import_folder",
        "list_projects",
        "open_project",
        "remove_project",
        "get_provider",
        "save_provider",
        "set_api_key",
        "clear_api_key",
        "preview_profile",
        "generate_profile",
        "regenerate_section",
        "load_profile",
        "save_profile",
        "generate_marketing",
        "export_marketing",
        "capture_page",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri-build falhou");
}

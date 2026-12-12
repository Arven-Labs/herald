//! Casca Tauri do herald (ADR 0006, fatia 2a): só abre a janela; a lógica está em `herald_app_lib`.

fn main() {
    herald_app_lib::run();
}

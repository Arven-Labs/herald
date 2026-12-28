//! Reconhece, pelo caminho, os textos que o export grava (ADR 0014).

/// O caminho relativo é um texto exportado pelo herald?
pub(crate) fn is_export_copy(relative: &[u8]) -> bool {
    let _ = relative;
    false
}

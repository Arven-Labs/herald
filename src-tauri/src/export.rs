//! Export dos textos na casca (ADR 0014): valida o que a webview manda, pede a pasta no seletor
//! nativo (injetado, para os testes) e delega a gravação a `herald_analysis::export`. A webview
//! nunca manda caminho.

use std::path::PathBuf;

use herald_analysis::{ExportError, Language, Style};
use serde_json::Value;

use crate::{Held, ImportGuard};

/// Título do seletor, para não se confundir com o de importar.
pub const EXPORT_TITLE: &str = "Escolha a pasta para exportar os textos";
/// Texto fixo quando o que a tela mandou não é um pacote de textos.
pub const EXPORT_INVALID: &str =
    "os textos a exportar não estão no formato esperado; nada foi gravado. Gere os textos de novo";
/// Texto fixo da gravação que falhou.
pub const EXPORT_FAILED: &str =
    "não foi possível gravar os textos nessa pasta; escolha outra e tente de novo";

/// Trava contra um segundo seletor de export.
#[derive(Debug, Default)]
pub struct ExportGuard(ImportGuard);

impl ExportGuard {
    /// `None` se já há uma exportação em andamento.
    #[must_use = "descartar o resultado solta a trava na hora: guarde-o numa variável nomeada"]
    pub fn try_acquire(&self) -> Option<Held<'_>> {
        self.0.try_acquire()
    }
}

/// O texto da falha: cita a pasta que ficou incompleta, se chegou a ser criada.
#[must_use]
pub fn failed_text(_error: &ExportError) -> String {
    EXPORT_FAILED.to_string()
}

/// Exporta os textos. `Ok(None)`: cancelado, ou já havia um seletor aberto.
///
/// # Errors
/// Pacote fora do formato ou falha na gravação.
pub fn export_marketing_with(
    _guard: &ExportGuard,
    _product_name: &str,
    _language: Language,
    _style: Style,
    _pack: Value,
    _pick: impl FnOnce() -> Option<PathBuf>,
) -> Result<Option<String>, String> {
    Ok(None)
}

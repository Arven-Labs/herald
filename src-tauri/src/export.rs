//! Export dos textos na casca (ADR 0014): valida o que a webview manda, pede a pasta no seletor
//! nativo (injetado, para os testes) e delega a gravação a `herald_analysis::export`. A webview
//! nunca manda caminho.

use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use herald_analysis::{
    export_campaign, parse_marketing, profile_from_value, CampaignInfo, ExportError, Language,
    ShareableProfile, Style,
};
use herald_core::escape::escape;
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

/// Texto fixo quando já há um seletor de export aberto (a tela pode ter sido recriada).
pub const EXPORT_BUSY: &str = "já há uma exportação aberta; termine-a ou cancele-a e tente de novo";

/// Texto fixo do perfil com algo que parece segredo. A tela compara com ele (`app/src/api.ts`).
pub const EXPORT_SECRET: &str = "o perfil tem um trecho que parece segredo (chave, token ou senha); nada foi gravado. Desmarque a caixa do perfil para exportar só os textos";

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

/// O texto da falha: cita a pasta que ficou incompleta, se chegou a ser criada. O caminho vai
/// entre FSI (U+2068) e PDI (U+2069), como um `<bdi>`: letras R/AL do caminho passam pelo
/// `escape` (são letras) e, sem o isolado, reordenariam números e pontuação da frase. Um controle
/// bidi do próprio caminho sai escapado (`\u{202e}`) e não fecha o isolado.
#[must_use]
pub fn failed_text(error: &ExportError) -> String {
    match &error.folder {
        None => EXPORT_FAILED.to_string(),
        Some(folder) => format!(
            "{EXPORT_FAILED}. A pasta \u{2068}{}\u{2069} ficou incompleta e pode ser apagada",
            String::from_utf8_lossy(folder.as_os_str().as_bytes())
        ),
    }
}

/// Exporta os textos e, se `profile` não for `null`, o perfil. `Ok(None)`: cancelado.
///
/// # Errors
/// Outro seletor aberto, perfil ou pacote fora do formato, segredo no perfil ou falha na gravação.
pub fn export_marketing_with(
    guard: &ExportGuard,
    product_name: &str,
    language: Language,
    style: Style,
    pack: Value,
    profile: Value,
    pick: impl FnOnce() -> Option<PathBuf>,
) -> Result<Option<String>, String> {
    let Some(_held) = guard.try_acquire() else {
        return Err(EXPORT_BUSY.to_string());
    };
    // O perfil e o pacote vieram da webview: são relidos com os limites deles, antes do seletor.
    let profile = match profile {
        Value::Null => None,
        value => Some(profile_from_value(value).map_err(|error| error.to_string())?),
    };
    let pack = parse_marketing(&pack.to_string()).map_err(|_| EXPORT_INVALID.to_string())?;
    let profile = profile
        .as_ref()
        .map(|profile| ShareableProfile::new(profile).ok_or_else(|| EXPORT_SECRET.to_string()))
        .transpose()?;
    let Some(destination) = pick() else {
        return Ok(None);
    };
    let info = CampaignInfo {
        product_name,
        language,
        style,
        profile,
    };
    let folder =
        export_campaign(&destination, &info, &pack).map_err(|error| failed_text(&error))?;
    Ok(Some(escape(folder.as_os_str().as_bytes())))
}

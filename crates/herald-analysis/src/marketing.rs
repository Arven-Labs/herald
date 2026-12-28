//! Textos de marketing a partir do perfil do produto (SPEC §5.5, ADR 0013). O perfil vem do
//! registro e pode ter sido editado; a resposta do provedor é entrada não confiável.

use herald_ai::openai::ChatRequest;
use serde::{Deserialize, Serialize};

use crate::profile::{ProductProfile, ProfileError};
use crate::prompt::{Error, GenerateError, DELIMITER_BYTES};
use crate::provider::ProviderConfig;

/// Idioma dos textos pedidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Language {
    #[serde(rename = "pt-BR")]
    PtBr,
    #[serde(rename = "en")]
    En,
}

/// Estilo dos textos pedidos (SPEC §5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Technical,
    Benefit,
    Problem,
    DirectResponse,
    Educational,
    Minimalist,
}

/// O pacote de textos devolvido pela IA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketingPack {
    pub headlines: Vec<String>,
    pub subheadlines: Vec<String>,
    pub short_descriptions: Vec<String>,
    pub long_descriptions: Vec<String>,
    pub ads: Vec<String>,
    pub captions: Vec<String>,
    pub calls_to_action: Vec<String>,
    pub features: Vec<String>,
    pub slogans: Vec<String>,
}

/// Monta o pedido de textos com o delimitador de `random`.
///
/// # Errors
/// Perfil sem afirmação confirmada, com segredo, ou falha ao montar o pedido.
pub fn build_marketing_request_with<F>(
    _profile: &ProductProfile,
    _provider: &ProviderConfig,
    _language: Language,
    _style: Style,
    _random: F,
) -> Result<ChatRequest, Error>
where
    F: FnMut() -> Result<[u8; DELIMITER_BYTES], Error>,
{
    Err(Error::Encode)
}

/// Lê o pacote devolvido pela IA.
///
/// # Errors
/// `ProfileError` fora da forma exata ou dos limites.
pub fn parse_marketing(_content: &str) -> Result<MarketingPack, ProfileError> {
    Err(ProfileError)
}

/// Pede os textos ao provedor e devolve o pacote validado. Não grava nada.
///
/// # Errors
/// Configuração inválida, perfil recusado, erro do provedor ou resposta fora do formato.
pub async fn complete_marketing(
    _config: &ProviderConfig,
    _profile: &ProductProfile,
    _api_key: Option<&str>,
    _language: Language,
    _style: Style,
) -> Result<MarketingPack, GenerateError> {
    Err(GenerateError::InvalidMarketing)
}

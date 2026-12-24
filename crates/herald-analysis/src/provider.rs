//! Configuração validada do provedor de análise (ADR 0010, fatia 4c).
//!
//! A chave de API não mora aqui: ela fica no chaveiro do sistema ou na memória da sessão (ADR 0005,
//! T9). O nome do provedor é o usuário da entrada no chaveiro (`herald-ai::keyring`), por isso os
//! dois provedores iniciais (P-03) são um enum fechado.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Maior modelo aceito, em bytes. Hipótese de folga (nomes reais são bem menores).
pub const MAX_MODEL_BYTES: usize = 256;
/// Maior URL base aceita, em bytes. Hipótese; o `reqwest::Url` já valida a forma.
pub const MAX_BASE_URL_BYTES: usize = 2048;

/// Provedores iniciais (P-03): o nome vai ao chaveiro e ao JSON guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Openai,
    Ollama,
}

impl ProviderKind {
    /// Identificador estável, também a chave do provedor no chaveiro.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Openai => "openai",
            Self::Ollama => "ollama",
        }
    }
}

/// Configuração que a tela manda e que o registro guarda. Sem chave nem segredo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderConfig {
    pub provider: ProviderKind,
    pub base_url: String,
    pub model: String,
}

/// Erros fixos da configuração do provedor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderError {
    /// O JSON guardado ou a combinação de campos não é válido.
    InvalidConfig,
    /// O modelo está vazio, só tem espaços ou passa de `MAX_MODEL_BYTES`.
    EmptyOrLongModel,
    /// A URL base não passa na validação de forma do cliente.
    Endpoint,
    /// `http://` para host que não é loopback (`localhost`, `127.0.0.0/8`, `::1`).
    Insecure,
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig => {
                f.write_str("provedor inválido: confira o nome, o endereço e o modelo")
            }
            Self::EmptyOrLongModel => f.write_str("o modelo precisa ter de 1 a 256 caracteres"),
            Self::Endpoint => f.write_str("o endereço do provedor não é aceito"),
            Self::Insecure => {
                f.write_str("o provedor remoto precisa de https; http só é aceito em localhost")
            }
        }
    }
}

impl std::error::Error for ProviderError {}

impl ProviderConfig {
    /// Conta da chave no chaveiro: provedor + origem (`esquema://host[:porta]`) da URL base. Trocar
    /// o host/porta/esquema muda a conta e a chave guardada deixa de ser enviada ao destino novo.
    ///
    /// # Errors
    /// `Endpoint` ou `Insecure` se a URL base não passar na validação do cliente.
    pub fn key_account(&self) -> Result<String, ProviderError> {
        if self.base_url.len() > MAX_BASE_URL_BYTES {
            return Err(ProviderError::Endpoint);
        }
        let origin =
            herald_ai::openai::endpoint_origin(&self.base_url).map_err(|error| match error {
                herald_ai::openai::Error::Insecure => ProviderError::Insecure,
                _ => ProviderError::Endpoint,
            })?;
        Ok(format!("{}@{origin}", self.provider.as_str()))
    }
}

/// Valida modelo, tamanho da URL e a regra de `http` do cliente (`herald-ai`).
///
/// # Errors
/// `EmptyOrLongModel`, `Endpoint` ou `Insecure`.
pub fn validate_provider(config: &ProviderConfig) -> Result<(), ProviderError> {
    if config.model.trim().is_empty() || config.model.len() > MAX_MODEL_BYTES {
        return Err(ProviderError::EmptyOrLongModel);
    }
    config.key_account().map(|_| ())
}

/// Valida e serializa a configuração para o registro.
///
/// # Errors
/// O erro de validação (`InvalidConfig` se a serialização falhar, o que não ocorre com este tipo).
pub fn provider_to_bytes(config: &ProviderConfig) -> Result<Vec<u8>, ProviderError> {
    validate_provider(config)?;
    serde_json::to_vec(config).map_err(|_| ProviderError::InvalidConfig)
}

/// Lê e valida a configuração guardada no registro.
///
/// # Errors
/// `InvalidConfig` se o JSON não tem a forma exata; caso contrário, o erro de validação.
pub fn provider_from_bytes(bytes: &[u8]) -> Result<ProviderConfig, ProviderError> {
    let config: ProviderConfig =
        serde_json::from_slice(bytes).map_err(|_| ProviderError::InvalidConfig)?;
    validate_provider(&config)?;
    Ok(config)
}

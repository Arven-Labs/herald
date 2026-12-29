//! Análise do repositório para o perfil do produto (ADR 0010, fatia 4c).
//!
//! É a lógica de negócio que fica entre o núcleo (o que pode sair de uma pasta, `herald-core`) e o
//! provedor (`herald-ai`): o esquema do perfil do produto (SPEC §5.2), o pedido com delimitador
//! aleatório (ADR 0005, T1), a validação da resposta da IA e a configuração validada do provedor.
//! Não conhece Tauri, SQLite nem keyring: a casca compõe esta crate com `herald-store` e o
//! chaveiro. O conteúdo do repositório e a resposta do provedor são entrada não confiável.
//! `marketing` pede textos a partir do perfil já revisado (ADR 0013) e `export` os grava numa pasta
//! escolhida (ADR 0014), a única escrita em disco desta crate.

pub mod export;
pub mod marketing;
pub mod profile;
pub mod prompt;
pub mod provider;

pub use export::{export_campaign, CampaignInfo, ExportError, ShareableProfile};
pub use marketing::{
    build_marketing_request_with, complete_marketing, parse_marketing, Language, MarketingPack,
    Style,
};
pub use profile::{
    parse_reply, parse_section, profile_from_bytes, profile_from_value, profile_to_bytes,
    validate_profile, Basis, ProductProfile, ProfileError, Section, Statement, MAX_PROFILE_BYTES,
};
pub use prompt::{
    build_request, build_request_with, build_section_request_with, complete_profile,
    complete_section, preview, Error, GenerateError, Preview, PreviewFile,
};
pub use provider::{
    provider_from_bytes, provider_to_bytes, validate_provider, ProviderConfig, ProviderError,
    ProviderKind, MAX_BASE_URL_BYTES, MAX_MODEL_BYTES,
};

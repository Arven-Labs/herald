//! Esquema do perfil do produto (SPEC §5.2, ADR 0010) e validação da resposta da IA.
//!
//! Cada afirmação do perfil leva sua origem (`basis`): confirmada pelo conteúdo do repositório,
//! inferida dele ou suposição/sugestão. O JSON da IA é entrada não confiável (ADR 0005, T3):
//! campos extras, faltando, vazios ou fora do enum são recusados antes de qualquer gravação. O
//! tamanho total é limitado como o corpo de resposta do provedor (`MAX_PROFILE_BYTES`).

use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Teto de tamanho do perfil em bytes. Igual ao teto padrão da resposta do provedor (ADR 0009).
pub const MAX_PROFILE_BYTES: usize = herald_ai::openai::DEFAULT_MAX_RESPONSE_BYTES as usize;

/// De onde veio a afirmação (SPEC §5.2: nunca apresentar inferida como implementada).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Basis {
    /// O conteúdo do repositório afirma isso explicitamente.
    Confirmed,
    /// Dá para deduzir do conteúdo, sem estar afirmado.
    Inferred,
    /// Sugestão ou hipótese.
    Assumption,
}

/// Uma afirmação do perfil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Statement {
    pub text: String,
    pub basis: Basis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub product_name: Statement,
    pub short_description: Statement,
    pub detailed_description: Statement,
    pub product_category: Statement,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProblemAndSolution {
    pub main_problem: Statement,
    pub proposed_solution: Statement,
    pub main_use_cases: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Features {
    pub main_features: Vec<Statement>,
    pub secondary_features: Vec<Statement>,
    pub most_marketable_features: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audience {
    pub target_audience: Statement,
    pub customer_profiles: Vec<Statement>,
    pub user_pain_points: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Positioning {
    pub differentiators: Vec<Statement>,
    pub evidenced_advantages: Vec<Statement>,
    pub suggested_positioning: Statement,
    pub marketing_angles: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketingRecommendations {
    pub advertising_approaches: Vec<Statement>,
    pub content_themes: Vec<Statement>,
    pub features_to_promote_first: Vec<Statement>,
}

/// Uma das seis seções do perfil, pedida sozinha na regeneração (fatia 4d-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Identity,
    ProblemAndSolution,
    Features,
    Audience,
    Positioning,
    #[serde(rename = "marketing")]
    MarketingRecommendations,
}

impl Section {
    /// As seis, na ordem do perfil.
    pub const ALL: [Self; 6] = [
        Self::Identity,
        Self::ProblemAndSolution,
        Self::Features,
        Self::Audience,
        Self::Positioning,
        Self::MarketingRecommendations,
    ];

    /// A chave da seção no JSON do perfil.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::ProblemAndSolution => "problem_and_solution",
            Self::Features => "features",
            Self::Audience => "audience",
            Self::Positioning => "positioning",
            Self::MarketingRecommendations => "marketing_recommendations",
        }
    }
}

/// O perfil do produto editável. As chaves são as do JSON, em `snake_case`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductProfile {
    pub identity: Identity,
    pub problem_and_solution: ProblemAndSolution,
    pub features: Features,
    pub audience: Audience,
    pub positioning: Positioning,
    pub marketing_recommendations: MarketingRecommendations,
}

/// Erro fixo de forma do perfil (resposta da IA ou perfil editado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileError;

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("o perfil do produto não está no formato esperado")
    }
}

impl std::error::Error for ProfileError {}

fn statement_ok(statement: &Statement) -> bool {
    !statement.text.trim().is_empty() && !statement.text.contains('\0')
}

fn statements_ok(statements: &[Statement]) -> bool {
    statements.iter().all(statement_ok)
}

impl Identity {
    fn is_valid(&self) -> bool {
        statement_ok(&self.product_name)
            && statement_ok(&self.short_description)
            && statement_ok(&self.detailed_description)
            && statement_ok(&self.product_category)
    }
}

impl ProblemAndSolution {
    fn is_valid(&self) -> bool {
        statement_ok(&self.main_problem)
            && statement_ok(&self.proposed_solution)
            && statements_ok(&self.main_use_cases)
    }
}

impl Features {
    fn is_valid(&self) -> bool {
        statements_ok(&self.main_features)
            && statements_ok(&self.secondary_features)
            && statements_ok(&self.most_marketable_features)
    }
}

impl Audience {
    fn is_valid(&self) -> bool {
        statement_ok(&self.target_audience)
            && statements_ok(&self.customer_profiles)
            && statements_ok(&self.user_pain_points)
    }
}

impl Positioning {
    fn is_valid(&self) -> bool {
        statements_ok(&self.differentiators)
            && statements_ok(&self.evidenced_advantages)
            && statement_ok(&self.suggested_positioning)
            && statements_ok(&self.marketing_angles)
    }
}

impl MarketingRecommendations {
    fn is_valid(&self) -> bool {
        statements_ok(&self.advertising_approaches)
            && statements_ok(&self.content_themes)
            && statements_ok(&self.features_to_promote_first)
    }
}

impl ProductProfile {
    /// Regras semânticas que o `serde` não vê: nenhuma afirmação vazia ou com NUL.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.identity.is_valid()
            && self.problem_and_solution.is_valid()
            && self.features.is_valid()
            && self.audience.is_valid()
            && self.positioning.is_valid()
            && self.marketing_recommendations.is_valid()
    }
}

/// Valida a semântica de um perfil já montado.
///
/// # Errors
/// `ProfileError` se alguma afirmação estiver vazia ou contiver NUL.
pub fn validate_profile(profile: &ProductProfile) -> Result<(), ProfileError> {
    if profile.is_valid() {
        Ok(())
    } else {
        Err(ProfileError)
    }
}

/// Lê o conteúdo devolvido pela IA (`choices[0].message.content`), que precisa ser um objeto JSON
/// com a forma exata do perfil.
///
/// # Errors
/// `ProfileError` para JSON quebrado, campo faltando/extra, `basis` desconhecido, texto vazio ou
/// acima de `MAX_PROFILE_BYTES`.
pub fn parse_reply(content: &str) -> Result<ProductProfile, ProfileError> {
    if content.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError);
    }
    let profile: ProductProfile = serde_json::from_str(content).map_err(|_| ProfileError)?;
    validate_profile(&profile)?;
    Ok(profile)
}

/// Lê o objeto de UMA seção devolvido pela IA e o devolve validado.
///
/// # Errors
/// `ProfileError` fora da forma exata da seção.
pub fn parse_section(section: Section, content: &str) -> Result<Value, ProfileError> {
    if content.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError);
    }
    match section {
        Section::Identity => checked(content, Identity::is_valid),
        Section::ProblemAndSolution => checked(content, ProblemAndSolution::is_valid),
        Section::Features => checked(content, Features::is_valid),
        Section::Audience => checked(content, Audience::is_valid),
        Section::Positioning => checked(content, Positioning::is_valid),
        Section::MarketingRecommendations => checked(content, MarketingRecommendations::is_valid),
    }
}

fn checked<T>(content: &str, is_valid: fn(&T) -> bool) -> Result<Value, ProfileError>
where
    T: DeserializeOwned + Serialize,
{
    let section: T = serde_json::from_str(content).map_err(|_| ProfileError)?;
    if !is_valid(&section) {
        return Err(ProfileError);
    }
    serde_json::to_value(&section).map_err(|_| ProfileError)
}

/// Valida e serializa o perfil para o registro.
///
/// # Errors
/// `ProfileError` se o perfil for inválido ou a serialização passar de `MAX_PROFILE_BYTES`.
pub fn profile_to_bytes(profile: &ProductProfile) -> Result<Vec<u8>, ProfileError> {
    validate_profile(profile)?;
    let bytes = serde_json::to_vec(profile).map_err(|_| ProfileError)?;
    if bytes.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError);
    }
    Ok(bytes)
}

/// Lê um perfil do registro.
///
/// # Errors
/// `ProfileError` se o conteúdo guardado não for um perfil válido.
pub fn profile_from_bytes(bytes: &[u8]) -> Result<ProductProfile, ProfileError> {
    if bytes.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError);
    }
    let profile: ProductProfile = serde_json::from_slice(bytes).map_err(|_| ProfileError)?;
    validate_profile(&profile)?;
    Ok(profile)
}

/// Para o teto de [`profile_from_value`] sem alocar uma cópia do JSON: conta bytes escritos e
/// falha assim que passa do limite.
struct LimitedWriter {
    count: usize,
    max: usize,
}

impl std::io::Write for LimitedWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.count = self.count.saturating_add(buf.len());
        if self.count > self.max {
            return Err(std::io::Error::other("perfil acima do teto"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn value_within_limit(value: &Value) -> bool {
    let mut writer = LimitedWriter {
        count: 0,
        max: MAX_PROFILE_BYTES,
    };
    serde_json::to_writer(&mut writer, value).is_ok()
}

/// Valida um perfil recebido como JSON genérico da tela.
///
/// # Errors
/// `ProfileError` se o tamanho passar de `MAX_PROFILE_BYTES` ou a forma/semântica não forem as do
/// perfil.
pub fn profile_from_value(value: Value) -> Result<ProductProfile, ProfileError> {
    if !value_within_limit(&value) {
        return Err(ProfileError);
    }
    let profile: ProductProfile = serde_json::from_value(value).map_err(|_| ProfileError)?;
    validate_profile(&profile)?;
    Ok(profile)
}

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

/// Erro de validação do perfil: forma/tamanho genérico ou afirmação inválida com o campo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    /// Forma, tamanho ou JSON fora do esperado, sem um campo específico.
    Format,
    /// A afirmação em `<campo>` está vazia (só whitespace Unicode).
    Empty(String),
    /// A afirmação em `<campo>` contém NUL.
    InvalidChar(String),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format => f.write_str("o perfil do produto não está no formato esperado"),
            Self::Empty(field) => write!(f, "perfil inválido ({field}): texto vazio"),
            Self::InvalidChar(field) => {
                write!(f, "perfil inválido ({field}): contém caractere inválido")
            }
        }
    }
}

impl std::error::Error for ProfileError {}

enum TextProblem {
    Empty,
    Nul,
}

impl TextProblem {
    fn into_error(self, field: String) -> ProfileError {
        match self {
            Self::Empty => ProfileError::Empty(field),
            Self::Nul => ProfileError::InvalidChar(field),
        }
    }
}

fn text_problem(statement: &Statement) -> Option<TextProblem> {
    if statement.text.trim().is_empty() {
        Some(TextProblem::Empty)
    } else if statement.text.contains('\0') {
        Some(TextProblem::Nul)
    } else {
        None
    }
}

fn check_field(statement: &Statement, prefix: &str, field: &str) -> Result<(), ProfileError> {
    match text_problem(statement) {
        Some(problem) => Err(problem.into_error(format!("{prefix}.{field}"))),
        None => Ok(()),
    }
}

fn check_list(statements: &[Statement], prefix: &str, field: &str) -> Result<(), ProfileError> {
    for (index, statement) in statements.iter().enumerate() {
        if let Some(problem) = text_problem(statement) {
            let _ = index;
            return Err(problem.into_error(format!("{prefix}.{field}[0]")));
        }
    }
    Ok(())
}

impl Identity {
    fn validate(&self, prefix: &str) -> Result<(), ProfileError> {
        check_field(&self.product_name, prefix, "product_name")?;
        check_field(&self.short_description, prefix, "short_description")?;
        check_field(&self.detailed_description, prefix, "detailed_description")?;
        check_field(&self.product_category, prefix, "product_category")
    }
}

impl ProblemAndSolution {
    fn validate(&self, prefix: &str) -> Result<(), ProfileError> {
        check_field(&self.main_problem, prefix, "main_problem")?;
        check_field(&self.proposed_solution, prefix, "proposed_solution")?;
        check_list(&self.main_use_cases, prefix, "main_use_cases")
    }
}

impl Features {
    fn validate(&self, prefix: &str) -> Result<(), ProfileError> {
        check_list(&self.main_features, prefix, "main_features")?;
        check_list(&self.secondary_features, prefix, "secondary_features")?;
        check_list(
            &self.most_marketable_features,
            prefix,
            "most_marketable_features",
        )
    }
}

impl Audience {
    fn validate(&self, prefix: &str) -> Result<(), ProfileError> {
        check_field(&self.target_audience, prefix, "target_audience")?;
        check_list(&self.customer_profiles, prefix, "customer_profiles")?;
        check_list(&self.user_pain_points, prefix, "user_pain_points")
    }
}

impl Positioning {
    fn validate(&self, prefix: &str) -> Result<(), ProfileError> {
        check_list(&self.differentiators, prefix, "differentiators")?;
        check_list(&self.evidenced_advantages, prefix, "evidenced_advantages")?;
        check_field(&self.suggested_positioning, prefix, "suggested_positioning")?;
        check_list(&self.marketing_angles, prefix, "marketing_angles")
    }
}

impl MarketingRecommendations {
    fn validate(&self, prefix: &str) -> Result<(), ProfileError> {
        check_list(
            &self.advertising_approaches,
            prefix,
            "advertising_approaches",
        )?;
        check_list(&self.content_themes, prefix, "content_themes")?;
        check_list(
            &self.features_to_promote_first,
            prefix,
            "features_to_promote_first",
        )
    }
}

impl ProductProfile {
    /// Regras semânticas que o `serde` não vê: nenhuma afirmação vazia ou com NUL.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    fn validate(&self) -> Result<(), ProfileError> {
        self.identity.validate("identity")?;
        self.problem_and_solution.validate("problem_and_solution")?;
        self.features.validate("features")?;
        self.audience.validate("audience")?;
        self.positioning.validate("positioning")?;
        self.marketing_recommendations
            .validate("marketing_recommendations")
    }
}

/// Valida a semântica de um perfil já montado.
///
/// # Errors
/// `ProfileError` se alguma afirmação estiver vazia ou contiver NUL, com o campo que falhou.
pub fn validate_profile(profile: &ProductProfile) -> Result<(), ProfileError> {
    profile.validate()
}

/// Lê o conteúdo devolvido pela IA (`choices[0].message.content`), que precisa ser um objeto JSON
/// com a forma exata do perfil.
///
/// # Errors
/// `ProfileError` para JSON quebrado, campo faltando/extra, `basis` desconhecido, texto vazio ou
/// acima de `MAX_PROFILE_BYTES`.
pub fn parse_reply(content: &str) -> Result<ProductProfile, ProfileError> {
    if content.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError::Format);
    }
    let profile: ProductProfile =
        serde_json::from_str(content).map_err(|_| ProfileError::Format)?;
    validate_profile(&profile)?;
    Ok(profile)
}

/// Lê o objeto de UMA seção devolvido pela IA e o devolve validado.
///
/// # Errors
/// `ProfileError` fora da forma exata da seção.
pub fn parse_section(section: Section, content: &str) -> Result<Value, ProfileError> {
    if content.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError::Format);
    }
    match section {
        Section::Identity => checked(content, section, Identity::validate),
        Section::ProblemAndSolution => checked(content, section, ProblemAndSolution::validate),
        Section::Features => checked(content, section, Features::validate),
        Section::Audience => checked(content, section, Audience::validate),
        Section::Positioning => checked(content, section, Positioning::validate),
        Section::MarketingRecommendations => {
            checked(content, section, MarketingRecommendations::validate)
        }
    }
}

fn checked<T>(
    content: &str,
    section: Section,
    validate: fn(&T, &str) -> Result<(), ProfileError>,
) -> Result<Value, ProfileError>
where
    T: DeserializeOwned + Serialize,
{
    let parsed: T = serde_json::from_str(content).map_err(|_| ProfileError::Format)?;
    validate(&parsed, section.key())?;
    serde_json::to_value(&parsed).map_err(|_| ProfileError::Format)
}

/// Valida e serializa o perfil para o registro.
///
/// # Errors
/// `ProfileError` se o perfil for inválido ou a serialização passar de `MAX_PROFILE_BYTES`.
pub fn profile_to_bytes(profile: &ProductProfile) -> Result<Vec<u8>, ProfileError> {
    validate_profile(profile)?;
    let bytes = serde_json::to_vec(profile).map_err(|_| ProfileError::Format)?;
    if bytes.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError::Format);
    }
    Ok(bytes)
}

/// Lê um perfil do registro.
///
/// # Errors
/// `ProfileError` se o conteúdo guardado não for um perfil válido.
pub fn profile_from_bytes(bytes: &[u8]) -> Result<ProductProfile, ProfileError> {
    if bytes.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError::Format);
    }
    let profile: ProductProfile =
        serde_json::from_slice(bytes).map_err(|_| ProfileError::Format)?;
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
        return Err(ProfileError::Format);
    }
    let profile: ProductProfile =
        serde_json::from_value(value).map_err(|_| ProfileError::Format)?;
    validate_profile(&profile)?;
    Ok(profile)
}

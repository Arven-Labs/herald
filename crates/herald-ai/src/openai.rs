//! Cliente de chat da API compatível com OpenAI (ADR 0009, fatia 4b).
//!
//! O cliente é uma função de borda: valida a URL base uma vez (só `http`/`https`, sem
//! `usuário:senha`, query ou fragmento; `http` só em loopback, host remoto exige `https`), monta o
//! `POST <base>/chat/completions` com o modelo e as mensagens, e devolve o conteúdo da primeira
//! escolha e o `usage`, quando o provedor o manda. Redirecionamento não é seguido (`3xx` vira
//! `Error::Redirect`); o corpo é lido em pedaços e limitado a `max_response_bytes` pelo que de fato
//! chega, não pelo `Content-Length`. Nenhum erro carrega causa interna, corpo da resposta, URL ou
//! chave, e o `Debug` de mensagens e respostas redige o conteúdo.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Timeout padrão para abrir a conexão. Hipótese (não medido com provedor real).
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Timeout padrão da requisição inteira (inclusive leitura do corpo). Hipótese.
pub const DEFAULT_TOTAL_TIMEOUT: Duration = Duration::from_secs(120);
/// Teto padrão de bytes do corpo da resposta. Hipótese.
pub const DEFAULT_MAX_RESPONSE_BYTES: u64 = 1024 * 1024;
/// Teto superior de cada timeout configurável.
pub const CAP_TIMEOUT: Duration = Duration::from_secs(600);
/// Teto superior do teto de resposta.
pub const CAP_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;

const REDACTED: &str = "<redigido>";
/// Texto fixo de [`Error::Insecure`]; o mesmo usado pela análise (`ProviderError::Insecure`).
pub const INSECURE_ENDPOINT_TEXT: &str =
    "o provedor remoto precisa de https; http só é aceito em localhost";

/// Valores de entrada dos limites, sem validação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitsSpec {
    /// Tempo para abrir a conexão TCP/TLS.
    pub connect_timeout: Duration,
    /// Tempo da requisição inteira, até o último byte do corpo.
    pub total_timeout: Duration,
    /// Maior corpo de resposta aceito, em bytes.
    pub max_response_bytes: u64,
}

impl Default for LimitsSpec {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            total_timeout: DEFAULT_TOTAL_TIMEOUT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        }
    }
}

/// Limite fora da faixa permitida, com o nome do campo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitsError {
    /// O campo é zero.
    Zero(&'static str),
    /// O campo passa do teto superior (`CAP_TIMEOUT` ou `CAP_RESPONSE_BYTES`).
    TooLarge(&'static str),
}

impl fmt::Display for LimitsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zero(field) => write!(f, "o limite `{field}` não pode ser zero"),
            Self::TooLarge(field) => write!(f, "o limite `{field}` passa do teto"),
        }
    }
}

impl std::error::Error for LimitsError {}

fn check_timeout(field: &'static str, value: Duration) -> Result<(), LimitsError> {
    if value.is_zero() {
        return Err(LimitsError::Zero(field));
    }
    if value > CAP_TIMEOUT {
        return Err(LimitsError::TooLarge(field));
    }
    Ok(())
}

/// Limites validados e copiados (mudar o `LimitsSpec` depois não muda o cliente).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    connect_timeout: Duration,
    total_timeout: Duration,
    max_response_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            total_timeout: DEFAULT_TOTAL_TIMEOUT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        }
    }
}

impl Limits {
    /// Valida e copia cada campo (entre `1 ns` e `CAP_TIMEOUT`, e `1..=CAP_RESPONSE_BYTES`).
    ///
    /// # Errors
    /// `Zero` ou `TooLarge`, com o nome do primeiro campo fora da faixa.
    pub fn new(spec: LimitsSpec) -> Result<Self, LimitsError> {
        check_timeout("connect_timeout", spec.connect_timeout)?;
        check_timeout("total_timeout", spec.total_timeout)?;
        if spec.max_response_bytes == 0 {
            return Err(LimitsError::Zero("max_response_bytes"));
        }
        if spec.max_response_bytes > CAP_RESPONSE_BYTES {
            return Err(LimitsError::TooLarge("max_response_bytes"));
        }
        Ok(Self {
            connect_timeout: spec.connect_timeout,
            total_timeout: spec.total_timeout,
            max_response_bytes: spec.max_response_bytes,
        })
    }

    /// Conexão TCP/TLS.
    #[must_use]
    pub fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// Requisição inteira.
    #[must_use]
    pub fn total_timeout(&self) -> Duration {
        self.total_timeout
    }

    /// Maior corpo de resposta, em bytes.
    #[must_use]
    pub fn max_response_bytes(&self) -> u64 {
        self.max_response_bytes
    }
}

/// Erros do cliente. Texto fixo; nunca carrega causa interna, corpo, URL ou chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// A URL base não é `http`/`https` válida, ou tem usuário, senha, query ou fragmento.
    Endpoint,
    /// `http://` para host que não é loopback (`localhost`, `127.0.0.0/8`, `::1`).
    Insecure,
    /// Não foi possível preparar o cliente HTTP.
    Client,
    /// A chave de API tem caractere inválido para o cabeçalho `Authorization`.
    InvalidKey,
    /// Falha de conexão, DNS ou leitura da rede.
    Transport,
    /// O tempo total (ou de conexão) estourou.
    Timeout,
    /// O provedor respondeu um redirecionamento, que não é seguido.
    Redirect,
    /// O provedor respondeu 401 ou 403.
    Unauthorized,
    /// O provedor respondeu 429.
    RateLimited,
    /// Outro status que não é 2xx.
    Status(u16),
    /// O corpo da resposta passou de `max_response_bytes`.
    TooLarge,
    /// O corpo não é um chat completion válido.
    Malformed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Endpoint => f.write_str("o endereço do provedor não é aceito"),
            Self::Insecure => f.write_str(INSECURE_ENDPOINT_TEXT),
            Self::Client => f.write_str("não foi possível preparar o cliente HTTP"),
            Self::InvalidKey => f.write_str("a chave de API contém caracteres inválidos"),
            Self::Transport => f.write_str("não foi possível falar com o provedor"),
            Self::Timeout => f.write_str("o provedor não respondeu a tempo"),
            Self::Redirect => {
                f.write_str("o provedor respondeu um redirecionamento, que não é seguido")
            }
            Self::Unauthorized => f.write_str("o provedor recusou a autenticação ou a permissão"),
            Self::RateLimited => {
                f.write_str("o provedor limitou as requisições; tente de novo depois")
            }
            Self::Status(status) => write!(f, "o provedor respondeu com erro HTTP {status}"),
            Self::TooLarge => f.write_str("a resposta do provedor passou do teto de bytes"),
            Self::Malformed => {
                f.write_str("a resposta do provedor não é uma resposta de chat válida")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Papel da mensagem no chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

/// Uma mensagem do chat. O `Debug` redige o conteúdo (texto do repositório ou da IA).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Message")
            .field("role", &self.role)
            .field("content", &REDACTED)
            .finish()
    }
}

/// Pedido de chat. `response_format` vai no JSON só quando presente (ex.: `json_object`).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<serde_json::Value>,
}

impl fmt::Debug for ChatRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatRequest")
            .field("model", &self.model)
            .field("messages", &self.messages)
            .field(
                "response_format",
                &self.response_format.as_ref().map(|_| REDACTED),
            )
            .finish()
    }
}

/// Uso de tokens informado pelo provedor, quando presente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub prompt_tokens: Option<u64>,
    #[serde(default)]
    pub completion_tokens: Option<u64>,
    #[serde(default)]
    pub total_tokens: Option<u64>,
}

/// Resposta do chat: o conteúdo da primeira escolha e o uso, se o provedor o mandou.
#[derive(Clone, PartialEq, Eq)]
pub struct Reply {
    pub content: String,
    pub usage: Option<Usage>,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("content", &REDACTED)
            .field("usage", &self.usage)
            .finish()
    }
}

/// Cliente de um endpoint compatível com OpenAI. Segura a URL já com `/chat/completions`.
pub struct Client {
    endpoint: reqwest::Url,
    http: reqwest::Client,
    limits: Limits,
}

impl Client {
    /// Cliente com os limites padrão.
    ///
    /// # Errors
    /// `Endpoint` para URL base inválida; `Client` se o cliente HTTP não construir.
    pub fn new(base_url: &str) -> Result<Self, Error> {
        Self::with_limits(base_url, Limits::default())
    }

    /// Cliente com limites validados.
    ///
    /// # Errors
    /// `Endpoint` para URL base inválida; `Client` se o cliente HTTP não construir.
    pub fn with_limits(base_url: &str, limits: Limits) -> Result<Self, Error> {
        let endpoint = endpoint(base_url)?;
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(limits.connect_timeout())
            .timeout(limits.total_timeout())
            .build()
            .map_err(|_| Error::Client)?;
        Ok(Self {
            endpoint,
            http,
            limits,
        })
    }

    /// Envia `POST /chat/completions` e devolve a primeira escolha.
    ///
    /// A chave, quando presente, vai só no cabeçalho `Authorization: Bearer`; nunca no corpo,
    /// em log, em erro ou em `Debug`.
    ///
    /// # Errors
    /// `Endpoint`/`Client` da construção; `Transport`, `Timeout`, `Redirect`, `Unauthorized`,
    /// `RateLimited`, `Status`, `TooLarge`, `Malformed` ou `InvalidKey` da chamada.
    pub async fn complete(
        &self,
        request: &ChatRequest,
        api_key: Option<&str>,
    ) -> Result<Reply, Error> {
        let mut builder = self.http.post(self.endpoint.clone()).json(request);
        if let Some(key) = api_key {
            builder = builder.bearer_auth(key);
        }
        let response = builder
            .send()
            .await
            .map_err(|error| reqwest_error(&error))?;
        let status = response.status();
        if status.is_redirection() {
            return Err(Error::Redirect);
        }
        if matches!(status.as_u16(), 401 | 403) {
            return Err(Error::Unauthorized);
        }
        if status.as_u16() == 429 {
            return Err(Error::RateLimited);
        }
        if !status.is_success() {
            return Err(Error::Status(status.as_u16()));
        }
        let body = read_body(response, self.limits.max_response_bytes()).await?;
        parse_reply(&body)
    }
}

#[derive(Deserialize)]
struct RawReply {
    choices: Vec<RawChoice>,
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct RawChoice {
    message: RawMessage,
}

#[derive(Deserialize)]
struct RawMessage {
    #[serde(default)]
    content: Option<String>,
}

/// Lê o corpo em pedaços e recusa pelo que de fato chegou (o `Content-Length` pode mentir).
async fn read_body(mut response: reqwest::Response, max: u64) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    loop {
        let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| reqwest_error(&error))?
        else {
            return Ok(body);
        };
        let total = body.len() as u64 + chunk.len() as u64;
        if total > max {
            return Err(Error::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
}

fn parse_reply(body: &[u8]) -> Result<Reply, Error> {
    let raw: RawReply = serde_json::from_slice(body).map_err(|_| Error::Malformed)?;
    let choice = raw.choices.into_iter().next().ok_or(Error::Malformed)?;
    let content = choice.message.content.ok_or(Error::Malformed)?;
    Ok(Reply {
        content,
        usage: raw.usage,
    })
}

fn reqwest_error(error: &reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout
    } else if error.is_redirect() {
        Error::Redirect
    } else if error.is_builder() {
        Error::InvalidKey
    } else {
        Error::Transport
    }
}

/// Valida a URL base (só `http`/`https`, sem usuário, senha, query ou fragmento; `http` só em
/// loopback) e devolve a URL sem o sufixo do endpoint.
fn checked_base_url(base_url: &str) -> Result<reqwest::Url, Error> {
    let url = reqwest::Url::parse(base_url).map_err(|_| Error::Endpoint)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Endpoint);
    }
    // P-16 (4), decisão do dono em 2026-12-24 (fatia 4c): http só no loopback; host remoto
    // precisa de https, porque a chave e o conteúdo do repositório iriam em claro.
    if url.scheme() == "http" && !url.host_str().is_some_and(is_loopback_host) {
        return Err(Error::Insecure);
    }
    Ok(url)
}

/// Origem da URL base validada: `<esquema>://<host>[:<porta>]`, sem caminho. É a identidade do
/// destino que a chave do provedor pode alcançar (o chaveiro indexa por provedor + esta origem).
///
/// # Errors
/// As mesmas de [`Client::new`] (`Endpoint` ou `Insecure`).
pub fn endpoint_origin(base_url: &str) -> Result<String, Error> {
    let url = checked_base_url(base_url)?;
    let host = url.host_str().ok_or(Error::Endpoint)?;
    Ok(match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    })
}

/// Monta `<base>/chat/completions`; valida o que a URL base pode ter (ADR 0009).
fn endpoint(base_url: &str) -> Result<reqwest::Url, Error> {
    let mut url = checked_base_url(base_url)?;
    url.path_segments_mut()
        .map_err(|_| Error::Endpoint)?
        .pop_if_empty()
        .push("chat")
        .push("completions");
    Ok(url)
}

/// `localhost` ou um IP de loopback (`127.0.0.0/8`, `::1`). `host_str` de IPv6 vem entre colchetes.
fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let host = host
        .strip_prefix('[')
        .and_then(|resto| resto.strip_suffix(']'))
        .unwrap_or(host);
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

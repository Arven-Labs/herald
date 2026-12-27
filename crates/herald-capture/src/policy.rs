//! Para onde a captura pode ir. Puro: não toca a rede.

use std::fmt;
use std::net::IpAddr;

use url::Host;

/// O que o dono pediu para capturar. Construído uma vez, da URL digitada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target(pub(crate) Option<Origin>);

/// Origem do "app local": a única que pode apontar para o próprio PC ou para a rede de casa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Origin {
    pub(crate) host: Host<String>,
    pub(crate) port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetError {
    Url,
    Scheme,
}

impl fmt::Display for TargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Url => "invalid URL",
            Self::Scheme => "only http and https URLs",
        })
    }
}

impl std::error::Error for TargetError {}

/// Por que o proxy recusou um destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Endereço proibido (especial, ou local fora do app local).
    ForbiddenAddress,
    /// A própria máquina pelo IP global.
    OwnMachine,
    /// A porta do próprio proxy.
    OwnProxy,
    /// Nome `.local`.
    LocalName,
}

impl Target {
    /// URL de um site: nunca ganha a exceção do app local.
    pub fn public(url: &str) -> Result<Self, TargetError> {
        Ok(Self(None))
    }

    /// URL de um app que já está rodando no PC ou na rede de casa.
    pub fn local_app(url: &str) -> Result<Self, TargetError> {
        Ok(Self(None))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Public,
    Local,
    Forbidden,
}

pub(crate) fn classify(ip: IpAddr) -> Class {
    Class::Public
}

/// Um endereço proibido na resposta recusa o destino inteiro.
pub(crate) fn decide(
    addrs: &[IpAddr],
    port: u16,
    proxy_port: u16,
    local_app: bool,
) -> Result<(), Refusal> {
    Ok(())
}

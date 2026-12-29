//! Para onde a captura pode ir. Puro: não toca a rede.
//!
//! As faixas vêm dos registros IANA "Special-Purpose Address" (IPv4 e IPv6), lidos em 2026-12-27.
//! Onde o registro diz que um pedaço de uma faixa recusada é alcançável (`192.0.0.9`,
//! `2001:20::/28`), ele segue recusado. As faixas que são alcançáveis por inteiro (AS112, AMT)
//! são tratadas como públicas.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

/// O que o dono pediu para capturar. Construído uma vez, da URL digitada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// A URL digitada, já validada.
    pub(crate) url: Url,
    /// Preenchido só no app local.
    pub(crate) local: Option<Origin>,
}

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
    /// Endereço proibido: ninguém alcança.
    ForbiddenAddress,
    /// Endereço local fora do app local.
    LocalAddress,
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
        let (url, _) = parse(url)?;
        Ok(Self { url, local: None })
    }

    /// URL de um app que já está rodando no PC ou na rede de casa.
    pub fn local_app(url: &str) -> Result<Self, TargetError> {
        let (url, origin) = parse(url)?;
        Ok(Self {
            url,
            local: Some(origin),
        })
    }

    /// `host:porta` do destino (a porta padrão do esquema quando omitida), sem caminho, query nem
    /// usuário: é o que a casca mostra no seletor de salvar.
    #[must_use]
    pub fn host_port(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        match self.url.port_or_known_default() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        }
    }
}

fn parse(text: &str) -> Result<(Url, Origin), TargetError> {
    let url = Url::parse(text).map_err(|_| TargetError::Url)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(TargetError::Scheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(TargetError::Url);
    }
    let (Some(host), Some(port)) = (url.host(), url.port_or_known_default()) else {
        return Err(TargetError::Url);
    };
    let origin = Origin {
        host: host.to_owned(),
        port,
    };
    Ok((url, origin))
}

/// O nome é `label` ou termina em `.label`, com ou sem o ponto final.
fn ends_in_label(host: &Host<String>, label: &str) -> bool {
    let Host::Domain(name) = host else {
        return false;
    };
    let name = name.strip_suffix('.').unwrap_or(name);
    name.rsplit('.').next() == Some(label)
}

/// `localhost` e `*.localhost` (RFC 6761): loopback, sem perguntar ao DNS.
pub(crate) fn is_localhost(host: &Host<String>) -> bool {
    ends_in_label(host, "localhost")
}

pub(crate) fn is_dot_local(host: &Host<String>) -> bool {
    ends_in_label(host, "local")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Public,
    /// Só o app local digitado alcança.
    Local,
    /// Ninguém alcança.
    Forbidden,
}

const LOCAL_V4: [([u8; 4], u32); 4] = [
    ([10, 0, 0, 0], 8),
    ([127, 0, 0, 0], 8),
    ([172, 16, 0, 0], 12),
    ([192, 168, 0, 0], 16),
];

const FORBIDDEN_V4: [([u8; 4], u32); 11] = [
    ([0, 0, 0, 0], 8),
    // Inclui o endereço de metadados da Alibaba (100.100.100.200).
    ([100, 64, 0, 0], 10),
    // Link-local, com o endereço de metadados de nuvem.
    ([169, 254, 0, 0], 16),
    ([192, 0, 0, 0], 24),
    ([192, 0, 2, 0], 24),
    ([192, 88, 99, 0], 24),
    ([198, 18, 0, 0], 15),
    ([198, 51, 100, 0], 24),
    ([203, 0, 113, 0], 24),
    ([224, 0, 0, 0], 4),
    ([240, 0, 0, 0], 4),
];

/// WireServer da Azure: fica numa faixa pública.
const AZURE: Ipv4Addr = Ipv4Addr::new(168, 63, 129, 16);

/// Metadados em IPv6 (AWS e Google), dentro de `fc00::/7`: sem isto o app local os alcançaria.
const METADATA_V6: [Ipv6Addr; 2] = [
    Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x254),
    Ipv6Addr::new(0xfd20, 0x00ce, 0, 0, 0, 0, 0, 0x254),
];

/// Faixas especiais dentro do unicast global `2000::/3`.
const SPECIAL_V6: [(u16, u16, u32); 4] = [
    (0x2001, 0, 23),
    (0x2001, 0x0db8, 32),
    (0x2002, 0, 16),
    (0x3fff, 0, 20),
];

fn in_v4(ip: Ipv4Addr, (base, length): ([u8; 4], u32)) -> bool {
    let mask = u32::MAX << (32 - length);
    u32::from(ip) & mask == u32::from(Ipv4Addr::from(base))
}

fn in_v6(ip: Ipv6Addr, (first, second, length): (u16, u16, u32)) -> bool {
    let mask = u128::MAX << (128 - length);
    let base = Ipv6Addr::new(first, second, 0, 0, 0, 0, 0, 0);
    u128::from(ip) & mask == u128::from(base)
}

pub(crate) fn classify(ip: IpAddr) -> Class {
    // IPv4 mapeado em IPv6 é julgado como IPv4.
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            if ip == AZURE || FORBIDDEN_V4.iter().any(|block| in_v4(ip, *block)) {
                Class::Forbidden
            } else if LOCAL_V4.iter().any(|block| in_v4(ip, *block)) {
                Class::Local
            } else {
                Class::Public
            }
        }
        IpAddr::V6(ip) => {
            let unique_local = ip.segments()[0] & 0xfe00 == 0xfc00;
            let global_unicast = ip.segments()[0] & 0xe000 == 0x2000;
            if METADATA_V6.contains(&ip) {
                Class::Forbidden
            } else if ip.is_loopback() || unique_local {
                Class::Local
            } else if !global_unicast || SPECIAL_V6.iter().any(|block| in_v6(ip, *block)) {
                Class::Forbidden
            } else {
                Class::Public
            }
        }
    }
}

/// Um endereço proibido na resposta recusa o destino inteiro.
pub(crate) fn decide(
    addrs: &[IpAddr],
    port: u16,
    proxy_port: u16,
    local_app: bool,
) -> Result<(), Refusal> {
    // Antes dos locais: com os dois na resposta, o motivo é o que ninguém alcança.
    if addrs.iter().any(|ip| classify(*ip) == Class::Forbidden) {
        return Err(Refusal::ForbiddenAddress);
    }
    // App local que responde também um IP público: o site de fora ganharia a exceção.
    let mixed = local_app
        && addrs.iter().any(|ip| classify(*ip) == Class::Public)
        && addrs.iter().any(|ip| classify(*ip) == Class::Local);
    if mixed {
        return Err(Refusal::ForbiddenAddress);
    }
    for ip in addrs {
        match classify(*ip) {
            Class::Public | Class::Forbidden => {}
            Class::Local if local_app && port != proxy_port => {}
            Class::Local if local_app => return Err(Refusal::OwnProxy),
            Class::Local => return Err(Refusal::LocalAddress),
        }
    }
    Ok(())
}

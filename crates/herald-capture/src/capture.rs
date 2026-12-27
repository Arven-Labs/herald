//! A ordem de uma captura, o prazo, o veredito do registro do proxy e a limpeza.

use std::path::PathBuf;
use std::time::Duration;

use crate::policy::Target;
use crate::proxy::{Entry, Limits, Net};

/// Um print feito pelo proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub png: Vec<u8>,
    /// Pedidos da página que o proxy barrou.
    pub blocked: u64,
}

/// Por que não há print. Sem texto: quem mostra escolhe as palavras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    NoBrowser,
    /// Política do sistema que controla proxy, WebRTC ou extensões, ou que não deu para ler.
    Policy(PathBuf),
    /// Flag fora da lista aceita, ausente, repetida ou com outro valor.
    Flag(String),
    /// Não deu para confirmar que o navegador usa o proxy.
    ProxyUnproven,
    /// O endereço digitado é local e o app local não foi pedido.
    LocalAddress,
    /// A página ou o endereço levam a um lugar barrado.
    Blocked,
    NotConnected,
    Certificate,
    NotLoaded,
    /// O navegador falhou ou o prazo estourou.
    Browser,
}

/// O resultado e, se o perfil temporário não pôde ser apagado, onde ele ficou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub result: Result<Capture, CaptureError>,
    pub leftover: Option<PathBuf>,
}

/// Um navegador conhecido e as pastas de política que ele lê.
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub(crate) executable: PathBuf,
    pub(crate) policies: PathBuf,
}

pub(crate) struct Config<N> {
    pub(crate) browsers: Vec<Candidate>,
    /// Onde os perfis temporários são criados.
    pub(crate) profiles: PathBuf,
    pub(crate) net: N,
    pub(crate) limits: Limits,
    pub(crate) deadline: Duration,
}

/// Captura a URL do alvo. Bloqueia: em código async, use `spawn_blocking`.
#[must_use]
pub fn capture(target: &Target) -> Report {
    Report {
        result: Err(CaptureError::Browser),
        leftover: None,
    }
}

pub(crate) fn capture_with<N: Net>(target: &Target, config: Config<N>) -> Report {
    Report {
        result: Err(CaptureError::Browser),
        leftover: None,
    }
}

/// O teste positivo passou: os dois pedidos de prova estão no registro.
pub(crate) fn proven(entries: &[Entry], name: &str, port: u16) -> bool {
    false
}

/// O print é da página? `entries` são as posteriores ao teste positivo.
pub(crate) fn verdict(
    target: &Target,
    final_url: &str,
    unreachable: Option<&str>,
    entries: &[Entry],
) -> Result<(), CaptureError> {
    Err(CaptureError::Browser)
}

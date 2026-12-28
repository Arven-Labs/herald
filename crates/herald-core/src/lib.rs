//! Núcleo do herald (ADR 0006, fatia 1: o que entra na listagem e como ela é escrita).
//!
//! É biblioteca e não conhece a CLI nem o Tauri: os dois são clientes dela (ADR 0004). Aqui mora a
//! fronteira de confiança nº 1 da ADR 0005: uma pasta de terceiros é lida **sem seguir link, sem
//! executar nada e sem confiar no nome**, e só o que a lista de permissão deixa passar chega à
//! listagem do prompt. O que aparece **para o usuário** (`render`) e como é escrito (`escape`)
//! também mora aqui, para os testes não dependerem de um processo.

#[cfg(not(unix))]
compile_error!(
    "herald-core só suporta Unix (ADR 0006: Linux; Windows e macOS são pendência P-08 f)"
);

pub mod allow;
mod campaign;
pub mod escape;
mod gitignore;
pub mod limits;
pub mod render;
pub mod scan;
pub mod secrets;

#[cfg(test)]
mod testutil;

pub use limits::{Limits, LimitsError, LimitsSpec};
pub use scan::{
    collect, Ceiling, Collected, Content, Decision, Entry, Reason, Scan, ScanError, Status,
};

/// Versão do núcleo, a mesma que a CLI imprime.
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_the_cargo_package_version() {
        assert_eq!(version(), "0.0.0");
    }
}

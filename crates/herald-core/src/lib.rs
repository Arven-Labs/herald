//! Núcleo do herald (ADR 0006, fatia 0: só o esqueleto; o scanner entra na fatia 1).
//!
//! É biblioteca e não conhece a CLI nem o Tauri: os dois são clientes dela (ADR 0004).

/// Versão do núcleo, a mesma que a CLI imprime.
#[must_use]
pub fn version() -> &'static str {
    return env!("CARGO_PKG_VERSION");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_the_cargo_package_version() {
        assert_eq!(version(), "0.0.0");
    }
}

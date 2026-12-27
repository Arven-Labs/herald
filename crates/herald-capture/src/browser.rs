//! Os argumentos do navegador e a conferência da linha de comando efetiva. Puro.

use std::net::SocketAddr;
use std::path::Path;

/// Os argumentos que escrevemos, sem o `--` inicial.
pub(crate) fn our_args(proxy: SocketAddr) -> Vec<(&'static str, Option<String>)> {
    Vec::new()
}

/// `actual` é a saída de `Browser.getBrowserCommandLine`, com o executável em primeiro. `Err` leva o
/// argumento que sobra, falta, repete ou tem outro valor.
pub(crate) fn check_command_line(
    actual: &[String],
    proxy: SocketAddr,
    profile: &Path,
) -> Result<(), String> {
    Ok(())
}

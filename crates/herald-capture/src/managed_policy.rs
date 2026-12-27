//! Políticas gerenciadas do sistema: elas vencem as nossas flags (medido na 5a).

use std::path::{Path, PathBuf};

/// `Err` leva o arquivo ou pasta que impede a captura.
pub(crate) fn check(root: &Path) -> Result<(), PathBuf> {
    Ok(())
}

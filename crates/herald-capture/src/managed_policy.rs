//! Políticas gerenciadas do sistema: elas vencem as nossas flags (medido na 5a). O que não dá para
//! ler ou entender recusa a captura. JSON com comentário, que o Chrome aceita, também é recusado.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Famílias de política que mudam por onde o navegador fala, ou que instalam extensão.
const FORBIDDEN: [&str; 3] = ["Proxy", "WebRtcIP", "Extension"];

/// Os caminhos dentro de `dir`; pasta ausente é uma pasta vazia.
fn list(dir: &Path) -> Result<Vec<PathBuf>, PathBuf> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(dir.to_owned()),
    };
    entries
        .map(|entry| entry.map(|e| e.path()).map_err(|_| dir.to_owned()))
        .collect()
}

/// `Err` leva o arquivo ou pasta que impede a captura.
pub(crate) fn check(root: &Path) -> Result<(), PathBuf> {
    // O navegador lê todo arquivo das duas pastas, com qualquer nome.
    for folder in ["managed", "recommended"] {
        let json = |p: &PathBuf| p.extension().is_some_and(|e| e == "json");
        for path in list(&root.join(folder))?.into_iter().filter(json) {
            let Ok(text) = fs::read_to_string(&path) else {
                return Err(path);
            };
            let Ok(Value::Object(policies)) = serde_json::from_str(&text) else {
                return Err(path);
            };
            if policies
                .keys()
                .any(|key| FORBIDDEN.iter().any(|prefix| key.starts_with(prefix)))
            {
                return Err(path);
            }
        }
    }
    // Um token de registro na nuvem traz políticas que não aparecem em arquivo.
    match list(&root.join("enrollment"))?.into_iter().next() {
        Some(token) => Err(token),
        None => Ok(()),
    }
}

//! CLI do herald: `herald scan <pasta>` (ADR 0006, fatia 1b-2). Cliente fino do `herald-core`: resolve
//! a raiz, varre e imprime o que o núcleo devolveu; o escape, o formato e o código de saída
//! moram no núcleo (`render`), para os testes não dependerem de um processo.
//!
//! Códigos: 0 listagem completa (nunca "seguro para enviar"), 2 raiz inválida, 3 teto excedido,
//! 4 varredura incompleta, 64 uso errado (fora da tabela da ADR 0006, decisão da fatia 1b-2).
//! Erros vão para stderr, com todo caminho escapado; o `main` devolve `ExitCode` e não `Result`,
//! porque o `Termination` de um `Result` imprimiria o erro com `Debug`.

use std::ffi::OsString;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::ExitCode;

use herald_core::escape::escape;
use herald_core::limits::Limits;
use herald_core::render::{exit_code, render};
use herald_core::scan::scan;

const USAGE: &str = "uso: herald scan <pasta>";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [cmd, dir] if cmd == "scan" => run_scan(Path::new(dir)),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(64)
        }
    }
}

fn run_scan(dir: &Path) -> ExitCode {
    let invalid = || {
        eprintln!(
            "herald: a raiz não existe ou não é uma pasta: {}",
            escape(dir.as_os_str().as_bytes())
        );
        ExitCode::from(2)
    };
    // A raiz (e seus ancestrais) pode ser symlink, escolha do usuário (ADR 0006); o cabeçalho mostra
    // o destino resolvido, e é ele que se varre, para a saída dizer o que foi lido de fato.
    let Ok(root) = std::fs::canonicalize(dir) else {
        return invalid();
    };
    let Ok(result) = scan(&root, &Limits::default()) else {
        return invalid();
    };
    let text = render(root.as_os_str().as_bytes(), &result);
    // Saída fechada (`| head`) não é erro da varredura: o código continua sendo o dela.
    let _ = std::io::stdout().write_all(text.as_bytes());
    ExitCode::from(exit_code(&result))
}

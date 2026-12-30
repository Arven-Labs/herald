//! CLI do herald: `herald scan <pasta>` (ADR 0006, fatia 1b-2) e `herald capture <url> <saida.png>`
//! (fatias 5c-1 e 5c-2, em `capture`). Cliente fino do `herald-core`: resolve a raiz, varre e
//! imprime o que o núcleo devolveu; o escape, o formato e o código de saída moram no núcleo
//! (`render`), para os testes não dependerem de um processo.
//!
//! Códigos: 0 listagem completa (nunca "seguro para enviar") ou captura gravada, 2 entrada inválida,
//! 3 teto excedido, 4 varredura incompleta, 5 captura recusada, 6 captura que falhou, 64 uso errado
//! e 74 erro ao escrever. Erros vão para stderr, com todo caminho escapado; o
//! `main` devolve `ExitCode` e não `Result`, porque o `Termination` de um `Result` imprimiria o
//! erro com `Debug`. O stderr é escrito com `writeln!` e o erro ignorado: `eprintln!` entra em
//! pânico (101) se o stderr for um cano fechado.

mod capture;

use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::ExitCode;

use herald_core::escape::escape;
use herald_core::limits::Limits;
use herald_core::render::{exit_code, render};
use herald_core::scan::scan;

const USAGE: &str =
    "uso: herald scan <pasta>\nuso: herald capture <url> <saida.png> [--app-local] \
                     [--viewport LxA] [--full-page]";

/// Envolve `bytes` entre FSI (U+2068) e PDI (U+2069), como um `<bdi>`, e escapa o valor: letras
/// R/AL reordenariam a frase sem o isolado, e um controle bidi do próprio valor sai escapado
/// (`\u{202e}`) e não fecha o isolado.
fn isolated(bytes: &[u8]) -> String {
    format!("\u{2067}{}\u{2069}", escape(bytes))
}

/// Uma linha no stderr; o erro de escrita não muda nada (não há onde avisar).
fn warn(message: &str) {
    let _ = writeln!(std::io::stderr(), "{message}");
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let usage = || {
        warn(USAGE);
        ExitCode::from(64)
    };
    match args.as_slice() {
        [cmd, dir] if cmd == "scan" => run_scan(Path::new(dir)),
        [cmd, rest @ ..] if cmd == "capture" => {
            capture::parse(rest).map_or_else(usage, |args| capture::run(&args))
        }
        _ => usage(),
    }
}

/// O stderr quando a raiz não pôde ser aberta como pasta: o caminho vai isolado entre FSI e PDI,
/// para letras R/AL não reordenarem a frase.
fn unreadable_root_text(dir: &Path) -> String {
    format!(
        "herald: a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem acesso): {}",
        isolated(dir.as_os_str().as_bytes())
    )
}

fn run_scan(dir: &Path) -> ExitCode {
    let invalid = || {
        warn(&unreadable_root_text(dir));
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
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => {}
        // Leitor que saiu (`| head`) não é erro da varredura: o código continua sendo o dela.
        Err(e) if e.kind() == ErrorKind::BrokenPipe => {}
        // Qualquer outro erro (disco cheio, E/S) deixa a listagem truncada: 0 diria "completa".
        Err(_) => {
            warn("herald: não foi possível escrever a listagem; a saída pode estar truncada");
            return ExitCode::from(74);
        }
    }
    ExitCode::from(exit_code(&result))
}

//! CLI do herald: `herald scan <pasta>` (ADR 0006, fatia 1b-2) e `herald capture <url> <saida.png>`
//! (fatia 5c-1, em `capture`). Cliente fino do `herald-core`: resolve a raiz, varre e imprime o que
//! o núcleo devolveu; o escape, o formato e o código de saída moram no núcleo (`render`), para os
//! testes não dependerem de um processo.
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

const USAGE: &str = "uso: herald scan <pasta>\nuso: herald capture <url> <saida.png> [--app-local]";

/// Uma linha no stderr; o erro de escrita não muda nada (não há onde avisar).
fn warn(message: &str) {
    let _ = writeln!(std::io::stderr(), "{message}");
}

/// `--app-local` no lugar da saída é o arquivo esquecido, não um nome (`./--nome` serve).
fn is_option(argument: &OsString) -> bool {
    argument.as_bytes().starts_with(b"---")
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [cmd, dir] if cmd == "scan" => run_scan(Path::new(dir)),
        [cmd, url, out] if cmd == "capture" && !is_option(out) => {
            capture::run(url, Path::new(out), false)
        }
        [cmd, url, out, flag] if cmd == "capture" && flag == "--app-local" && !is_option(out) => {
            capture::run(url, Path::new(out), true)
        }
        _ => {
            warn(USAGE);
            ExitCode::from(64)
        }
    }
}

fn run_scan(dir: &Path) -> ExitCode {
    let invalid = || {
        warn(&format!(
            "herald: a raiz não pôde ser aberta como pasta (não existe, não é pasta ou sem acesso): {}",
            escape(dir.as_os_str().as_bytes())
        ));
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

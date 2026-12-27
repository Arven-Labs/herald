//! `herald capture <url> <saida.png> [--app-local]`: cliente fino do `herald-capture`. Os textos e
//! os códigos moram aqui, porque a saída que eles sugerem é a da CLI.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::ExitCode;

use herald_capture::{capture, CaptureError, Target};
use herald_core::escape::escape;

use crate::warn;

fn shown(path: &Path) -> String {
    escape(path.as_os_str().as_bytes())
}

/// A frase (sem o `herald: `) e o código de saída.
fn message(error: &CaptureError) -> (String, u8) {
    let fixed = |text: &str, code| (text.to_owned(), code);
    match error {
        CaptureError::NoBrowser => fixed(
            "nenhum Chromium ou Chrome encontrado; instale o pacote `chromium`",
            6,
        ),
        CaptureError::Policy(path) => (
            format!(
                "captura recusada: não consegui garantir que as políticas do sistema deixam o \
                 proxy valer: {}",
                shown(path)
            ),
            5,
        ),
        CaptureError::Flag(flag) => (
            format!(
                "captura recusada: o navegador não abriu com as flags esperadas: {}",
                escape(flag.as_bytes())
            ),
            5,
        ),
        CaptureError::ProxyUnproven => fixed(
            "captura recusada: não deu para confirmar que o navegador usa o proxy",
            5,
        ),
        CaptureError::LocalAddress => fixed(
            "destino não permitido: é um endereço local; se for um app seu, repita com --app-local",
            5,
        ),
        CaptureError::Blocked => fixed(
            "destino não permitido: a página ou o endereço levam a um lugar barrado",
            5,
        ),
        CaptureError::NotConnected => fixed(
            "não consegui conectar ao destino; confira se o endereço está no ar",
            6,
        ),
        CaptureError::Certificate => fixed(
            "certificado do site não é confiável; a captura não foi feita",
            6,
        ),
        CaptureError::NotLoaded => fixed("a página não carregou; confira o endereço", 6),
        CaptureError::Browser => {
            fixed("o navegador falhou ou a página não terminou de carregar", 6)
        }
    }
}

/// Grava só para o dono, sem sobrescrever: num temporário ao lado, publicado com `hard_link`.
fn write_new(out: &Path, bytes: &[u8]) -> io::Result<()> {
    let create = |path: &Path| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .inspect_err(|_| {
                let _ = fs::remove_file(path);
            })
    };
    let folder = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let unique = RandomState::new().hash_one(std::process::id());
    let temporary = folder.join(format!(".herald-{unique:016x}.tmp"));
    // Um erro aqui não diz nada sobre a saída: nunca vira "o arquivo já existe".
    create(&temporary).map_err(io::Error::other)?;
    let published = match fs::hard_link(&temporary, out) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(error),
        // Sistema de arquivos sem hard link (pendrive em FAT, por exemplo).
        Err(_) => create(out),
    };
    let _ = fs::remove_file(&temporary);
    published
}

fn exists(out: &Path) -> ExitCode {
    warn(&format!(
        "herald: o arquivo de saída já existe; escolha outro nome: {}",
        shown(out)
    ));
    ExitCode::from(2)
}

pub(crate) fn run(url: &OsStr, out: &Path, local_app: bool) -> ExitCode {
    let parse = if local_app {
        Target::local_app
    } else {
        Target::public
    };
    let Some(target) = url.to_str().and_then(|url| parse(url).ok()) else {
        warn("herald: URL inválida; use um endereço http:// ou https://");
        return ExitCode::from(2);
    };
    // Um link quebrado também conta: gravar por cima dele escreveria noutro lugar.
    if fs::symlink_metadata(out).is_ok() {
        return exists(out);
    }
    let report = capture(&target);
    let code = match report.result {
        Ok(shot) => match write_new(out, &shot.png) {
            Ok(()) => {
                let _ = writeln!(io::stdout(), "herald: captura gravada em {}", shown(out));
                if shot.blocked > 0 {
                    warn(&format!(
                        "herald: aviso: {} pedidos da página foram barrados; o print pode estar \
                         incompleto",
                        shot.blocked
                    ));
                }
                ExitCode::SUCCESS
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => exists(out),
            Err(_) => {
                warn(&format!(
                    "herald: não consegui gravar o arquivo; confira a pasta: {}",
                    shown(out)
                ));
                ExitCode::from(74)
            }
        },
        Err(error) => {
            let (text, code) = message(&error);
            warn(&format!("herald: {text}"));
            ExitCode::from(code)
        }
    };
    if let Some(folder) = report.leftover {
        warn(&format!(
            "herald: aviso: não consegui apagar o perfil temporário; apague a pasta: {}",
            shown(&folder)
        ));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_refusal_has_its_approved_text_and_code() {
        let flag = "--x\u{1b}".to_owned();
        let cases = [
            (
                CaptureError::NoBrowser,
                "nenhum Chromium ou Chrome encontrado; instale o pacote `chromium`",
                6,
            ),
            (
                CaptureError::Policy("/etc/a\tb".into()),
                "captura recusada: não consegui garantir que as políticas do sistema deixam o \
                 proxy valer: /etc/a\\u{9}b",
                5,
            ),
            (
                CaptureError::Flag(flag),
                "captura recusada: o navegador não abriu com as flags esperadas: --x\\u{1b}",
                5,
            ),
            (
                CaptureError::ProxyUnproven,
                "captura recusada: não deu para confirmar que o navegador usa o proxy",
                5,
            ),
            (
                CaptureError::LocalAddress,
                "destino não permitido: é um endereço local; se for um app seu, repita com \
                 --app-local",
                5,
            ),
            (
                CaptureError::Blocked,
                "destino não permitido: a página ou o endereço levam a um lugar barrado",
                5,
            ),
            (
                CaptureError::NotConnected,
                "não consegui conectar ao destino; confira se o endereço está no ar",
                6,
            ),
            (
                CaptureError::Certificate,
                "certificado do site não é confiável; a captura não foi feita",
                6,
            ),
            (
                CaptureError::NotLoaded,
                "a página não carregou; confira o endereço",
                6,
            ),
            (
                CaptureError::Browser,
                "o navegador falhou ou a página não terminou de carregar",
                6,
            ),
        ];
        for (error, text, code) in cases {
            assert_eq!(message(&error), (text.to_owned(), code), "{error:?}");
        }
    }
}

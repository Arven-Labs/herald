//! `herald capture <url> <saida.png> [--app-local]`: cliente fino do `herald-capture`. Os textos e
//! os códigos moram aqui, porque a saída que eles sugerem é a da CLI.

#![allow(dead_code, unused_variables)] // esqueleto da rodada vermelha

use std::ffi::OsStr;
use std::path::Path;
use std::process::ExitCode;

use herald_capture::CaptureError;

/// A frase (sem o `herald: `) e o código de saída.
fn message(error: &CaptureError) -> (String, u8) {
    (String::new(), 1)
}

pub(crate) fn run(url: &OsStr, out: &Path, local_app: bool) -> ExitCode {
    ExitCode::from(1)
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
                "captura recusada: uma política do sistema controla o proxy, o WebRTC ou \
                 extensões: /etc/a\\u{9}b",
                5,
            ),
            (
                CaptureError::Flag(flag),
                "captura recusada: o navegador abriu com uma flag fora da lista aceita: --x\\u{1b}",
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
                "o navegador falhou ou passou de 60 s",
                6,
            ),
        ];
        for (error, text, code) in cases {
            assert_eq!(message(&error), (text.to_owned(), code), "{error:?}");
        }
    }
}

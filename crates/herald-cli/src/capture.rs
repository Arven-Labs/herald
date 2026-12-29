//! `herald capture <url> <saida.png> [--app-local] [--viewport LxA] [--full-page]`: cliente fino do
//! `herald-capture`. Os textos e os códigos moram aqui, porque a saída que eles sugerem é a da CLI.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::ExitCode;

use herald_capture::{
    capture, write_png_new, CaptureError, CaptureOptions, Target, MAX_HEIGHT, MAX_PAGE_HEIGHT,
    MAX_WIDTH, MIN_HEIGHT, MIN_WIDTH,
};
use herald_core::escape::escape;

use crate::warn;

fn shown(path: &Path) -> String {
    isolated(path.as_os_str().as_bytes())
}

/// Envolve `bytes` entre FSI (U+2068) e PDI (U+2069), como um `<bdi>`, e escapa o valor: letras
/// R/AL reordenariam a frase sem o isolado, e um controle bidi do próprio valor sai escapado
/// (`\u{202e}`) e não fecha o isolado.
fn isolated(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return escape(bytes);
    }
    format!("\u{2068}{}\u{2069}", String::from_utf8_lossy(bytes))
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
                isolated(flag.as_bytes())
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
        CaptureError::NewWindow => fixed("captura recusada: a página abriu outra janela", 5),
    }
}

/// Os argumentos depois de `capture`, ainda sem validar a URL nem o viewport.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Args<'a> {
    url: &'a OsStr,
    out: &'a Path,
    local_app: bool,
    viewport: Option<&'a OsStr>,
    full_page: bool,
}

/// `<url> <saida.png>` e depois as opções, em qualquer ordem. `None` é erro de uso.
pub(crate) fn parse(args: &[OsString]) -> Option<Args<'_>> {
    // `--app-local` no lugar da saída é o arquivo esquecido, não um nome (`./--nome` serve).
    let is_option = |argument: &OsString| argument.as_bytes().starts_with(b"--");
    let [url, out, options @ ..] = args else {
        return None;
    };
    if is_option(url) || is_option(out) {
        return None;
    }
    let mut parsed = Args {
        url,
        out: Path::new(out),
        local_app: false,
        viewport: None,
        full_page: false,
    };
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match option.to_str()? {
            "--app-local" if !parsed.local_app => parsed.local_app = true,
            "--full-page" if !parsed.full_page => parsed.full_page = true,
            "--viewport" if parsed.viewport.is_none() => {
                parsed.viewport = Some(options.next().filter(|value| !is_option(value))?);
            }
            _ => return None,
        }
    }
    Some(parsed)
}

/// `LARGURAxALTURA`, só com dígitos.
fn viewport(value: &OsStr) -> Option<CaptureOptions> {
    // `u32::from_str` aceitaria um `+`.
    let number = |text: &str| {
        text.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let (width, height) = value.to_str()?.split_once('x')?;
    CaptureOptions::new(number(width)?, number(height)?)
}

fn exists(out: &Path) -> ExitCode {
    warn(&format!(
        "herald: o arquivo de saída já existe; escolha outro nome: {}",
        shown(out)
    ));
    ExitCode::from(2)
}

pub(crate) fn run(args: &Args) -> ExitCode {
    let out = args.out;
    let parse = if args.local_app {
        Target::local_app
    } else {
        Target::public
    };
    let Some(target) = args.url.to_str().and_then(|url| parse(url).ok()) else {
        warn("herald: URL inválida; use um endereço http:// ou https://");
        return ExitCode::from(2);
    };
    let Some(options) = args
        .viewport
        .map_or_else(|| Some(CaptureOptions::default()), viewport)
    else {
        warn(&format!(
            "herald: viewport inválido; use LARGURAxALTURA, de {MIN_WIDTH}x{MIN_HEIGHT} a \
             {MAX_WIDTH}x{MAX_HEIGHT}"
        ));
        return ExitCode::from(2);
    };
    // Um link quebrado também conta: gravar por cima dele escreveria noutro lugar.
    if fs::symlink_metadata(out).is_ok() {
        return exists(out);
    }
    let options = if args.full_page {
        options.full_page()
    } else {
        options
    };
    let report = capture(&target, &options);
    let code = match report.result {
        Ok(shot) => match write_png_new(out, &shot.png) {
            Ok(()) => {
                let _ = writeln!(io::stdout(), "herald: captura gravada em {}", shown(out));
                if shot.blocked > 0 {
                    warn(&format!(
                        "herald: aviso: {} pedidos da página foram barrados; o print pode estar \
                         incompleto",
                        shot.blocked
                    ));
                }
                if shot.height_capped {
                    warn(&format!(
                        "herald: aviso: a página é mais alta que {MAX_PAGE_HEIGHT} px; o print foi \
                         cortado"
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
                 proxy valer: \u{2068}/etc/a\\u{9}b\u{2069}",
                5,
            ),
            (
                CaptureError::Flag(flag),
                "captura recusada: o navegador não abriu com as flags esperadas: \
                 \u{2068}--x\\u{1b}\u{2069}",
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
            (
                CaptureError::NewWindow,
                "captura recusada: a página abriu outra janela",
                5,
            ),
        ];
        for (error, text, code) in cases {
            assert_eq!(message(&error), (text.to_owned(), code), "{error:?}");
        }
    }

    #[test]
    fn bidi_letters_in_cli_paths_stay_inside_the_isolate() {
        let path = Path::new("/x/\u{2068}שלום\u{202e}\u{2066}\u{2069}/a");
        let escaped = "/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/a";
        assert_eq!(escape(path.as_os_str().as_bytes()), escaped);
        let flag = format!("--user-data-dir={}", path.display());
        let cases = [
            ("caminho", shown(path), format!("\u{2068}{escaped}\u{2069}")),
            (
                "política",
                message(&CaptureError::Policy(path.to_path_buf())).0,
                format!(
                    "captura recusada: não consegui garantir que as políticas do sistema deixam \
                     o proxy valer: \u{2068}{escaped}\u{2069}"
                ),
            ),
            (
                "flag",
                message(&CaptureError::Flag(flag)).0,
                format!(
                    "captura recusada: o navegador não abriu com as flags esperadas: \
                     \u{2068}--user-data-dir={escaped}\u{2069}"
                ),
            ),
        ];
        let mut errors = Vec::new();
        for (label, text, want) in &cases {
            if text != want {
                errors.push(format!("{label}: texto {text:?} != {want:?}"));
            }
            let opens = text.matches('\u{2068}').count();
            let closes = text.matches('\u{2069}').count();
            if opens != 1 || closes != 1 {
                errors.push(format!("{label}: FSI={opens} PDI={closes}"));
            }
        }
        assert!(errors.is_empty(), "{errors:#?}");
    }

    fn words(line: &str) -> Vec<OsString> {
        line.split(' ').map(OsString::from).collect()
    }

    #[test]
    fn options_come_after_the_output_in_any_order() {
        for (line, local_app, viewport, full_page) in [
            ("u o", false, None, false),
            ("u o --app-local", true, None, false),
            ("u o --full-page", false, None, true),
            ("u o --viewport 390x844", false, Some("390x844"), false),
            (
                "u o --full-page --viewport 1x1 --app-local",
                true,
                Some("1x1"),
                true,
            ),
        ] {
            let args = words(line);
            let expected = Args {
                url: OsStr::new("u"),
                out: Path::new("o"),
                local_app,
                viewport: viewport.map(OsStr::new),
                full_page,
            };
            assert_eq!(parse(&args), Some(expected), "{line}");
        }
    }

    #[test]
    fn a_wrong_command_line_is_a_usage_error() {
        for line in [
            "u",
            "--full-page o",
            "u --full-page",
            "u o --full-page --full-page",
            "u o --app-local --app-local",
            "u o --viewport",
            "u o --viewport --full-page",
            "u o --viewport 1x1 --viewport 1x1",
            "u o --viewport=390x844",
            "u o --local",
            "u o extra",
        ] {
            assert_eq!(parse(&words(line)), None, "{line}");
        }
    }

    #[test]
    fn a_viewport_is_two_plain_numbers_inside_the_limits() {
        for (text, size) in [
            ("200x200", (200, 200)),
            ("390x844", (390, 844)),
            ("3840x2160", (3840, 2160)),
        ] {
            assert_eq!(
                viewport(OsStr::new(text)),
                CaptureOptions::new(size.0, size.1),
                "{text}"
            );
            assert!(viewport(OsStr::new(text)).is_some(), "{text}");
        }
        for text in [
            "",
            "0x0",
            "199x200",
            "3841x800",
            "800x2161",
            "800",
            "800x",
            "x800",
            "+390x844",
            "390X844",
            "390x844x1",
            " 390x844",
            "-1x500",
            "99999999999x800",
        ] {
            assert_eq!(viewport(OsStr::new(text)), None, "{text}");
        }
        assert_eq!(viewport(OsStr::from_bytes(b"390x\xff")), None);
    }
}

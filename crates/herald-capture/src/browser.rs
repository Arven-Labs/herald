//! Os argumentos do navegador e a conferência da linha de comando efetiva. Puro.
//!
//! O que se pede não é o que roda: a biblioteca acrescenta argumentos, o Chrome também, e um
//! lançador pode acrescentar os seus. Vale só a linha que o navegador devolve, e só o que está
//! nestas listas.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::Path;

/// Os argumentos que escrevemos, sem o `--` inicial: os padrões do `chromiumoxide` 0.9.1 menos
/// `disable-popup-blocking` (medido na 5a), mais o proxy e o WebRTC.
pub(crate) fn our_args(proxy: SocketAddr) -> Vec<(&'static str, Option<String>)> {
    let flag = |name| (name, None);
    let value = |name, value: &str| (name, Some(value.to_owned()));
    vec![
        flag("disable-background-networking"),
        flag("disable-background-timer-throttling"),
        flag("disable-backgrounding-occluded-windows"),
        flag("disable-breakpad"),
        flag("disable-client-side-phishing-detection"),
        flag("disable-component-extensions-with-background-pages"),
        flag("disable-default-apps"),
        flag("disable-dev-shm-usage"),
        value("disable-features", "TranslateUI"),
        flag("disable-hang-monitor"),
        flag("disable-ipc-flooding-protection"),
        flag("disable-prompt-on-repost"),
        flag("disable-renderer-backgrounding"),
        flag("disable-sync"),
        flag("enable-automation"),
        value("enable-blink-features", "IdleDetection"),
        value("enable-features", "NetworkService,NetworkServiceInProcess"),
        value("force-color-profile", "srgb"),
        value("lang", "en_US"),
        flag("metrics-recording-only"),
        flag("no-first-run"),
        value("password-store", "basic"),
        flag("use-mock-keychain"),
        value("proxy-server", &format!("http://{proxy}")),
        value("proxy-bypass-list", "<-loopback>"),
        value("webrtc-ip-handling-policy", "disable_non_proxied_udp"),
    ]
}

/// O que o `chromiumoxide` sempre acrescenta em modo headless.
const LIBRARY: [(&str, Option<&str>); 5] = [
    ("remote-debugging-port", Some("0")),
    ("disable-extensions", None),
    ("headless", None),
    ("hide-scrollbars", None),
    ("mute-audio", None),
];

/// O que o próprio Chrome acrescenta (medido na 5a), com valor fixo.
const CHROME: [(&str, Option<&str>); 4] = [
    ("flag-switches-begin", None),
    ("flag-switches-end", None),
    ("noerrdialogs", None),
    ("ozone-platform", Some("headless")),
];

/// Também do Chrome, mas o valor depende da máquina e não muda para onde ele fala.
const CHROME_ANY_VALUE: [&str; 2] = ["ozone-override-screen-size", "use-angle"];

/// `actual` é a saída de `Browser.getBrowserCommandLine`, com o executável em primeiro. `Err` leva o
/// argumento que sobra, falta, repete ou tem outro valor.
pub(crate) fn check_command_line(
    actual: &[String],
    proxy: SocketAddr,
    profile: &Path,
) -> Result<(), String> {
    let mut required: BTreeMap<&str, Option<String>> = our_args(proxy).into_iter().collect();
    for (name, value) in LIBRARY {
        required.insert(name, value.map(str::to_owned));
    }
    required.insert("user-data-dir", Some(profile.display().to_string()));
    let mut accepted = required.clone();
    for (name, value) in CHROME {
        accepted.insert(name, value.map(str::to_owned));
    }

    let mut seen = BTreeSet::new();
    let mut between_switches = false;
    for argument in actual.iter().skip(1) {
        let Some(flag) = argument.strip_prefix("--") else {
            return Err(argument.clone());
        };
        let (name, value) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (flag, None),
        };
        // Entre os dois marcadores entra o que veio de `chrome://flags`: nada.
        if name == "flag-switches-end" {
            between_switches = false;
        }
        let known = match accepted.get(name) {
            Some(expected) => expected.as_deref() == value,
            None => CHROME_ANY_VALUE.contains(&name) || !name.is_empty(),
        };
        if between_switches || !known || !seen.insert(name) {
            return Err(argument.clone());
        }
        if name == "flag-switches-begin" {
            between_switches = true;
        }
    }
    match required.keys().find(|name| !seen.contains(**name)) {
        Some(name) => Err(format!("--{name}")),
        None => Ok(()),
    }
}

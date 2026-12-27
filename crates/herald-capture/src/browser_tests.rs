//! Partes puras da captura: linha de comando, políticas, teste positivo e veredito.

use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::browser::{check_command_line, our_args};
use crate::capture::{proven, verdict, CaptureError};
use crate::managed_policy;
use crate::policy::{Refusal, Target};
use crate::proxy::{Entry, Outcome};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// Pasta temporária própria, apagada no fim.
pub(crate) struct Dir(pub(crate) PathBuf);

impl Dir {
    pub(crate) fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("herald-capture-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).expect("temp dir");
        Self(path)
    }

    pub(crate) fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
        fs::write(&path, text).expect("write");
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn proxy() -> SocketAddr {
    "127.0.0.1:40000".parse().expect("address")
}

const PROFILE: &str = "/tmp/herald-profile";

/// A linha de comando de uma captura, como o Chrome do CI a devolve (5a) menos o que não pedimos.
fn measured() -> Vec<String> {
    [
        "/opt/google/chrome/chrome",
        "--disable-background-networking",
        "--disable-background-timer-throttling",
        "--disable-backgrounding-occluded-windows",
        "--disable-breakpad",
        "--disable-client-side-phishing-detection",
        "--disable-component-extensions-with-background-pages",
        "--disable-default-apps",
        "--disable-dev-shm-usage",
        "--disable-features=TranslateUI",
        "--disable-hang-monitor",
        "--disable-ipc-flooding-protection",
        "--disable-prompt-on-repost",
        "--disable-renderer-backgrounding",
        "--disable-sync",
        "--enable-automation",
        "--enable-blink-features=IdleDetection",
        "--enable-features=NetworkService,NetworkServiceInProcess",
        "--force-color-profile=srgb",
        "--lang=en_US",
        "--metrics-recording-only",
        "--no-first-run",
        "--password-store=basic",
        "--use-mock-keychain",
        "--proxy-server=http://127.0.0.1:40000",
        "--proxy-bypass-list=<-loopback>",
        "--webrtc-ip-handling-policy=disable_non_proxied_udp",
        "--remote-debugging-port=0",
        "--disable-extensions",
        "--user-data-dir=/tmp/herald-profile",
        "--headless",
        "--hide-scrollbars",
        "--mute-audio",
        "--flag-switches-begin",
        "--flag-switches-end",
        "--noerrdialogs",
        "--ozone-platform=headless",
        "--ozone-override-screen-size=800,600",
        "--use-angle=swiftshader-webgl",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn check(line: &[String]) -> Result<(), String> {
    check_command_line(line, proxy(), Path::new(PROFILE))
}

#[test]
fn the_measured_command_line_is_accepted() {
    assert_eq!(check(&measured()), Ok(()));
}

#[test]
fn what_we_write_is_part_of_the_accepted_line() {
    let written = our_args(proxy());
    assert!(written.len() > 20, "{written:?}");
    for (name, value) in written {
        let argument = match value {
            Some(value) => format!("--{name}={value}"),
            None => format!("--{name}"),
        };
        assert!(measured().contains(&argument), "{argument}");
    }
}

#[test]
fn an_extra_flag_is_refused_and_named() {
    for extra in [
        "--no-sandbox",
        "--no-proxy-server",
        "--proxy-pac-url=http://x/p",
        "--ignore-certificate-errors",
        "--disable-popup-blocking",
        "about:blank",
    ] {
        let mut line = measured();
        line.push(extra.to_owned());
        assert_eq!(check(&line), Err(extra.to_owned()));
    }
}

#[test]
fn a_repeated_flag_is_refused_even_with_the_right_value() {
    for again in [
        "--proxy-bypass-list=*",
        "--proxy-server=http://127.0.0.1:40000",
        "--noerrdialogs",
    ] {
        let mut line = measured();
        line.push(again.to_owned());
        assert_eq!(check(&line), Err(again.to_owned()));
    }
}

#[test]
fn a_flag_with_another_value_is_refused() {
    for (from, to) in [
        ("--proxy-server=", "--proxy-server=http://10.0.0.1:3128"),
        ("--proxy-bypass-list=", "--proxy-bypass-list=*.test"),
        (
            "--user-data-dir=",
            "--user-data-dir=/home/me/.config/chromium",
        ),
        ("--ozone-platform=", "--ozone-platform=x11"),
        ("--enable-features=", "--enable-features=Other"),
        ("--headless", "--headless=new"),
    ] {
        let line: Vec<String> = measured()
            .into_iter()
            .map(|a| {
                if a.starts_with(from) {
                    to.to_owned()
                } else {
                    a
                }
            })
            .collect();
        assert_eq!(check(&line), Err(to.to_owned()));
    }
}

#[test]
fn a_missing_flag_of_ours_is_refused() {
    for name in [
        "--proxy-server",
        "--proxy-bypass-list",
        "--webrtc-ip-handling-policy",
        "--user-data-dir",
    ] {
        let line: Vec<String> = measured()
            .into_iter()
            .filter(|a| !a.starts_with(name))
            .collect();
        assert_eq!(check(&line), Err(name.to_owned()));
    }
}

#[test]
fn nothing_may_sit_between_the_flag_switches_markers() {
    let mut line = measured();
    let end = line
        .iter()
        .position(|a| a == "--flag-switches-end")
        .expect("marker");
    line.insert(end, "--noerrdialogs".to_owned());
    line.retain({
        let mut seen = false;
        move |a| {
            let first = a == "--noerrdialogs" && !seen;
            seen |= first;
            a != "--noerrdialogs" || first
        }
    });
    assert_eq!(check(&line), Err("--noerrdialogs".to_owned()));
}

fn policy_root(file: &str, text: &str) -> (Dir, Result<(), PathBuf>, PathBuf) {
    let dir = Dir::new();
    let path = dir.write(file, text);
    let checked = managed_policy::check(&dir.0);
    (dir, checked, path)
}

#[test]
fn a_policy_about_proxy_webrtc_or_extensions_refuses() {
    for key in [
        "ProxyMode",
        "ProxySettings",
        "ProxyOverrideRules",
        "ProxyServer",
        "ProxyPacUrl",
        "ProxyBypassList",
        "WebRtcIPHandling",
        "WebRtcIPHandlingUrl",
        "ExtensionInstallForcelist",
        "ExtensionSettings",
    ] {
        for folder in ["managed", "recommended"] {
            let (_dir, checked, path) =
                policy_root(&format!("{folder}/a.json"), &format!("{{\"{key}\": 1}}"));
            assert_eq!(checked, Err(path), "{key}");
        }
    }
}

#[test]
fn any_file_name_in_the_policy_folders_is_read() {
    let (_dir, checked, path) = policy_root("managed/policy.bak", r#"{"ProxyMode":"direct"}"#);
    assert_eq!(checked, Err(path));
}

#[test]
fn a_policy_file_that_is_not_understood_refuses() {
    for text in ["{", "[1]", ""] {
        let (_dir, checked, path) = policy_root("managed/a.json", text);
        assert_eq!(checked, Err(path), "{text:?}");
    }
}

#[test]
fn a_policy_file_that_cannot_be_read_refuses() {
    let dir = Dir::new();
    let path = dir.write("managed/a.json", "{}");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("chmod");
    assert_eq!(managed_policy::check(&dir.0), Err(path));
}

#[test]
fn a_cloud_enrollment_token_refuses() {
    let (_dir, checked, path) = policy_root("enrollment/CloudManagementEnrollmentToken", "abc");
    assert_eq!(checked, Err(path));
}

#[test]
fn harmless_policies_and_missing_folders_pass() {
    let (_dir, checked, _) = policy_root("managed/a.json", r#"{"HomepageLocation":"x"}"#);
    assert_eq!(checked, Ok(()));
    let dir = Dir::new();
    assert_eq!(managed_policy::check(&dir.0.join("nothing")), Ok(()));
}

fn entry(destination: &str, outcome: Outcome) -> Entry {
    Entry {
        destination: destination.to_owned(),
        outcome,
    }
}

#[test]
fn the_proxy_is_proven_only_with_both_probes_in_the_record() {
    let name = entry("abc.invalid:80", Outcome::Failed);
    let loopback = entry("127.0.0.1:5555", Outcome::Refused(Refusal::LocalAddress));
    assert!(proven(
        &[name.clone(), loopback.clone()],
        "abc.invalid",
        5555
    ));
    assert!(!proven(std::slice::from_ref(&name), "abc.invalid", 5555));
    assert!(!proven(
        std::slice::from_ref(&loopback),
        "abc.invalid",
        5555
    ));
    assert!(!proven(&[name.clone(), loopback], "abc.invalid", 5556));
    assert!(!proven(
        &[name, entry("127.0.0.1:5555", Outcome::Failed)],
        "xyz.invalid",
        5555
    ));
}

fn public(url: &str) -> Target {
    Target::public(url).expect("target")
}

fn judge(typed: &str, at: &str, entries: &[Entry]) -> Result<(), CaptureError> {
    verdict(&public(typed), at, None, entries)
}

#[test]
fn the_final_destination_allowed_is_a_capture_even_if_the_typed_one_never_shows() {
    let entries = [entry("a.test:443", Outcome::Allowed)];
    assert_eq!(judge("http://a.test", "https://a.test/", &entries), Ok(()));
}

#[test]
fn a_loaded_page_needs_one_request_that_went_through() {
    let allowed = entry("a.test:80", Outcome::Allowed);
    let refused = entry("a.test:80", Outcome::Refused(Refusal::LocalAddress));
    let failed = entry("a.test:80", Outcome::Failed);
    let pending = entry("a.test:80", Outcome::Pending);
    let at = "http://a.test/";
    for after in [refused.clone(), failed.clone(), pending.clone()] {
        assert_eq!(
            judge(at, at, &[allowed.clone(), after.clone()]),
            Ok(()),
            "{after:?}"
        );
    }
    assert_eq!(
        judge(at, at, std::slice::from_ref(&refused)),
        Err(CaptureError::LocalAddress)
    );
    assert_eq!(judge(at, at, &[failed]), Err(CaptureError::NotConnected));
    assert_eq!(judge(at, at, &[pending]), Err(CaptureError::NotLoaded));
    assert_eq!(judge(at, at, &[]), Err(CaptureError::NotLoaded));
}

#[test]
fn an_error_page_follows_the_last_request_and_never_suggests_after_one_went_through() {
    let allowed = entry("a.test:80", Outcome::Allowed);
    let refused = entry("a.test:80", Outcome::Refused(Refusal::LocalAddress));
    let at = "http://a.test/";
    let page = |entries: &[Entry]| verdict(&public(at), "about:blank", Some(at), entries);
    // O nome respondeu público e depois local: sugerir a flag daria a exceção ao site.
    assert_eq!(
        page(&[allowed.clone(), refused]),
        Err(CaptureError::Blocked)
    );
    assert_eq!(
        page(&[allowed, entry("a.test:80", Outcome::Failed)]),
        Err(CaptureError::NotConnected)
    );
}

#[test]
fn only_the_typed_local_address_suggests_the_local_app() {
    let typed = "http://192.168.0.2/";
    for refusal in [
        Refusal::LocalAddress,
        Refusal::OwnMachine,
        Refusal::LocalName,
    ] {
        let entries = [entry("192.168.0.2:80", Outcome::Refused(refusal))];
        assert_eq!(
            verdict(&public(typed), "about:blank", Some(typed), &entries),
            Err(CaptureError::LocalAddress),
            "{refusal:?}"
        );
    }
    // Sempre barrado, redirecionamento e app local já pedido: a flag não é sugerida.
    let forbidden = [entry(
        "192.168.0.2:80",
        Outcome::Refused(Refusal::ForbiddenAddress),
    )];
    assert_eq!(judge(typed, typed, &forbidden), Err(CaptureError::Blocked));
    let redirected = [entry(
        "10.0.0.1:80",
        Outcome::Refused(Refusal::LocalAddress),
    )];
    assert_eq!(
        verdict(
            &public("http://a.test"),
            "about:blank",
            Some("http://10.0.0.1/"),
            &redirected
        ),
        Err(CaptureError::Blocked)
    );
    let local = Target::local_app(typed).expect("target");
    let entries = [entry(
        "192.168.0.2:80",
        Outcome::Refused(Refusal::LocalAddress),
    )];
    assert_eq!(
        verdict(&local, typed, None, &entries),
        Err(CaptureError::Blocked)
    );
}

#[test]
fn an_error_page_or_a_page_that_is_not_http_is_not_a_capture() {
    let entries = [entry("a.test:80", Outcome::Allowed)];
    let at = "http://a.test/";
    assert_eq!(
        verdict(&public(at), "about:blank", Some(at), &entries),
        Err(CaptureError::NotLoaded)
    );
    for other in [
        "about:blank",
        "data:text/html,x",
        "chrome-error://chromewebdata/",
    ] {
        assert_eq!(
            judge(at, other, &entries),
            Err(CaptureError::NotLoaded),
            "{other}"
        );
    }
}

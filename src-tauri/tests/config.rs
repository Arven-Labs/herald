//! Contrato de segurança da webview (ADR 0005, T8): CSP, capabilities, comandos registrados e a
//! página. Todos leem os ARQUIVOS REAIS do crate (`tauri.conf.json`, `capabilities/`, `ui/`,
//! `src/lib.rs`): um teste que só casasse numa fixture passaria sobre qualquer configuração. Os
//! valores da CSP vêm da regra de T8 e do `tauri.conf.json` do truthid; **só a janela real no PC do
//! dono prova que o IPC funciona com eles** (o CI não abre a janela).

use std::fs;
use std::path::{Path, PathBuf};

use herald_app_lib::LimitsInput;
use serde_json::Value;

fn crate_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn read(rel: &str) -> String {
    let p = crate_path(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("ler {}: {e}", p.display()))
}

fn conf() -> Value {
    serde_json::from_str(&read("tauri.conf.json")).expect("tauri.conf.json é JSON")
}

/// As diretivas da CSP, uma por item, sem espaços sobrando.
fn csp_directives() -> Vec<String> {
    let conf = conf();
    let csp = conf["app"]["security"]["csp"]
        .as_str()
        .expect("`app.security.csp` precisa ser uma string (null desliga a CSP)");
    let mut parts: Vec<String> = csp
        .split(';')
        .map(|d| d.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|d| !d.is_empty())
        .collect();
    parts.sort();
    parts
}

/// APIs que montam HTML ou código a partir de texto, e caminhos que dariam à página o diálogo ou o
/// disco. Devolve as que aparecem em `src`.
fn forbidden_apis(src: &str) -> Vec<&'static str> {
    const FORBIDDEN: [&str; 20] = [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "createContextualFragment",
        "DOMParser",
        "srcdoc",
        "javascript:",
        "document.write",
        "eval(",
        "new Function",
        "http://",
        "https://",
        "plugin:dialog",
        "plugin:fs",
        "plugin:shell",
        "plugin:opener",
        "__TAURI__.dialog",
        "__TAURI__.fs",
        "__TAURI__.shell",
        "__TAURI__.opener",
    ];
    FORBIDDEN
        .iter()
        .copied()
        .filter(|f| src.contains(f))
        .collect()
}

/// Quantos `<script>` de `src` não têm o atributo `src=`: script inline pediria `unsafe-inline` na CSP.
fn inline_scripts(src: &str) -> usize {
    src.split("<script")
        .skip(1)
        .filter(|chunk| !chunk.split('>').next().unwrap_or("").contains("src="))
        .count()
}

#[test]
fn the_csp_has_exactly_the_planned_directives() {
    let mut expected = vec![
        "base-uri 'none'",
        "connect-src ipc: http://ipc.localhost",
        "default-src 'self'",
        "frame-src 'none'",
        "img-src 'self' data:",
        "object-src 'none'",
    ];
    expected.sort_unstable();
    assert_eq!(csp_directives(), expected);
}

#[test]
fn the_csp_allows_nothing_remote_unsafe_or_wildcard() {
    let csp = csp_directives().join("; ");
    let mut found = Vec::new();
    for bad in [
        "unsafe-",
        "*",
        "blob:",
        "ws:",
        "wss:",
        "https:",
        "filesystem:",
    ] {
        if csp.contains(bad) {
            found.push(bad);
        }
    }
    // O único host permitido é o do IPC do Tauri.
    let hosts = csp.matches("http://").count();
    assert!(found.is_empty(), "a CSP contém {found:?}: {csp}");
    assert_eq!(hosts, 1, "mais de um host http na CSP: {csp}");
    assert!(csp.contains("http://ipc.localhost"), "{csp}");
}

#[test]
fn the_only_capability_grants_just_the_import_command_to_the_main_window() {
    let dir = crate_path("capabilities");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("ler a pasta de capabilities")
        .map(|e| e.expect("entrada").path())
        .collect();
    files.sort();
    let names: Vec<String> = files
        .iter()
        .map(|p| p.file_name().expect("nome").to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["default.json"], "capability a mais ou a menos");

    let cap: Value = serde_json::from_str(&read("capabilities/default.json")).expect("JSON");
    assert_eq!(
        cap["permissions"],
        serde_json::json!(["allow-import-folder"])
    );
    assert_eq!(cap["windows"], serde_json::json!(["main"]));
    let keys: Vec<&str> = cap
        .as_object()
        .expect("objeto")
        .keys()
        .map(String::as_str)
        .collect();
    assert!(
        !keys.contains(&"remote") && !keys.contains(&"webviews"),
        "capability remota ou por webview: {keys:?}"
    );
}

#[test]
fn the_app_manifest_lists_exactly_the_command_the_capability_allows() {
    let build = read("build.rs");
    assert!(
        build.contains(r#".commands(&["import_folder"])"#),
        "sem o AppManifest o Tauri não confere o ACL dos comandos do app:\n{build}"
    );
}

#[test]
fn only_the_import_command_is_registered_with_the_webview() {
    let lib = read("src/lib.rs");
    let start = lib
        .find("generate_handler![")
        .expect("nenhum `generate_handler!` em src/lib.rs");
    let rest = &lib[start + "generate_handler![".len()..];
    let end = rest.find(']').expect("fecha o `generate_handler!`");
    let listed: Vec<&str> = rest[..end]
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    assert_eq!(listed, ["import_folder"]);
    assert_eq!(
        lib.matches("generate_handler!").count(),
        1,
        "mais de um handler registrado"
    );
}

#[test]
fn there_is_one_window_and_it_is_the_one_the_capability_names() {
    let conf = conf();
    let windows = conf["app"]["windows"].as_array().expect("windows");
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0]["label"], "main");
}

#[test]
fn the_page_wires_the_command_and_shows_text_only() {
    let html = read("ui/index.html");
    let js = read("ui/main.js");
    assert!(html.contains(r#"<script src="main.js">"#), "{html}");
    assert!(html.contains("<pre"), "sem o <pre> do resultado: {html}");
    assert!(js.contains("import_folder"), "{js}");
    // A atribuição, não a palavra: o comentário do arquivo também a cita.
    assert!(js.contains("result.textContent = "), "{js}");
    // O JS não roda no CI (sem node na 2a): a validação do valor digitado só é conferida por texto.
    assert!(js.contains("Number.isSafeInteger"), "{js}");
}

#[test]
fn the_tauri_config_has_no_other_way_to_loosen_the_security_section() {
    let conf = conf();
    let security = conf["app"]["security"].as_object().expect("`app.security`");
    let keys: Vec<&str> = security.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["csp"],
        "capabilities inline, devCsp, assetProtocol, pattern ou dangerous*"
    );
    let overrides: Vec<String> = fs::read_dir(crate_path("."))
        .expect("ler a pasta do crate")
        .map(|e| {
            e.expect("entrada")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|n| n.starts_with("tauri.") && n != "tauri.conf.json")
        .collect();
    assert!(
        overrides.is_empty(),
        "config por plataforma muda a segurança: {overrides:?}"
    );
}

#[test]
fn the_screen_offers_exactly_the_twelve_limits_the_command_accepts() {
    let js = read("ui/main.js");
    let start = js
        .find("const FIELDS = [")
        .expect("lista FIELDS no main.js");
    let rest = &js[start..];
    let list = &rest[..rest.find("];").expect("fim da lista")];
    // Os nomes são os trechos entre aspas (índices ímpares ao cortar por `"`).
    let names: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(names.len(), 12, "{names:?}");
    assert_eq!(sorted.len(), 12, "nome repetido: {names:?}");
    let refused: Vec<&&str> = names
        .iter()
        .filter(|name| {
            let mut one = serde_json::Map::new();
            one.insert((***name).to_string(), Value::from(5));
            serde_json::from_value::<LimitsInput>(Value::Object(one)).is_err()
        })
        .collect();
    assert!(
        refused.is_empty(),
        "nomes que o Rust não conhece: {refused:?}"
    );
}

#[test]
fn the_real_page_uses_no_html_building_api_remote_url_or_plugin_path() {
    let mut wrong = Vec::new();
    for rel in ["ui/index.html", "ui/main.js"] {
        let src = read(rel);
        let found = forbidden_apis(&src);
        if !found.is_empty() {
            wrong.push(format!("{rel}: {found:?}"));
        }
        if inline_scripts(&src) > 0 {
            wrong.push(format!("{rel}: <script> inline"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_forbidden_api_check_does_match_a_sample_that_uses_them() {
    // Controle positivo: sem ele, o teste da página real passaria com um padrão que nunca casa.
    assert_eq!(forbidden_apis("el.innerHTML = texto;"), ["innerHTML"]);
    assert_eq!(
        forbidden_apis("fetch('https://x'); window.__TAURI__.dialog.open()"),
        ["https://", "__TAURI__.dialog"]
    );
    assert!(forbidden_apis("pre.textContent = reply.text;").is_empty());
    assert_eq!(
        forbidden_apis("new DOMParser(); x.srcdoc = y; javascript:void(0)"),
        ["DOMParser", "srcdoc", "javascript:"]
    );
}

#[test]
fn the_inline_script_check_does_match_a_sample_that_has_one() {
    assert_eq!(inline_scripts("<script>alert(1)</script>"), 1);
    assert_eq!(
        inline_scripts(r#"<script src="a.js"></script><script>x</script>"#),
        1
    );
    assert_eq!(
        inline_scripts(r#"<script src="a.js"></script><script src="b.js"></script>"#),
        0
    );
}

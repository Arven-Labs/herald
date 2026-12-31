//! Contrato de segurança da webview (ADR 0005, T8): CSP, capabilities, comandos registrados e a
//! página. Todos leem os ARQUIVOS REAIS (`tauri.conf.json`, `capabilities/`, `build.rs`, `src/lib.rs`,
//! e do front `../app/index.html`, `../app/src/limits.ts` e `../app/vite.config.ts`): um teste que só
//! casasse numa fixture passaria sobre
//! qualquer configuração. As APIs proibidas no código do front ficam em `app/src/sources.test.ts`. Os
//! valores da CSP vêm da regra de T8 e do `tauri.conf.json` do truthid. **Em `cargo tauri dev` a CSP
//! NÃO vale** (a janela abre o servidor do Vite, e o cabeçalho só sai do protocolo `tauri://`), e o CI
//! nunca embute o `dist`: a CSP de produção só se prova num build com `custom-protocol` (P-12).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use herald_analysis::profile::{
    Audience, Features, Identity, MarketingRecommendations, Positioning, ProblemAndSolution,
};
use herald_analysis::{Basis, Language, MarketingPack, ProductProfile, Statement, Style};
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
fn the_only_capability_grants_just_the_app_commands_to_the_main_window() {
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
        serde_json::json!([
            "allow-import-folder",
            "allow-list-projects",
            "allow-open-project",
            "allow-remove-project",
            "allow-get-provider",
            "allow-save-provider",
            "allow-set-api-key",
            "allow-clear-api-key",
            "allow-preview-profile",
            "allow-generate-profile",
            "allow-regenerate-section",
            "allow-load-profile",
            "allow-save-profile",
            "allow-generate-marketing",
            "allow-export-marketing",
            "allow-capture-page"
        ])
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
fn the_app_manifest_lists_exactly_the_commands_the_capability_allows() {
    let build = read("build.rs");
    // `rustfmt` quebra a lista em linhas: compara sem espaços.
    let squeezed: String = build.split_whitespace().collect();
    assert!(
        squeezed.contains(
            r#".commands(&["import_folder","list_projects","open_project","remove_project","get_provider","save_provider","set_api_key","clear_api_key","preview_profile","generate_profile","regenerate_section","load_profile","save_profile","generate_marketing","export_marketing","capture_page",])"#
        ),
        "sem o AppManifest o Tauri não confere o ACL dos comandos do app:\n{build}"
    );
}

#[test]
fn the_data_folder_follows_the_identifier_so_it_must_not_be_renamed() {
    // `app_data_dir()` deriva do `identifier`: renomeá-lo deixa o `projects.db` órfão, em silêncio
    // (ADR 0008, Consequências). Mudar o identifier é decisão com migração do arquivo, não um ajuste.
    assert_eq!(conf()["identifier"], "dev.arvenlabs.herald");
}

#[test]
fn both_lockfiles_pin_the_same_libsqlite3_sys() {
    // A raiz e o `src-tauri` têm locks separados, e o `rusqlite` fixa `=` mas o `libsqlite3-sys` vem
    // por `^`: atualizar um lock sem o outro compilaria dois SQLites diferentes (P-13 7).
    fn version(lock: &str) -> Option<String> {
        let at = lock.find("name = \"libsqlite3-sys\"\n")?;
        let rest = &lock[at..];
        let line = rest.lines().nth(1)?;
        line.strip_prefix("version = \"")
            .and_then(|v| v.strip_suffix('"'))
            .map(str::to_string)
    }
    let own = version(&read("Cargo.lock"));
    let root = version(&read("../Cargo.lock"));
    assert!(own.is_some(), "o lock do src-tauri não traz libsqlite3-sys");
    assert_eq!(own, root);
}

#[test]
fn only_the_expected_commands_are_registered_with_the_webview() {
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
    assert_eq!(
        listed,
        [
            "import_folder",
            "list_projects",
            "open_project",
            "remove_project",
            "get_provider",
            "save_provider",
            "set_api_key",
            "clear_api_key",
            "preview_profile",
            "generate_profile",
            "regenerate_section",
            "load_profile",
            "save_profile",
            "generate_marketing",
            "export_marketing",
            "capture_page"
        ]
    );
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

/// Os campos que `LimitsInput` aceita, lidos do PRÓPRIO serde: com `deny_unknown_fields`, um campo
/// desconhecido devolve "unknown field `x`, expected one of `a`, `b`, ...". Isso cobre `rename`,
/// visibilidade e atributos, que um recorte de texto do `lib.rs` não veria. Limites (por leitura do
/// `serde_derive` 1.0.230, não compilado): `#[serde(alias)]` entra como um nome a mais (o teste cai
/// pelo tamanho) e `flatten` some com a lista (cai pelo `panic` abaixo).
fn limits_input_fields() -> Vec<String> {
    let err = serde_json::from_value::<LimitsInput>(serde_json::json!({ "__unknown": 1 }))
        .expect_err("`deny_unknown_fields` precisa recusar um campo desconhecido")
        .to_string();
    let list = err.split("expected one of").nth(1).unwrap_or_else(|| {
        panic!("o erro do serde mudou de formato (ou `LimitsInput` ganhou `flatten`): {err}")
    });
    list.split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// Os nomes da lista `FIELDS` de `app/src/limits.ts`, na ordem em que estão escritos.
fn front_fields() -> Vec<String> {
    let ts = read("../app/src/limits.ts");
    let start = ts
        .find("export const FIELDS")
        .expect("`FIELDS` em app/src/limits.ts");
    let rest = &ts[start..];
    let rest = &rest[rest.find("= [").expect("abre a lista") + 2..];
    let list = &rest[..rest.find(']').expect("fecha a lista")];
    // Os nomes são os trechos entre aspas (índices ímpares ao cortar por `"`).
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

#[test]
fn the_screen_offers_exactly_the_limits_the_command_accepts() {
    // Conjunto exato nos dois sentidos: um campo renomeado OU acrescentado no Rust sem a tela (ou o
    // contrário) derruba este teste, em vez de só aparecer quando alguém preenche o campo.
    let rust = limits_input_fields();
    let front = front_fields();
    assert_eq!(rust.len(), 12, "{rust:?}");
    let mut rust_sorted = rust.clone();
    rust_sorted.sort_unstable();
    let mut front_sorted = front.clone();
    front_sorted.sort_unstable();
    assert_eq!(front_sorted, rust_sorted, "tela: {front:?}, Rust: {rust:?}");
    let mut deduped = front_sorted.clone();
    deduped.dedup();
    assert_eq!(deduped.len(), 12, "nome repetido: {front:?}");
    let refused: Vec<&String> = front
        .iter()
        .filter(|name| {
            let mut one = serde_json::Map::new();
            one.insert((*name).clone(), Value::from(5));
            serde_json::from_value::<LimitsInput>(Value::Object(one)).is_err()
        })
        .collect();
    assert!(
        refused.is_empty(),
        "nomes que o Rust não conhece: {refused:?}"
    );
}

/// Um perfil montado como literal: campo novo no Rust quebra a compilação aqui.
fn sample_profile() -> ProductProfile {
    let one = || Statement {
        text: "x".to_string(),
        basis: Basis::Confirmed,
    };
    ProductProfile {
        identity: Identity {
            product_name: one(),
            short_description: one(),
            detailed_description: one(),
            product_category: one(),
        },
        problem_and_solution: ProblemAndSolution {
            main_problem: one(),
            proposed_solution: one(),
            main_use_cases: Vec::new(),
        },
        features: Features {
            main_features: Vec::new(),
            secondary_features: Vec::new(),
            most_marketable_features: Vec::new(),
        },
        audience: Audience {
            target_audience: one(),
            customer_profiles: Vec::new(),
            user_pain_points: Vec::new(),
        },
        positioning: Positioning {
            differentiators: Vec::new(),
            evidenced_advantages: Vec::new(),
            suggested_positioning: one(),
            marketing_angles: Vec::new(),
        },
        marketing_recommendations: MarketingRecommendations {
            advertising_approaches: Vec::new(),
            content_themes: Vec::new(),
            features_to_promote_first: Vec::new(),
        },
    }
}

/// Os pares `secao.campo` que o Rust serializa.
fn rust_profile_fields() -> BTreeSet<String> {
    let value = serde_json::to_value(sample_profile()).expect("serializa o perfil");
    let sections = value.as_object().expect("objeto");
    sections
        .iter()
        .flat_map(|(section, fields)| {
            let fields = fields.as_object().expect("seção é objeto");
            fields.keys().map(move |field| format!("{section}.{field}"))
        })
        .collect()
}

/// As três origens como o Rust as serializa. O `match` obriga a tratar uma variante nova.
fn rust_bases() -> BTreeSet<String> {
    fn next(basis: Basis) -> Option<Basis> {
        match basis {
            Basis::Confirmed => Some(Basis::Inferred),
            Basis::Inferred => Some(Basis::Assumption),
            Basis::Assumption => None,
        }
    }
    std::iter::successors(Some(Basis::Confirmed), |basis| next(*basis))
        .map(|basis| {
            let value = serde_json::to_value(basis).expect("serializa a origem");
            value.as_str().expect("texto").to_string()
        })
        .collect()
}

/// As linhas do objeto `name` de `app/src/profile.ts`, da abertura até o `};`.
fn front_object(name: &str) -> Vec<String> {
    let ts = read("../app/src/profile.ts");
    let opening = format!("export const {name}");
    ts.lines()
        .skip_while(|line| !line.starts_with(&opening))
        .skip(1)
        .take_while(|line| *line != "};")
        .map(str::to_string)
        .collect()
}

/// A chave de uma linha `<recuo>chave: ...`, só com o recuo exato pedido.
fn key_at(line: &str, indent: usize) -> Option<&str> {
    let rest = line.get(indent..)?;
    if !line[..indent].trim().is_empty() || rest.starts_with(' ') {
        return None;
    }
    rest.split_once(':').map(|(key, _)| key)
}

#[test]
fn the_screen_labels_exactly_the_profile_fields_and_bases_the_command_returns() {
    let rust = rust_profile_fields();
    assert_eq!(rust.len(), 20, "{rust:?}");
    let mut section = "";
    let lines = front_object("FIELD_LABELS");
    let mut front = BTreeSet::new();
    for line in &lines {
        if let Some(name) = key_at(line, 2) {
            section = name;
        } else if let Some(field) = key_at(line, 4) {
            front.insert(format!("{section}.{field}"));
        }
    }
    assert_eq!(front, rust);
    // As seções que o `regenerate_section` aceita são as do perfil que a tela rotula.
    let sections: BTreeSet<&str> = herald_analysis::Section::ALL
        .into_iter()
        .map(herald_analysis::Section::key)
        .collect();
    let labelled: BTreeSet<&str> = front.iter().filter_map(|f| f.split('.').next()).collect();
    assert_eq!(sections, labelled);

    let bases: BTreeSet<String> = front_object("BASIS_LABELS")
        .iter()
        .filter_map(|line| key_at(line, 2))
        .map(str::to_string)
        .collect();
    assert_eq!(rust_bases().len(), 3);
    assert_eq!(bases, rust_bases());
}

#[test]
fn the_screen_keeps_the_profile_field_order_and_error_texts_of_the_command() {
    let mut section = String::new();
    let mut ordered = Vec::new();
    for line in front_object("FIELD_LABELS") {
        if let Some(name) = key_at(&line, 2) {
            section = name.to_string();
        } else if let Some(field) = key_at(&line, 4) {
            ordered.push(format!("{section}.{field}"));
        }
    }
    let expected: Vec<String> = [
        "identity.product_name",
        "identity.short_description",
        "identity.detailed_description",
        "identity.product_category",
        "problem_and_solution.main_problem",
        "problem_and_solution.proposed_solution",
        "problem_and_solution.main_use_cases",
        "features.main_features",
        "features.secondary_features",
        "features.most_marketable_features",
        "audience.target_audience",
        "audience.customer_profiles",
        "audience.user_pain_points",
        "positioning.differentiators",
        "positioning.evidenced_advantages",
        "positioning.suggested_positioning",
        "positioning.marketing_angles",
        "marketing_recommendations.advertising_approaches",
        "marketing_recommendations.content_themes",
        "marketing_recommendations.features_to_promote_first",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    assert_eq!(ordered, expected);

    let ts = read("../app/src/profile.ts");
    for (variant, reason) in [
        (
            herald_analysis::ProfileError::Empty("campo".to_string()),
            "texto vazio",
        ),
        (
            herald_analysis::ProfileError::InvalidChar("campo".to_string()),
            "contém caractere inválido",
        ),
    ] {
        assert_eq!(
            variant.to_string(),
            format!("perfil inválido (campo): {reason}")
        );
        for template in [
            format!("`perfil inválido (${{at}}): {reason}`"),
            format!("`perfil inválido (${{at}}[${{index}}]): {reason}`"),
        ] {
            assert!(ts.contains(&template), "profile.ts não tem {template:?}");
        }
    }
}

#[test]
fn the_screen_uses_the_profile_byte_ceiling_and_text_of_the_command() {
    assert_eq!(herald_analysis::MAX_PROFILE_BYTES, 1024 * 1024);
    let ts = read("../app/src/profile.ts");
    assert!(
        ts.contains("export const MAX_PROFILE_BYTES = 1024 * 1024;"),
        "profile.ts não tem o teto de 1 MiB do Rust"
    );
    assert!(
        ts.contains("\"perfil acima do teto de 1 MiB (1048576 bytes); reduza o texto\""),
        "profile.ts não tem o texto do teto com o valor em bytes"
    );
}

/// As chaves de um objeto plano de `profile.ts`.
fn front_keys(name: &str) -> BTreeSet<String> {
    front_object(name)
        .iter()
        .filter_map(|line| key_at(line, 2))
        .map(|key| key.trim_matches('"').to_string())
        .collect()
}

fn wire<T: serde::Serialize>(value: T) -> String {
    let value = serde_json::to_value(value).expect("serializa");
    value.as_str().expect("texto").to_string()
}

#[test]
fn the_screen_offers_exactly_the_languages_styles_and_groups_the_command_knows() {
    // Os `match` obrigam a tratar uma variante nova.
    fn next_language(language: Language) -> Option<Language> {
        match language {
            Language::PtBr => Some(Language::En),
            Language::En => None,
        }
    }
    fn next_style(style: Style) -> Option<Style> {
        match style {
            Style::Technical => Some(Style::Benefit),
            Style::Benefit => Some(Style::Problem),
            Style::Problem => Some(Style::DirectResponse),
            Style::DirectResponse => Some(Style::Educational),
            Style::Educational => Some(Style::Minimalist),
            Style::Minimalist => None,
        }
    }
    let languages: BTreeSet<String> =
        std::iter::successors(Some(Language::PtBr), |l| next_language(*l))
            .map(wire)
            .collect();
    let styles: BTreeSet<String> =
        std::iter::successors(Some(Style::Technical), |s| next_style(*s))
            .map(wire)
            .collect();
    let empty = MarketingPack {
        headlines: Vec::new(),
        subheadlines: Vec::new(),
        short_descriptions: Vec::new(),
        long_descriptions: Vec::new(),
        ads: Vec::new(),
        captions: Vec::new(),
        calls_to_action: Vec::new(),
        features: Vec::new(),
        slogans: Vec::new(),
    };
    let groups: BTreeSet<String> = serde_json::to_value(&empty)
        .expect("serializa")
        .as_object()
        .expect("objeto")
        .keys()
        .cloned()
        .collect();
    assert_eq!((languages.len(), styles.len(), groups.len()), (2, 6, 9));
    assert_eq!(front_keys("LANGUAGE_LABELS"), languages);
    assert_eq!(front_keys("STYLE_LABELS"), styles);
    assert_eq!(front_keys("PACK_LABELS"), groups);
}

#[test]
fn the_global_tauri_object_is_not_exposed_to_the_page() {
    // O front importa `@tauri-apps/api/core`, então o objeto global `window.__TAURI__` não faz falta
    // e sai da página. Limite dito: o `@tauri-apps/api` chama `window.__TAURI_INTERNALS__`, que o
    // Tauri injeta sempre; o controle real do que a página alcança é o ACL (`tests/acl.rs`).
    let conf = conf();
    let value = &conf["app"]["withGlobalTauri"];
    assert!(
        value.is_null() || *value == Value::Bool(false),
        "`app.withGlobalTauri` = {value}"
    );
}

#[test]
fn the_page_comes_from_the_local_build_or_the_loopback_dev_server_only() {
    // O Tauri trata como "local" (com o IPC liberado pela capability) a origem do `devUrl` e um
    // `frontendDist` em forma de URL: um host remoto em qualquer dos dois daria o IPC a uma página
    // remota. Os dois ficam presos: pasta relativa e servidor de dev no loopback.
    let conf = conf();
    let dist = conf["build"]["frontendDist"]
        .as_str()
        .expect("frontendDist");
    assert!(
        dist.starts_with("../") && !dist.contains("://"),
        "`build.frontendDist` precisa ser uma pasta, não uma URL: {dist}"
    );
    let dev = conf["build"]["devUrl"].as_str().expect("devUrl");
    let port = dev
        .strip_prefix("http://localhost:")
        .unwrap_or_else(|| panic!("`build.devUrl` precisa ser http://localhost:<porta>: {dev}"));
    assert!(
        !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()),
        "porta do `build.devUrl`: {dev}"
    );
    // A mesma porta que o Vite escuta, lida DENTRO do bloco `server: { ... }` (um `port:` de `hmr` ou
    // de `preview` não conta), com `strictPort` (ocupada, ele não sobe em outra).
    let vite = read("../app/vite.config.ts");
    let server = vite
        .split("server: {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("bloco `server: { ... }` em vite.config.ts");
    assert!(
        server.contains(&format!("port: {port},")) && server.contains("strictPort: true"),
        "o `devUrl` ({dev}) e o `server.port` do vite.config.ts precisam ser a mesma porta: {server}"
    );
    // Porta própria: 1420 e 1421 são do nodus e do warden, 1425 e 1426 do truthid, 1430 do anchor.
    assert!(
        !["1420", "1421", "1425", "1426", "1430"].contains(&port),
        "porta já usada por outro projeto do workspace: {port}"
    );
}

#[test]
fn the_real_page_has_no_inline_script() {
    // Script inline pediria `unsafe-inline` na CSP. As APIs proibidas do código do front são
    // conferidas por `app/src/sources.test.ts`, que lê os arquivos reais do front.
    assert_eq!(inline_scripts(&read("../app/index.html")), 0);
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

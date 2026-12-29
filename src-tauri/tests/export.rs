//! Contrato do export na casca (ADR 0014, fatia 6b): o que acontece antes e depois do seletor.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use herald_analysis::{ExportError, Language, Style};
use herald_app_lib::export::{
    export_marketing_with, failed_text, ExportGuard, EXPORT_FAILED, EXPORT_INVALID, EXPORT_SECRET,
    EXPORT_TITLE,
};
use serde_json::{json, Value};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "herald-shell-export-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("pasta temporária");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn pack(item: &str) -> Value {
    let keys = [
        "headlines",
        "subheadlines",
        "short_descriptions",
        "long_descriptions",
        "ads",
        "captions",
        "calls_to_action",
        "features",
        "slogans",
    ];
    let mut pack = json!({});
    for key in keys {
        pack[key] = json!([item]);
    }
    pack
}

fn export(pack: Value, destination: Option<&Path>) -> (Result<Option<String>, String>, bool) {
    export_with_profile(pack, Value::Null, destination)
}

fn profile(description: &str) -> Value {
    let claim = |text: &str| json!({ "text": text, "basis": "assumption" });
    let list = || json!([claim("item")]);
    json!({
        "identity": {
            "product_name": claim("Loja"),
            "short_description": claim(description),
            "detailed_description": claim("detalhada"),
            "product_category": claim("categoria"),
        },
        "problem_and_solution": {
            "main_problem": claim("problema"),
            "proposed_solution": claim("solução"),
            "main_use_cases": list(),
        },
        "features": {
            "main_features": list(),
            "secondary_features": list(),
            "most_marketable_features": list(),
        },
        "audience": {
            "target_audience": claim("alvo"),
            "customer_profiles": list(),
            "user_pain_points": list(),
        },
        "positioning": {
            "differentiators": list(),
            "evidenced_advantages": list(),
            "suggested_positioning": claim("sugerido"),
            "marketing_angles": list(),
        },
        "marketing_recommendations": {
            "advertising_approaches": list(),
            "content_themes": list(),
            "features_to_promote_first": list(),
        },
    })
}

#[test]
fn the_profile_is_written_when_the_screen_sends_it() {
    let destination = TempDir::new();
    let (got, _) = export_with_profile(pack("um"), profile("curta"), Some(&destination.0));
    got.expect("exportar").expect("caminho");
    let written = destination
        .0
        .join("marketing/campaign-001/profile/product-profile.json");
    let written = fs::read_to_string(written).expect("perfil gravado");
    let written: Value = serde_json::from_str(&written).expect("json");
    assert_eq!(written, profile("curta"));
}

#[test]
fn without_a_profile_there_is_no_profile_folder() {
    let destination = TempDir::new();
    let (got, _) = export(pack("um"), Some(&destination.0));
    got.expect("exportar").expect("caminho");
    let campaign = destination.0.join("marketing/campaign-001");
    assert!(campaign.join("campaign-info.json").exists());
    assert!(!campaign.join("profile").exists());
}

#[test]
fn a_secret_in_an_assumption_refuses_everything_before_the_picker_opens() {
    let token = format!("ghp_{}", "a1".repeat(18));
    let destination = TempDir::new();
    let (got, asked) = export_with_profile(pack("um"), profile(&token), Some(&destination.0));
    assert_eq!(
        got,
        Err(
            "o perfil tem um trecho que parece segredo (chave, token ou senha); nada foi gravado. Desmarque a caixa do perfil para exportar só os textos"
                .to_string()
        )
    );
    assert!(!asked, "o seletor não pode abrir");
    assert!(!destination.0.join("marketing").exists());
}

/// A tela esconde essa recusa quando os textos mudam, e a reconhece pelo texto.
#[test]
fn the_screen_compares_with_the_same_secret_text() {
    let api = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/api.ts"))
        .expect("app/src/api.ts");
    assert!(api.contains(&format!("\"{EXPORT_SECRET}\"")));
}

fn export_with_profile(
    pack: Value,
    profile: Value,
    destination: Option<&Path>,
) -> (Result<Option<String>, String>, bool) {
    let asked = Cell::new(false);
    let got = export_marketing_with(
        &ExportGuard::default(),
        "Loja",
        Language::En,
        Style::Benefit,
        pack,
        profile,
        || {
            asked.set(true);
            destination.map(Path::to_path_buf)
        },
    );
    (got, asked.get())
}

#[test]
fn the_texts_on_screen_are_the_ones_the_owner_approved() {
    assert_eq!(EXPORT_TITLE, "Escolha a pasta para exportar os textos");
    assert_eq!(
        EXPORT_INVALID,
        "os textos a exportar não estão no formato esperado; nada foi gravado. Gere os textos de novo"
    );
    assert_eq!(
        EXPORT_FAILED,
        "não foi possível gravar os textos nessa pasta; escolha outra e tente de novo"
    );
}

#[test]
fn a_failure_names_the_incomplete_folder_only_when_there_is_one() {
    assert_eq!(failed_text(&ExportError { folder: None }), EXPORT_FAILED);
    let folder = Some(PathBuf::from("/x/a\u{202e}b/marketing/campaign-001"));
    assert_eq!(
        failed_text(&ExportError { folder }),
        "não foi possível gravar os textos nessa pasta; escolha outra e tente de novo. A pasta \u{2068}/x/a\\u{202e}b/marketing/campaign-001\u{2069} ficou incompleta e pode ser apagada"
    );
}

#[test]
fn bidi_letters_in_the_incomplete_folder_stay_inside_the_isolate() {
    let folder = Some(PathBuf::from(
        "/x/\u{2068}שלום\u{202e}\u{2066}\u{2069}/marketing/campaign-001",
    ));
    let text = failed_text(&ExportError { folder });
    assert_eq!(
        text,
        "não foi possível gravar os textos nessa pasta; escolha outra e tente de novo. A pasta \u{2068}/x/\\u{2068}שלום\\u{202e}\\u{2066}\\u{2069}/marketing/campaign-001\u{2069} ficou incompleta e pode ser apagada"
    );
    assert_eq!(
        text.matches('\u{2068}').count(),
        1,
        "só o isolado da mensagem"
    );
    assert_eq!(text.matches('\u{2069}').count(), 1);
}

#[test]
fn a_pack_outside_the_shape_is_refused_before_the_picker_opens() {
    let mut extra = pack("um");
    extra["outra"] = json!([]);
    let mut wrong = Vec::new();
    for (label, bad) in [
        ("chave a mais", extra),
        ("invisível", pack("a\u{202e}b")),
        ("não é objeto", json!("texto")),
    ] {
        let (got, asked) = export(bad, None);
        if got != Err(EXPORT_INVALID.to_string()) || asked {
            wrong.push(format!("{label}: {got:?}, seletor aberto: {asked}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn cancelling_the_picker_writes_nothing() {
    let (got, asked) = export(pack("um"), None);
    assert!(asked, "o seletor tem de abrir");
    assert_eq!(got, Ok(None));
}

#[test]
fn a_success_returns_the_new_folder_escaped_for_the_screen() {
    let destination = TempDir::new();
    let hostile = destination.0.join("pasta\u{202e}x");
    fs::create_dir(&hostile).expect("pasta");
    let (got, _) = export(pack("um"), Some(&hostile));
    let shown = got.expect("exportar").expect("caminho");
    assert!(
        shown.ends_with("pasta\\u{202e}x/marketing/campaign-001"),
        "{shown}"
    );
    let info = fs::read_to_string(hostile.join("marketing/campaign-001/campaign-info.json"))
        .expect("info");
    let info: Value = serde_json::from_str(&info).expect("json");
    assert_eq!(info["language"], "en");
    assert_eq!(info["style"], "benefit");
    assert_eq!(info["product_name"], "Loja");
}

#[test]
fn a_folder_that_refuses_writing_says_how_to_go_on() {
    let destination = TempDir::new();
    fs::set_permissions(&destination.0, fs::Permissions::from_mode(0o500)).expect("chmod");
    let (got, _) = export(pack("um"), Some(&destination.0));
    assert_eq!(got, Err(EXPORT_FAILED.to_string()));
}

#[test]
fn a_second_export_while_one_is_open_does_not_open_another_picker() {
    let guard = ExportGuard::default();
    let held = guard.try_acquire().expect("livre");
    let asked = Cell::new(false);
    let run = |asked: &Cell<bool>| {
        export_marketing_with(
            &guard,
            "Loja",
            Language::En,
            Style::Benefit,
            pack("um"),
            Value::Null,
            || {
                asked.set(true);
                None
            },
        )
    };
    assert_eq!(
        run(&asked),
        Err("já há uma exportação aberta; termine-a ou cancele-a e tente de novo".to_string())
    );
    assert!(!asked.get(), "não abre um segundo seletor");
    drop(held);
    assert_eq!(run(&asked), Ok(None));
    assert!(asked.get(), "livre de novo, o seletor abre");
}

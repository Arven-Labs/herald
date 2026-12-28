//! Contrato do export dos textos (ADR 0014, fatia 6b): o que é gravado, onde, e o que se recusa.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use herald_analysis::{export_campaign, CampaignInfo, ExportError, Language, MarketingPack, Style};
use herald_core::limits::Limits;
use herald_core::scan::{collect, Decision, Reason};
use serde_json::{json, Value};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "herald-export-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("pasta temporária");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

const REFUSED: Result<PathBuf, ExportError> = Err(ExportError { folder: None });

fn texts(items: &[&str]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

fn pack() -> MarketingPack {
    MarketingPack {
        headlines: texts(&["título"]),
        subheadlines: texts(&["subtítulo"]),
        short_descriptions: texts(&["curta"]),
        long_descriptions: texts(&["longa\ncom duas linhas"]),
        ads: texts(&["anúncio"]),
        captions: texts(&["legenda"]),
        calls_to_action: texts(&["chamada"]),
        features: texts(&["função"]),
        slogans: texts(&["slogan"]),
    }
}

fn export(destination: &Path, name: &str, pack: &MarketingPack) -> Result<PathBuf, ExportError> {
    let info = CampaignInfo {
        product_name: name,
        language: Language::PtBr,
        style: Style::Technical,
    };
    export_campaign(destination, &info, pack)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("listar")
        .map(|entry| {
            entry
                .expect("entrada")
                .file_name()
                .into_string()
                .expect("nome")
        })
        .collect();
    names.sort();
    names
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ler")
}

fn info_of(folder: &Path) -> Value {
    serde_json::from_str(&read(&folder.join("campaign-info.json"))).expect("json")
}

#[test]
fn writes_campaign_info_and_one_file_per_non_empty_group() {
    let destination = TempDir::new();
    let mut without_slogans = pack();
    without_slogans.slogans.clear();
    let folder = export(destination.path(), "Loja da Ana", &without_slogans).expect("exportar");

    assert_eq!(folder, destination.path().join("marketing/campaign-001"));
    assert_eq!(names(&folder), ["campaign-info.json", "copies"]);
    assert_eq!(
        names(&folder.join("copies")),
        [
            "ads.md",
            "calls-to-action.md",
            "captions.md",
            "features.md",
            "headlines.md",
            "long-descriptions.md",
            "short-descriptions.md",
            "subheadlines.md",
        ]
    );
    // Cada grupo no seu arquivo.
    let wrong: Vec<String> = [
        ("headlines", "título"),
        ("subheadlines", "subtítulo"),
        ("short-descriptions", "curta"),
        ("long-descriptions", "longa\ncom duas linhas"),
        ("ads", "anúncio"),
        ("captions", "legenda"),
        ("calls-to-action", "chamada"),
        ("features", "função"),
    ]
    .into_iter()
    .filter(|(file, text)| {
        read(&folder.join(format!("copies/{file}.md"))) != format!("```\n{text}\n```\n")
    })
    .map(|(file, _)| file.to_string())
    .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(
        info_of(&folder),
        json!({
            "product_name": "Loja da Ana",
            "language": "pt-BR",
            "style": "technical",
            "ai_generated": true,
        })
    );
}

/// O Markdown não interpreta o que veio da IA (ADR 0005, T3).
#[test]
fn every_text_stays_whole_inside_a_longer_fence() {
    let destination = TempDir::new();
    let mut hostile = pack();
    hostile.headlines = texts(&[
        "<img src=x onerror=1>",
        "![](https://h/?q=1)\n---",
        "tem ``` três",
        "````quatro````",
    ]);
    let folder = export(destination.path(), "Loja", &hostile).expect("exportar");
    assert_eq!(
        read(&folder.join("copies/headlines.md")),
        "```\n<img src=x onerror=1>\n```\n\n```\n![](https://h/?q=1)\n---\n```\n\n````\ntem ``` três\n````\n\n`````\n````quatro````\n`````\n"
    );
}

#[test]
fn a_second_export_makes_a_new_folder_and_leaves_the_first_alone() {
    let destination = TempDir::new();
    let first = export(destination.path(), "Loja", &pack()).expect("primeira");
    let mut changed = pack();
    changed.headlines = texts(&["outro"]);
    let second = export(destination.path(), "Loja", &changed).expect("segunda");
    assert_eq!(second, destination.path().join("marketing/campaign-002"));
    assert_eq!(
        read(&first.join("copies/headlines.md")),
        "```\ntítulo\n```\n"
    );
    assert_eq!(
        read(&second.join("copies/headlines.md")),
        "```\noutro\n```\n"
    );
}

#[test]
fn marketing_that_is_a_link_or_a_file_is_refused_and_nothing_is_written() {
    let linked = TempDir::new();
    let outside = TempDir::new();
    symlink(outside.path(), linked.path().join("marketing")).expect("link");
    assert_eq!(export(linked.path(), "Loja", &pack()), REFUSED);
    assert_eq!(names(outside.path()), Vec::<String>::new());

    let filed = TempDir::new();
    fs::write(filed.path().join("marketing"), "antes").expect("arquivo");
    assert_eq!(export(filed.path(), "Loja", &pack()), REFUSED);
    assert_eq!(read(&filed.path().join("marketing")), "antes");
}

#[test]
fn a_taken_campaign_name_is_skipped_without_being_followed() {
    let destination = TempDir::new();
    let outside = TempDir::new();
    let marketing = destination.path().join("marketing");
    fs::create_dir(&marketing).expect("marketing");
    fs::write(marketing.join("campaign-001"), "antes").expect("arquivo");
    symlink(outside.path().join("nada"), marketing.join("campaign-002")).expect("link");

    let folder = export(destination.path(), "Loja", &pack()).expect("exportar");
    assert_eq!(folder, marketing.join("campaign-003"));
    assert_eq!(read(&marketing.join("campaign-001")), "antes");
    assert_eq!(names(outside.path()), Vec::<String>::new());
}

#[test]
fn a_folder_that_refuses_writing_is_reported_without_a_campaign_folder() {
    let destination = TempDir::new();
    fs::set_permissions(destination.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
    // Premissa: quem roda os testes não passa por cima das permissões.
    assert!(fs::create_dir(destination.path().join("x")).is_err());
    assert_eq!(export(destination.path(), "Loja", &pack()), REFUSED);
}

#[test]
fn a_name_that_could_not_be_shared_is_left_out() {
    let token = format!("ghp_{}", "a1B2".repeat(9));
    let long = "x".repeat(201);
    let mut wrong = Vec::new();
    for name in [
        "Lo\u{202e}ja",
        "Lo\u{200b}ja",
        "",
        long.as_str(),
        token.as_str(),
    ] {
        let destination = TempDir::new();
        match export(destination.path(), name, &pack()) {
            Ok(folder) => {
                let info = info_of(&folder);
                if info.get("product_name").is_some() || info.get("language").is_none() {
                    wrong.push(format!("{name:?}: {info}"));
                }
            }
            Err(error) => wrong.push(format!("{name:?}: {error:?}")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    let destination = TempDir::new();
    let limit = "x".repeat(200);
    let folder = export(destination.path(), &limit, &pack()).expect("exportar");
    assert_eq!(info_of(&folder)["product_name"], limit.as_str());
}

/// O que o export grava dentro do próprio repositório não volta à análise (P-19). É este teste que
/// une os nomes do export à regra do `herald-core`.
#[test]
fn texts_exported_into_the_repository_are_not_collected_again() {
    let repo = TempDir::new();
    fs::write(repo.path().join("README.md"), "# Loja").expect("readme");
    let docs = repo.path().join("docs");
    fs::create_dir(&docs).expect("docs");
    export(&docs, "Loja", &pack()).expect("primeira campanha");
    export(&docs, "Loja", &pack()).expect("segunda campanha");

    let got = collect(repo.path(), &Limits::default()).expect("a raiz é válida");

    let ignored = got
        .scan()
        .entries()
        .iter()
        .filter(|e| e.decision() == Decision::Ignored(Reason::HeraldExport))
        .count();
    assert_eq!(ignored, 18, "{:?}", got.scan().entries());
    let collected: Vec<&[u8]> = got.contents().iter().map(|c| c.path()).collect();
    assert_eq!(collected, vec![b"README.md".as_slice()]);
}

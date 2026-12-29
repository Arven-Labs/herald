//! Export dos textos de marketing e, a pedido, do perfil do produto para uma pasta escolhida (SPEC
//! §5.7, ADR 0014). Os dois vieram da IA e a pasta pode ser a do próprio repositório importado: os
//! nomes são fixos, a gravação é relativa a pastas já abertas, sem seguir link, e nada é
//! sobrescrito nem apagado.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};

use herald_core::escape::is_invisible;
use herald_core::secrets::contains_secret_content;
use rustix::fs::{mkdirat, open, openat, Mode, OFlags};
use rustix::io::Errno;
use serde::Serialize;
use serde_json::Value;

use crate::marketing::{item_ok, Language, MarketingPack, Style};
use crate::profile::ProductProfile;

/// Teto do nome do produto no `campaign-info.json`, em bytes.
const MAX_NAME_BYTES: usize = 200;
/// Último `campaign-NNN` tentado. Três dígitos: o scan do `herald-core` (`campaign.rs`) só
/// reconhece o export assim.
const MAX_CAMPAIGNS: u16 = 999;

/// O que acompanha os textos: os dados do `campaign-info.json` e, a pedido, o perfil.
#[derive(Debug, Clone, Copy)]
pub struct CampaignInfo<'a> {
    pub product_name: &'a str,
    pub language: Language,
    pub style: Style,
    /// O perfil que vai junto, se a pessoa pediu.
    pub profile: Option<ShareableProfile<'a>>,
}

/// O perfil que pode ir para uma pasta compartilhada: só existe depois da varredura de segredo.
#[derive(Debug, Clone, Copy)]
pub struct ShareableProfile<'a>(&'a ProductProfile);

impl<'a> ShareableProfile<'a> {
    /// `None` se alguma string do perfil parece segredo (heurística, uma string por vez).
    #[must_use]
    pub fn new(profile: &'a ProductProfile) -> Option<Self> {
        let value = serde_json::to_value(profile).ok()?;
        (!has_secret(&value)).then_some(Self(profile))
    }
}

/// Não se vê na tela: a tabela do `herald-core` mais os separadores e as anotações que ela não
/// cobre.
fn is_hidden(c: char) -> bool {
    is_invisible(c) || matches!(c, '\u{2028}' | '\u{2029}' | '\u{fff9}'..='\u{fffb}')
}

/// Todas as strings, para um campo novo do perfil entrar sozinho. Olha também o texto sem o que
/// não se vê, que no meio de um token o esconderia do padrão. A quebra de linha e o tab ficam: sem
/// eles, a palavra vizinha colaria no token.
fn has_secret(value: &Value) -> bool {
    match value {
        Value::String(text) => {
            let seen: String = text
                .chars()
                .filter(|&c| matches!(c, '\n' | '\r' | '\t') || !(is_hidden(c) || c.is_control()))
                .collect();
            contains_secret_content(text) || contains_secret_content(&seen)
        }
        Value::Array(items) => items.iter().any(has_secret),
        Value::Object(map) => map.values().any(has_secret),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// O perfil em JSON, com invisíveis e controles como `\uXXXX`: quem abre o arquivo os vê, e quem
/// o lê como JSON recebe o mesmo texto. Uma quebra de linha crua só existe na indentação.
fn profile_json(profile: &ProductProfile) -> io::Result<String> {
    let pretty = serde_json::to_string_pretty(profile)?;
    let mut json = String::with_capacity(pretty.len() + 1);
    for c in pretty.chars() {
        if c != '\n' && (c.is_control() || is_hidden(c)) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                // Escrever numa `String` não falha.
                let _ = write!(json, "\\u{unit:04x}");
            }
        } else {
            json.push(c);
        }
    }
    json.push('\n');
    Ok(json)
}

/// A exportação falhou; `folder` é a pasta nova que ficou incompleta, se chegou a ser criada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportError {
    pub folder: Option<PathBuf>,
}

/// Momento da gravação, para os testes interferirem entre um passo e outro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
enum Step<'a> {
    /// `campaign-NNN/` acabou de ser criada e ainda não foi aberta.
    CampaignCreated(&'a Path),
    /// `copies/` acabou de ser criada e ainda não foi aberta.
    CopiesCreated(&'a Path),
    /// `profile/` acabou de ser criada e ainda não foi aberta.
    ProfileCreated(&'a Path),
    /// Um arquivo vai ser criado.
    BeforeFile(&'a str),
}

/// Cria `destino/marketing/campaign-NNN/` com os textos, o perfil (se veio) e o
/// `campaign-info.json`, este por último.
///
/// # Errors
/// Pasta que não aceita a gravação, `marketing` que não é pasta de verdade ou falha de E/S.
pub fn export_campaign(
    destination: &Path,
    info: &CampaignInfo<'_>,
    pack: &MarketingPack,
) -> Result<PathBuf, ExportError> {
    export_with(destination, info, pack, &mut |_| Ok(()))
}

fn export_with(
    destination: &Path,
    info: &CampaignInfo<'_>,
    pack: &MarketingPack,
    hook: &mut dyn FnMut(Step<'_>) -> io::Result<()>,
) -> Result<PathBuf, ExportError> {
    let (marketing, name) = new_campaign(destination).map_err(|_| ExportError { folder: None })?;
    let folder = destination.join("marketing").join(&name);
    let filled = hook(Step::CampaignCreated(&folder))
        .and_then(|()| open_dir(&marketing, &name))
        .and_then(|campaign| fill(&campaign, &folder, info, pack, hook));
    match filled {
        Ok(()) => Ok(folder),
        Err(_) => Err(ExportError {
            folder: Some(folder),
        }),
    }
}

/// Abre uma pasta filha de outra já aberta; um link no lugar dela é recusado.
fn open_dir(parent: impl AsFd, name: &str) -> io::Result<OwnedFd> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(openat(parent, name, flags, Mode::empty())?)
}

/// Cria uma subpasta que ainda não existe e a abre; `created` é o momento entre os dois passos.
fn new_dir(
    parent: &OwnedFd,
    name: &str,
    created: Step<'_>,
    hook: &mut dyn FnMut(Step<'_>) -> io::Result<()>,
) -> io::Result<OwnedFd> {
    mkdirat(parent, name, Mode::from_raw_mode(0o755))?;
    hook(created)?;
    open_dir(parent, name)
}

/// Cria a primeira `marketing/campaign-NNN` livre e devolve `marketing` aberta e o nome criado. A
/// abertura da pasta nova fica com quem chama: a partir daqui, toda falha cita a pasta.
fn new_campaign(destination: &Path) -> io::Result<(OwnedFd, String)> {
    // O destino é escolha explícita no seletor: um link aqui é seguido (ADR 0005, T5).
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let root = open(destination, flags, Mode::empty())?;
    let folders = Mode::from_raw_mode(0o755);
    match mkdirat(&root, "marketing", folders) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(error) => return Err(error.into()),
    }
    let marketing = open_dir(&root, "marketing")?;
    for number in 1..=MAX_CAMPAIGNS {
        let name = format!("campaign-{number:03}");
        match mkdirat(&marketing, name.as_str(), folders) {
            Ok(()) => return Ok((marketing, name)),
            Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

/// O que vai no `campaign-info.json`.
#[derive(Serialize)]
struct InfoFile<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    product_name: Option<&'a str>,
    language: Language,
    style: Style,
    ai_generated: bool,
}

fn fill(
    campaign: &OwnedFd,
    folder: &Path,
    info: &CampaignInfo<'_>,
    pack: &MarketingPack,
    hook: &mut dyn FnMut(Step<'_>) -> io::Result<()>,
) -> io::Result<()> {
    let path = folder.join("copies");
    let copies = new_dir(campaign, "copies", Step::CopiesCreated(&path), hook)?;

    // Sem `..`: um grupo novo no pacote não compila até ter o seu arquivo.
    let MarketingPack {
        headlines,
        subheadlines,
        short_descriptions,
        long_descriptions,
        ads,
        captions,
        calls_to_action,
        features,
        slogans,
    } = pack;
    // Nome novo aqui entra também em `herald-core/src/campaign.rs`, senão o texto volta à análise.
    let groups: [(&str, &Vec<String>); 9] = [
        ("headlines.md", headlines),
        ("subheadlines.md", subheadlines),
        ("short-descriptions.md", short_descriptions),
        ("long-descriptions.md", long_descriptions),
        ("ads.md", ads),
        ("captions.md", captions),
        ("calls-to-action.md", calls_to_action),
        ("features.md", features),
        ("slogans.md", slogans),
    ];
    for (name, items) in groups {
        if !items.is_empty() {
            write_new(&copies, name, &markdown(items), hook)?;
        }
    }

    if let Some(ShareableProfile(profile)) = info.profile {
        let path = folder.join("profile");
        mkdirat(campaign, "profile", Mode::from_raw_mode(0o755))?;
        hook(Step::ProfileCreated(&path))?;
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let dir = openat(campaign, "profile", flags, Mode::empty())?;
        write_new(&dir, "product-profile.json", &profile_json(profile)?, hook)?;
    }

    // Por último: uma pasta sem ele ficou incompleta. O nome só sai se poderia ser compartilhado.
    let name = info.product_name;
    let shareable = name.len() <= MAX_NAME_BYTES && item_ok(name) && !contains_secret_content(name);
    let file = InfoFile {
        product_name: shareable.then_some(name),
        language: info.language,
        style: info.style,
        ai_generated: true,
    };
    let mut json = serde_json::to_string_pretty(&file)?;
    json.push('\n');
    write_new(campaign, "campaign-info.json", &json, hook)
}

/// Cada texto num bloco de código, com a cerca maior que qualquer sequência de crases dele: o
/// Markdown não interpreta o que veio da IA (ADR 0005, T3).
fn markdown(items: &[String]) -> String {
    let blocks: Vec<String> = items
        .iter()
        .map(|item| {
            let longest = item.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat(longest.max(2) + 1);
            format!("{fence}\n{item}\n{fence}\n")
        })
        .collect();
    blocks.join("\n")
}

/// Cria um arquivo que ainda não existe e só volta depois do `fsync` do conteúdo. A pasta não é
/// sincronizada: numa queda de energia, a entrada pode se perder (ADR 0014).
fn write_new(
    folder: &OwnedFd,
    name: &str,
    content: &str,
    hook: &mut dyn FnMut(Step<'_>) -> io::Result<()>,
) -> io::Result<()> {
    hook(Step::BeforeFile(name))?;
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut file = File::from(openat(folder, name, flags, Mode::from_raw_mode(0o644))?);
    file.write_all(content.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "herald-export-unit-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("pasta temporária");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const INFO: CampaignInfo<'static> = CampaignInfo {
        product_name: "Loja",
        language: Language::En,
        style: Style::Benefit,
        profile: None,
    };

    fn pack() -> MarketingPack {
        let one = || vec!["texto".to_string()];
        MarketingPack {
            headlines: one(),
            subheadlines: one(),
            short_descriptions: one(),
            long_descriptions: one(),
            ads: one(),
            captions: one(),
            calls_to_action: one(),
            features: one(),
            slogans: one(),
        }
    }

    #[test]
    fn copies_swapped_for_a_link_is_refused_and_the_target_stays_empty() {
        let destination = TempDir::new();
        let outside = TempDir::new();
        let mut swapped = false;
        let got = export_with(&destination.0, &INFO, &pack(), &mut |step| {
            if let Step::CopiesCreated(path) = step {
                fs::remove_dir(path)?;
                symlink(&outside.0, path)?;
                swapped = true;
            }
            Ok(())
        });
        assert!(swapped, "a troca precisa ter acontecido");
        let folder = destination.0.join("marketing/campaign-001");
        assert_eq!(
            got,
            Err(ExportError {
                folder: Some(folder)
            })
        );
        assert_eq!(fs::read_dir(&outside.0).expect("alvo").count(), 0);
    }

    #[test]
    fn a_campaign_folder_that_cannot_be_opened_is_still_named() {
        let destination = TempDir::new();
        let outside = TempDir::new();
        let got = export_with(&destination.0, &INFO, &pack(), &mut |step| {
            if let Step::CampaignCreated(path) = step {
                fs::remove_dir(path)?;
                symlink(&outside.0, path)?;
            }
            Ok(())
        });
        let folder = destination.0.join("marketing/campaign-001");
        assert_eq!(
            got,
            Err(ExportError {
                folder: Some(folder)
            })
        );
        assert_eq!(fs::read_dir(&outside.0).expect("alvo").count(), 0);
    }

    /// Nunca sobrescreve: um arquivo ou um link no lugar de um `.md` recusa a gravação.
    #[test]
    fn a_name_already_taken_inside_the_folder_is_never_written_over() {
        let outside = TempDir::new();
        let target = outside.0.join("alvo");
        for linked in [false, true] {
            fs::write(&target, "antes").expect("alvo");
            let destination = TempDir::new();
            let taken = destination
                .0
                .join("marketing/campaign-001/copies/headlines.md");
            let got = export_with(&destination.0, &INFO, &pack(), &mut |step| {
                if step == Step::BeforeFile("headlines.md") {
                    if linked {
                        symlink(&target, &taken)?;
                    } else {
                        fs::write(&taken, "antes")?;
                    }
                }
                Ok(())
            });
            assert!(got.is_err(), "link: {linked}");
            assert_eq!(fs::read_to_string(&taken).expect("ocupado"), "antes");
            assert_eq!(fs::read_to_string(&target).expect("alvo"), "antes");
        }
    }

    #[test]
    fn a_failure_halfway_names_the_folder_and_leaves_no_campaign_info() {
        let destination = TempDir::new();
        let mut seen = Vec::new();
        let got = export_with(&destination.0, &INFO, &pack(), &mut |step| {
            if let Step::BeforeFile(name) = step {
                seen.push(name.to_string());
                if seen.len() == 3 {
                    return Err(io::Error::other("falha provocada"));
                }
            }
            Ok(())
        });
        let folder = destination.0.join("marketing/campaign-001");
        assert_eq!(
            got,
            Err(ExportError {
                folder: Some(folder.clone())
            })
        );
        assert_eq!(
            fs::read_dir(folder.join("copies")).expect("copies").count(),
            2
        );
        assert!(!folder.join("campaign-info.json").exists());
    }

    fn profile() -> ProductProfile {
        let claim = || serde_json::json!({ "text": "item", "basis": "assumption" });
        let list = || serde_json::json!([claim()]);
        crate::profile::profile_from_value(serde_json::json!({
            "identity": {
                "product_name": claim(),
                "short_description": claim(),
                "detailed_description": claim(),
                "product_category": claim(),
            },
            "problem_and_solution": {
                "main_problem": claim(),
                "proposed_solution": claim(),
                "main_use_cases": list(),
            },
            "features": {
                "main_features": list(),
                "secondary_features": list(),
                "most_marketable_features": list(),
            },
            "audience": {
                "target_audience": claim(),
                "customer_profiles": list(),
                "user_pain_points": list(),
            },
            "positioning": {
                "differentiators": list(),
                "evidenced_advantages": list(),
                "suggested_positioning": claim(),
                "marketing_angles": list(),
            },
            "marketing_recommendations": {
                "advertising_approaches": list(),
                "content_themes": list(),
                "features_to_promote_first": list(),
            },
        }))
        .expect("perfil")
    }

    fn with_profile(profile: &ProductProfile) -> CampaignInfo<'_> {
        CampaignInfo {
            profile: Some(ShareableProfile::new(profile).expect("sem segredo")),
            ..INFO
        }
    }

    #[test]
    fn the_profile_is_written_before_campaign_info() {
        let destination = TempDir::new();
        let profile = profile();
        let mut seen = Vec::new();
        export_with(
            &destination.0,
            &with_profile(&profile),
            &pack(),
            &mut |step| {
                if let Step::BeforeFile(name) = step {
                    seen.push(name.to_string());
                }
                Ok(())
            },
        )
        .expect("exportar");
        assert_eq!(seen.len(), 11, "{seen:?}");
        assert_eq!(&seen[9..], ["product-profile.json", "campaign-info.json"]);
    }

    #[test]
    fn a_profile_that_fails_leaves_no_campaign_info() {
        let destination = TempDir::new();
        let profile = profile();
        let got = export_with(
            &destination.0,
            &with_profile(&profile),
            &pack(),
            &mut |step| {
                if step == Step::BeforeFile("product-profile.json") {
                    return Err(io::Error::other("falha provocada"));
                }
                Ok(())
            },
        );
        let folder = destination.0.join("marketing/campaign-001");
        assert_eq!(
            got,
            Err(ExportError {
                folder: Some(folder.clone())
            })
        );
        assert!(!folder.join("campaign-info.json").exists());
    }

    #[test]
    fn the_profile_folder_swapped_for_a_link_is_refused_and_the_target_stays_empty() {
        let destination = TempDir::new();
        let outside = TempDir::new();
        let profile = profile();
        let mut swapped = false;
        let got = export_with(
            &destination.0,
            &with_profile(&profile),
            &pack(),
            &mut |step| {
                if let Step::ProfileCreated(path) = step {
                    fs::remove_dir(path)?;
                    symlink(&outside.0, path)?;
                    swapped = true;
                }
                Ok(())
            },
        );
        assert!(swapped, "a troca precisa ter acontecido");
        assert!(got.is_err(), "{got:?}");
        assert_eq!(fs::read_dir(&outside.0).expect("alvo").count(), 0);
    }

    #[test]
    fn campaign_info_is_the_last_file_written() {
        let destination = TempDir::new();
        let mut seen = Vec::new();
        export_with(&destination.0, &INFO, &pack(), &mut |step| {
            if let Step::BeforeFile(name) = step {
                seen.push(name.to_string());
            }
            Ok(())
        })
        .expect("exportar");
        assert_eq!(seen.len(), 10);
        assert_eq!(seen.last().map(String::as_str), Some("campaign-info.json"));
    }
}

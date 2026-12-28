//! Export dos textos de marketing para uma pasta escolhida (SPEC §5.7, ADR 0014). Os textos vieram
//! da IA e a pasta pode ser a do próprio repositório importado: os nomes são fixos, a gravação é
//! relativa a pastas já abertas, sem seguir link, e nada é sobrescrito nem apagado.

use std::io;
use std::path::{Path, PathBuf};

use crate::marketing::{Language, MarketingPack, Style};

/// O que acompanha os textos no `campaign-info.json`.
#[derive(Debug, Clone, Copy)]
pub struct CampaignInfo<'a> {
    pub product_name: &'a str,
    pub language: Language,
    pub style: Style,
}

/// A exportação falhou; `folder` é a pasta nova que ficou incompleta, se chegou a ser criada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportError {
    pub folder: Option<PathBuf>,
}

/// Momento da gravação, para os testes interferirem entre um passo e outro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum Step<'a> {
    /// `copies/` acabou de ser criada e ainda não foi aberta.
    CopiesCreated(&'a Path),
    /// Um arquivo vai ser criado.
    BeforeFile(&'a str),
}

/// Cria `destino/marketing/campaign-NNN/` com os textos e o `campaign-info.json`, este por último.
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
    _destination: &Path,
    _info: &CampaignInfo<'_>,
    _pack: &MarketingPack,
    _hook: &mut dyn FnMut(Step<'_>) -> io::Result<()>,
) -> Result<PathBuf, ExportError> {
    Err(ExportError { folder: None })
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
    #[ignore = "medição"]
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
    #[ignore = "medição"]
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

    #[test]
    #[ignore = "medição"]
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

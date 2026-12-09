//! Lista de permissão (ADR 0006): decide, só pelo **nome canônico e pela extensão**, se um arquivo
//! regular pode ser candidato ao prompt. Não olha conteúdo nem tamanho (isso é do `scan`) e **não
//! sabe de segredo** (isso é do `secrets`, que roda antes).
//!
//! Sem diferenciar maiúsculas. Entram: `README*` com extensão de texto ou sem extensão, os
//! manifestos e, dentro de uma pasta `docs` ou `doc` em qualquer nível, `*.md|rst|txt|adoc`.

/// Por que um arquivo passou pela lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Readme,
    Manifest,
    Doc,
}

/// O caminho relativo (componentes separados por `/`, em bytes) é permitido pela lista?
/// `None` quer dizer "fora da lista".
#[must_use]
pub fn classify(_relative: &[u8]) -> Option<Class> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(path: &str) -> Option<Class> {
        classify(path.as_bytes())
    }

    #[test]
    fn readme_with_a_text_extension_or_none_is_a_readme_at_any_depth() {
        let cases = [
            "README.md",
            "readme.md",
            "Readme.RST",
            "README.txt",
            "README.adoc",
            "README",
            "READMEfoo",
            "README_secrets.txt",
            "packages/app/README.md",
            "README.",
        ];
        let w: Vec<String> = cases
            .iter()
            .filter(|p| class(p) != Some(Class::Readme))
            .map(|p| p.to_string())
            .collect();
        assert!(w.is_empty(), "{w:#?}");
    }

    #[test]
    fn readme_with_another_extension_is_outside_the_list() {
        // Começa por um README válido: sem isso o teste passa sobre uma lista que recusa tudo.
        assert_eq!(class("README.md"), Some(Class::Readme));
        let cases = [
            "README.sqlite",
            "README.zip",
            "README.md.bak",
            "README.env",
            "README.ENV",
            "README.pem",
            "README.png",
        ];
        let w: Vec<String> = cases
            .iter()
            .filter(|p| class(p).is_some())
            .map(|p| p.to_string())
            .collect();
        assert!(w.is_empty(), "{w:#?}");
    }

    #[test]
    fn manifests_are_listed_at_any_depth_regardless_of_case() {
        let cases = [
            "package.json",
            "Cargo.toml",
            "pyproject.toml",
            "pubspec.yaml",
            "go.mod",
            "Gemfile",
            "composer.json",
            "pom.xml",
            "build.gradle",
            "requirements.txt",
            "requirements-dev.txt",
            "apps/web/package.json",
            "PACKAGE.JSON",
            "Requirements-Prod.TXT",
        ];
        let w: Vec<String> = cases
            .iter()
            .filter(|p| class(p) != Some(Class::Manifest))
            .map(|p| p.to_string())
            .collect();
        assert!(w.is_empty(), "{w:#?}");
    }

    #[test]
    fn docs_are_listed_only_inside_a_docs_or_doc_folder() {
        let inside = [
            "docs/a.md",
            "doc/guide.rst",
            "Docs/X.MD",
            "docs/sub/deep/b.txt",
            "app/docs/c.adoc",
        ];
        let w: Vec<String> = inside
            .iter()
            .filter(|p| class(p) != Some(Class::Doc))
            .map(|p| p.to_string())
            .collect();
        assert!(w.is_empty(), "{w:#?}");

        // Começa por um doc válido (o efeito existe) e só então confere as recusas.
        assert_eq!(class("docs/a.md"), Some(Class::Doc));
        let outside = [
            "notes/a.md",
            "docsx/a.md",
            "project/adr/0001.md",
            "docs/image.png",
            "docs/script.rs",
            "docs/noext",
            "src/main.rs",
            "Cargo.lock",
            "package-lock.json",
        ];
        let w: Vec<String> = outside
            .iter()
            .filter(|p| class(p).is_some())
            .map(|p| p.to_string())
            .collect();
        assert!(w.is_empty(), "{w:#?}");
    }
}

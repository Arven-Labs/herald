//! Exclusão de nomes que parecem segredo (ADR 0005, T2). **Nega primeiro**: roda antes da lista de
//! permissão, e o que ela nega nunca vai ao prompt.
//!
//! Os padrões são os da ADR 0005, sem diferenciar maiúsculas. Valem para **cada pasta do caminho**
//! e para **cada prefixo do nome separado por ponto** (`README.env.md` tem o prefixo `README.env`,
//! que casa `*.env`), porque o nome de uma pasta ou de um segmento também é dado.

/// O caminho relativo (componentes separados por `/`, em bytes) tem algum componente de pasta ou
/// algum prefixo do nome do arquivo que casa um padrão de segredo?
#[must_use]
pub fn is_secret_path(_relative: &[u8]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(path: &str) -> bool {
        is_secret_path(path.as_bytes())
    }

    /// Casos que **só** a exclusão nega: a lista de permissão deixaria todos entrarem. É o que faz a
    /// mutação "tirar a exclusão de segredo" cair (ADR 0006, contratos de teste).
    const SECRET_BUT_LISTED: &[&str] = &[
        "docs/credentials.txt",
        "docs/Credentials.md",
        "docs/kubeconfig.md",
        "docs/id_rsa.txt",
        "docs/.env.md",
        "docs/terraform.tfstate.md",
        "README.env.md",
        "docs/prod.env.md",
        "docs/private.key.md",
        "credentials/README.md",
        ".env/README.md",
    ];

    /// Casos que a regra de extensão do README já nega; ficam aqui só como prova da exclusão por
    /// nome (a mutação "tirar a exclusão" não depende deles).
    const SECRET_BY_NAME: &[&str] = &[
        ".env",
        ".ENV",
        ".env.production",
        "config/prod.env",
        "keys/server.pem",
        "keys/server.KEY",
        "a.p12",
        "a.pfx",
        "vault.kdbx",
        "infra/prod.tfvars",
        "infra/terraform.tfstate",
        "infra/terraform.tfstate.backup",
        "home/.netrc",
        "home/.git-credentials",
        "home/.npmrc",
        "home/.pypirc",
        "home/.htpasswd",
        "home/.dockerconfigjson",
        "home/.ssh/id_rsa",
        "home/.ssh/id_rsa.pub",
        "home/.ssh/id_ed25519",
        "k8s/kubeconfig",
        "k8s/kubeconfig-prod",
        "README.env",
        "README.ENV",
        "README.pem",
    ];

    const ORDINARY: &[&str] = &[
        "README.md",
        "readme.md",
        "docs/x.md",
        "package.json",
        "Cargo.toml",
        "docs/guide.md",
        "docs/environment.md",
        "docs/monkey.md",
        "docs/keys.md",
        "src/credential.rs",
        "docs/envelope.txt",
        "docs/api/README.rst",
    ];

    fn wrong(cases: &[&str], want: bool) -> Vec<String> {
        cases
            .iter()
            .filter(|p| secret(p) != want)
            .map(|p| format!("{p} deveria dar {want}"))
            .collect()
    }

    #[test]
    fn names_the_listed_files_would_let_in_are_excluded() {
        let w = wrong(SECRET_BUT_LISTED, true);
        assert!(w.is_empty(), "{w:#?}");
    }

    #[test]
    fn the_adr_0005_patterns_are_excluded_regardless_of_case() {
        let w = wrong(SECRET_BY_NAME, true);
        assert!(w.is_empty(), "{w:#?}");
    }

    #[test]
    fn ordinary_names_are_not_secret() {
        let w = wrong(ORDINARY, false);
        assert!(w.is_empty(), "{w:#?}");
    }
}

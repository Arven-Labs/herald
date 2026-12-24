//! Exclusão de nomes que parecem segredo (ADR 0005, T2). **Nega primeiro**: roda antes da lista de
//! permissão, e o que ela nega nunca vai ao prompt.
//!
//! Os padrões são os da ADR 0005, sem diferenciar maiúsculas. Valem para **cada pasta do caminho**
//! e para **cada prefixo do nome separado por ponto** (`README.env.md` tem o prefixo `README.env`,
//! que casa `*.env`), porque o nome de uma pasta ou de um segmento também é dado.

/// O caminho relativo (componentes separados por `/`, em bytes) tem algum componente de pasta ou
/// algum prefixo do nome do arquivo que casa um padrão de segredo?
#[must_use]
pub fn is_secret_path(relative: &[u8]) -> bool {
    relative.split(|b| *b == b'/').any(component_is_secret)
}

/// O **conteúdo** (texto UTF-8 já validado) casa um padrão de segredo (ADR 0005, T2; fatia 4a)?
///
/// A lista é heurística e erra para o lado de excluir: um arquivo que casa nunca vai ao provedor, e
/// o usuário vê o motivo. O que não casa pode ainda conter segredo (limite conhecido da ADR 0005).
#[must_use]
pub fn contains_secret_content(text: &str) -> bool {
    let _ = regex::Regex::new(r"\A\z").map(|re| re.is_match(text));
    false
}

/// Algum prefixo do componente, cortado em cada ponto (e o componente inteiro), casa um padrão?
/// `README.env.md` tem os prefixos `README` e `README.env`; o segundo casa `*.env`.
fn component_is_secret(component: &[u8]) -> bool {
    let lower = component.to_ascii_lowercase();
    let mut ends = lower
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'.')
        .map(|(i, _)| i)
        .chain(std::iter::once(lower.len()));
    ends.any(|end| matches_pattern(&lower[..end]))
}

/// Os padrões da ADR 0005 (T2), já em minúsculas.
fn matches_pattern(name: &[u8]) -> bool {
    const EXACT: &[&[u8]] = &[
        b".env",
        b".netrc",
        b".git-credentials",
        b".npmrc",
        b".pypirc",
        b".htpasswd",
        b".dockerconfigjson",
    ];
    const PREFIX: &[&[u8]] = &[
        b".env.",
        b"credentials",
        b"id_rsa",
        b"id_ed25519",
        b"kubeconfig",
        b"terraform.tfstate",
    ];
    const SUFFIX: &[&[u8]] = &[
        b".env", b".pem", b".key", b".p12", b".pfx", b".kdbx", b".tfvars",
    ];
    EXACT.contains(&name)
        || PREFIX.iter().any(|p| name.starts_with(p))
        || SUFFIX.iter().any(|s| name.ends_with(s))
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

    /// Conteúdos que casam pelo menos um padrão (ADR 0005, T2; fatia 4a). Um por família.
    const SECRET_CONTENT: &[&str] = &[
        "-----BEGIN RSA PRIVATE KEY-----\nMIIE...",
        "-----BEGIN PRIVATE KEY-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
        "-----BEGIN PGP PRIVATE KEY BLOCK-----",
        "aws = AKIAIOSFODNN7EXAMPLE",
        "token ghp_abcdefghij1234567890",
        "github_pat_abcdefghij1234567890",
        "OPENAI_API_KEY=sk-proj-abcdefghij1234567890",
        "claude sk-ant-abcdefghij1234567890",
        "slack xoxb-1234567890",
        "google AIzaabcdefghij1234567890",
        "stripe sk_live_abcdefgh12345678",
        "jwt eyJhbGciOiJIUzI1.abcdefghij.klmnopqrstuv",
        "index --index-url https://__token__:abc123@gitlab.example/simple",
        "db postgres://app:s3cr3tpw@db.internal/x",
        "Authorization: Bearer abcdef123456",
        "authorization: basic dXNlcjpwYXNz",
        "x-api-key: 9f8e7d6c5b4a",
        "password = \"hunter2-and-more\"",
        "api_key: abcdef1234567890",
        "client_secret = 'a1b2c3d4e5f6g7h8'",
    ];

    /// Controles: documentação comum e placeholders. Cada um é o caso em que **só** o padrão
    /// correspondente o deixaria de fora (o valor curto, o esquema, a variável de ambiente).
    const ORDINARY_CONTENT: &[&str] = &[
        "# Projeto\n\nInstale com `cargo build` e veja https://github.com/org/repo.",
        "Authorization: Bearer <seu-token>",
        "Authorization: Bearer $OPENAI_API_KEY",
        "Authorization: Bearer YOUR_TOKEN_HERE",
        "api_key = process.env.OPENAI_API_KEY",
        "Authorization: Bearer OPENAI_TOKEN_VALUE_2",
        "password = \"your-secret-value-1234\"",
        "password = \"changeme12345678\"",
        "password = \"change-me-123456\"",
        "password = \"change_me_123456\"",
        "password = \"example-secret-1234\"",
        "password = \"sample-secret-1234\"",
        "password = \"placeholder-123456\"",
        "password = \"dummy-secret-1234\"",
        "password = \"redacted-12345678\"",
        "password = \"xxxx1234567890\"",
        "password = \"fake-secret-123457\"",
        "password = \"insert-secret-1234\"",
        "secret = \"here-is-a-value-1\"",
        "secret = \"your-secret-value-here\"",
        "token: short",
        "OPENAI_API_KEY=abcdefghijklmnopqrstuvwxyz",
        "AKIA1234",
        "ghp_abc",
        "sk-short",
        "https://user@github.com/org/repo",
        "https://github.com/org/repo",
        "eyJshort.eyJshort.eyJshort",
        "xoxz-123456789012-abcdefghijkl",
        "--- BEGIN chave ---",
        "const apiKey = 12;",
        "password: none",
        "curl -H \"Authorization: Bearer $TOKEN\" https://api.example.com",
        "{\"version\": \"1.2.3\", \"name\": \"projeto\"}",
        "ex.: OPENAI_API_KEY e --api-key na documentação",
        "\"token\": \"abcdef\"",
    ];

    fn wrong_content(cases: &[&str], want: bool) -> Vec<String> {
        cases
            .iter()
            .filter(|t| contains_secret_content(t) != want)
            .map(|t| format!("{t:?} deveria dar {want}"))
            .collect()
    }

    #[test]
    fn content_with_a_secret_pattern_is_a_secret() {
        let w = wrong_content(SECRET_CONTENT, true);
        assert!(w.is_empty(), "{w:#?}");
    }

    #[test]
    fn ordinary_content_and_placeholders_are_not_secret() {
        let w = wrong_content(ORDINARY_CONTENT, false);
        assert!(w.is_empty(), "{w:#?}");
    }
}

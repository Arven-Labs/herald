//! Exclusão de nomes que parecem segredo (ADR 0005, T2). **Nega primeiro**: roda antes da lista de
//! permissão, e o que ela nega nunca vai ao prompt.
//!
//! Os padrões de **nome** são os da ADR 0005, sem diferenciar maiúsculas. Valem para **cada pasta do
//! caminho** e para **cada prefixo do nome separado por ponto** (`README.env.md` tem o prefixo
//! `README.env`, que casa `*.env`), porque o nome de uma pasta ou de um segmento também é dado.
//!
//! A fatia 4a acrescenta a varredura **por conteúdo** (`contains_secret_content`): um token dentro de
//! um `build.gradle` ou `README.md` não é pego pelo nome. Os padrões de conteúdo têm prefixos de
//! token sensíveis a caixa (AWS, GitHub...) e palavras-chave sem caixa (`(?i)`). **O filtro de
//! placeholder só libera referência a variável (`process.env`, `os.environ`, `os.getenv`), caminho
//! comum e marcador de exemplo** (`<...>`, palavras como `your`/`example`); o que não casa ainda
//! pode conter segredo (limite conhecido da ADR 0005).

use std::sync::LazyLock;

use regex::Regex;

/// O caminho relativo (componentes separados por `/`, em bytes) tem algum componente de pasta ou
/// algum prefixo do nome do arquivo que casa um padrão de segredo?
#[must_use]
pub fn is_secret_path(relative: &[u8]) -> bool {
    relative.split(|b| *b == b'/').any(component_is_secret)
}

/// O **conteúdo** (texto UTF-8 já validado) casa um padrão de segredo (ADR 0005, T2; fatia 4a)?
///
/// A lista é heurística: um arquivo que casa nunca vai ao provedor e o usuário vê o motivo, mas o
/// filtro de placeholder (`plausible_value`) deixa passar referência a variável e marcador de
/// exemplo, e o que não casa pode ainda conter segredo (limites na ADR 0005 e no PENDING P-15).
#[must_use]
pub fn contains_secret_content(text: &str) -> bool {
    RAW_CONTENT.iter().any(|pattern| pattern.is_match(text))
        || CAPTURED_CONTENT.iter().any(|(pattern, min_len)| {
            pattern.captures_iter(text).any(|c| {
                c.get(1)
                    .is_some_and(|v| plausible_value(v.as_str(), *min_len))
            })
        })
}

/// Padrões que **são** segredo só pelo casamento (prefixo/formato de token real).
const RAW_CONTENT_PATTERNS: &[&str] = &[
    // Bloco de chave privada PEM ou PGP.
    r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----",
    // ID de chave de acesso da AWS.
    r"\b(?:AKIA|ASIA|AIDA|AROA|AIPA|ANPA|ANVA)[0-9A-Z]{16}\b",
    // Tokens do GitHub (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`).
    r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b",
    // OpenAI, Anthropic e chaves no mesmo formato (`sk-...`, `sk-proj-...`, `sk-ant-...`).
    r"\bsk-(?:proj-|ant-|live-|test-)?[A-Za-z0-9_-]{20,}\b",
    // Slack.
    r"\bxox[abprs]-[A-Za-z0-9-]{10,}\b",
    // Google API key.
    r"\bAIza[0-9A-Za-z_-]{20,}\b",
    // Stripe.
    r"\b(?:sk|rk)_(?:live|test)_[0-9A-Za-z]{16,}\b",
    // JWT (três segmentos base64url).
    r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
];

/// Padrões em que o **valor** (grupo 1) só conta se parecer um segredo de verdade
/// (`plausible_value`): `Authorization: Bearer <seu-token>` e `api_key = process.env.X` passam.
/// O segundo item é o tamanho mínimo do valor, o mesmo do `{N,}` do padrão.
const CAPTURED_CONTENT_PATTERNS: &[(&str, usize)] = &[
    // URL com usuário e senha embutidos (`--index-url https://__token__:x@...`, `.git-credentials`).
    // O grupo 1 é a senha; placeholder como `<password>` em documentação é filtrado em
    // `plausible_value`.
    (r"[A-Za-z][A-Za-z0-9+.-]*://[^\s/:@]+:([^\s/@]+)@", 1),
    // Cabeçalho Authorization com esquema e token (também como chave entre aspas em JSON/dict).
    (
        r#"(?i)\bauthorization\b["']?\s*[:=]\s*["']?(?:bearer|basic|token|digest)\s+([A-Za-z0-9._~+/=-]{8,})"#,
        8,
    ),
    // Cabeçalho ou campo de API key / access key (`x-api-key: ...`, `api_key = ...`, `MY_API_KEY=...`).
    (
        r#"(?i)\b(?:[a-z0-9]+[_-])*(?:x-api-key|api[_-]?key|access[_-]?key)["']?\s*[:=]\s*["']?([A-Za-z0-9._~+/=-]{8,})"#,
        8,
    ),
    // Atribuição genérica (senha, token, segredo) com valor literal, inclusive com prefixo
    // (`access_token`, `db_password`, `AWS_SECRET_ACCESS_KEY`) e chave entre aspas.
    (
        r#"(?i)\b(?:[a-z0-9]+[_-])*(?:password|passwd|pwd|secret(?:[_-][a-z0-9]+)*|access[_-]?token|refresh[_-]?token|token|private[_-]?key|client[_-]?secret|auth[_-]?token)["']?\s*[:=]\s*["']?([A-Za-z0-9._~+/=-]{16,})"#,
        16,
    ),
];

static RAW_CONTENT: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    RAW_CONTENT_PATTERNS
        .iter()
        .map(|pattern| Regex::new(pattern).expect("padrão de segredo bem formado"))
        .collect()
});

static CAPTURED_CONTENT: LazyLock<Vec<(Regex, usize)>> = LazyLock::new(|| {
    CAPTURED_CONTENT_PATTERNS
        .iter()
        .map(|(pattern, min_len)| {
            (
                Regex::new(pattern).expect("padrão de segredo bem formado"),
                *min_len,
            )
        })
        .collect()
});

/// O valor capturado parece um segredo literal e não um exemplo ou referência a variável?
/// **Nunca** descarta valor por caixa/underscore: um token literal em maiúsculas é segredo.
fn plausible_value(value: &str, min_len: usize) -> bool {
    if value.len() < min_len {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    // Referência a variável de ambiente (o capturado é o começo da expressão, não um literal).
    if ["process.env", "os.environ", "os.getenv"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        return false;
    }
    // Caminho absoluto comum (`pwd=/home/...`, `private_key = /home/.../.ssh/id_ed25519`).
    if [
        "/home/", "/Users/", "/users/", "/etc/", "/var/", "/tmp/", "/opt/", "/usr/", "/root/",
        "/mnt/", "/srv/", "/data/", "./", "../", "~/",
    ]
    .iter()
    .any(|prefix| value.starts_with(prefix))
    {
        return false;
    }
    // Referência a variável em shell/template (`${PASSWORD}`, `$PASSWORD`): só identificador em
    // MAIÚSCULAS entre `$` e (opcionalmente) `{}`. Outra senha que comece com `$` (`$ecret123`,
    // hash bcrypt `$2b$...`) continua sendo segredo.
    if is_env_reference(value) && value.is_empty() {
        return false;
    }
    // Marcador de documentação (`<password>`, `<seu-token>`).
    if value.contains('<') || value.contains('>') {
        return false;
    }
    !is_placeholder(&lower)
}

/// O valor é `$IDENT` ou `${IDENT}` com `IDENT` em maiúsculas/dígitos/`_` (variável de ambiente)?
fn is_env_reference(value: &str) -> bool {
    let Some(rest) = value.strip_prefix('$') else {
        return false;
    };
    let inner = rest
        .strip_prefix('{')
        .and_then(|braced| braced.strip_suffix('}'))
        .unwrap_or(rest);
    !inner.is_empty()
        && inner.bytes().any(|b| b.is_ascii_uppercase())
        && inner
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Algum segmento do valor (separado por `-`, `_`, `.` ou outro não alfanumérico) é palavra de
/// exemplo/placeholder, um segmento começa com `xxxx`, ou o valor sem separadores contém
/// `changeme`? Casa por segmento, não por substring: `thereisnothing` não tem `here`.
fn is_placeholder(lower: &str) -> bool {
    const WORDS: &[&str] = &[
        "your",
        "example",
        "sample",
        "placeholder",
        "dummy",
        "redacted",
        "here",
        "fake",
        "insert",
    ];
    let segments: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|segment| !segment.is_empty())
        .collect();
    const PREFIX_WORDS: &[&str] = &[
        "your",
        "example",
        "sample",
        "placeholder",
        "dummy",
        "redacted",
        "insert",
    ];
    if segments.iter().any(|segment| {
        WORDS.contains(segment)
            || PREFIX_WORDS.iter().any(|word| segment.starts_with(word))
            || segment.starts_with("xxxx")
    }) {
        return true;
    }
    segments.concat().contains("changeme")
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
        "db postgres://user:$ecret123@host/db",
        "db postgres://user:$2b$10$abcdefghijklmnop@host/db",
        "db postgres://user:$123456@host/db",
        "db postgres://user:${minuscula}@host/db",
        "Authorization: Bearer abcdef123456",
        "{\"Authorization\": \"Bearer abcdef123456\"}",
        "authorization: basic dXNlcjpwYXNz",
        "x-api-key: 9f8e7d6c5b4a",
        "{\"x-api-key\": \"9f8e7d6c5b4a\"}",
        "\"api_key\": \"abcdef1234567890\"",
        "password = \"hunter2-and-more\"",
        "api_key: abcdef1234567890",
        "client_secret = 'a1b2c3d4e5f6g7h8'",
        "Authorization: Bearer OPENAI_TOKEN_VALUE_2",
        "Authorization: Bearer API_KEY_9F8E7D6C",
        "password = \"thereisnothingtosee\"",
        "password = \"sphere1234567890\"",
        "password = \"resamplekey123456\"",
        "password = \"env.SECRETVALUE1234\"",
        "password = \"MY_REAL_PASSWORD_2024\"",
        "api_key = \"PROD_KEY_12345678\"",
        "MY_TOKEN=abcdef1234567890",
        "accessToken = \"abcdefghijklmnop\"",
        "refreshToken = \"abcdefghijklmnop\"",
        "access_token = \"ya29a0AfH6SMBx1234567890\"",
        "refresh_token = \"1//0gabcdefghijklmnop\"",
        "db_password = \"abcdefghijklmnop\"",
        "DB_PASSWORD=abcdefghijklmnop",
        "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI7K7MDENGbPxRfiCYzAbCdEfGh",
        "OPENAI_API_KEY=abcdefghijklmnopqrstuvwxyz",
    ];

    /// Controles: documentação comum, referência a variável e placeholders. Cada um exercita o
    /// filtro ou o padrão que o deixa passar: valor curto, `<...>`/`$VAR` fora da classe, prefixo de
    /// variável (`process.env`, `os.environ`, `os.getenv`), caminho absoluto comum (`pwd`,
    /// `private_key`) e cada palavra de `is_placeholder` (uma por linha, com valor de 16+).
    const ORDINARY_CONTENT: &[&str] = &[
        "# Projeto\n\nInstale com `cargo build` e veja https://github.com/org/repo.",
        "Authorization: Bearer <seu-token>",
        "Authorization: Bearer $OPENAI_API_KEY",
        "Authorization: Bearer YOUR_TOKEN_HERE",
        "api_key = process.env.OPENAI_API_KEY",
        "api_key = os.getenv(\"OPENAI_API_KEY\")",
        "api_key = os.environ.get(\"OPENAI_API_KEY\")",
        "pwd=/home/user/projects/myapp",
        "pwd=/data/projects/myapp",
        "private_key = /home/user/.ssh/id_ed25519",
        "https://<user>:<password>@example.com",
        "https://user:your-token@host",
        "postgres://user:${DB_PASSWORD}@host/db",
        "password = \"your-secret-value-1234\"",
        "password = \"yourpassword1234\"",
        "password = \"example1234567890\"",
        "password = \"placeholder123456\"",
        "password = \"dummysecret123456\"",
        "password = \"changeme12345678\"",
        "password = \"change-me-123456\"",
        "password = \"change_me_123456\"",
        "password = \"example-secret-1234\"",
        "password = \"sample-secret-1234\"",
        "password = \"placeholder-123456\"",
        "password = \"dummy-secret-1234\"",
        "password = \"redacted-12345678\"",
        "password = \"xxxx-123456789012\"",
        "password = \"fake-secret-123457\"",
        "password = \"insert-secret-1234\"",
        "secret = \"here-is-a-value-1\"",
        "secret = \"your-secret-value-here\"",
        "token: short",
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
    fn path_and_variable_references_are_not_plausible_values() {
        let paths = [
            "/home/", "/Users/", "/users/", "/etc/", "/var/", "/tmp/", "/opt/", "/usr/", "/root/",
            "/mnt/", "/srv/", "/data/", "./", "../", "~/",
        ];
        let wrong: Vec<String> = paths
            .iter()
            .filter(|prefix| plausible_value(&format!("{prefix}user/projects/app"), 8))
            .map(|prefix| format!("{prefix} passou como valor plausível"))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        let refs = [
            "process.env.OPENAI_API_KEY",
            "os.environ.X",
            "os.getenv",
            "$TOKEN",
            "${TOKEN}",
        ];
        let wrong: Vec<String> = refs
            .iter()
            .filter(|value| plausible_value(value, 1))
            .map(|value| format!("{value} passou como valor plausível"))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn ordinary_content_and_placeholders_are_not_secret() {
        assert!(
            contains_secret_content("Authorization: Bearer abcdef123456"),
            "premissa: a varredura reconhece algum segredo nesta compilação"
        );
        let w = wrong_content(ORDINARY_CONTENT, false);
        assert!(w.is_empty(), "{w:#?}");
    }
}

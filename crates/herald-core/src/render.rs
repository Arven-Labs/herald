//! O texto de `herald scan` (ADR 0006, "Comando" e "Códigos de saída"). Sem E/S: recebe a raiz
//! resolvida e o `Scan` e devolve o texto e o código de saída, para testar sem processo.
//!
//! Campos separados por TAB, uma entrada por linha, terminador `\n` emitido por nós: todo nome
//! passa por `escape`, que escapa TAB e `\n`, então um nome nunca cria linha nem campo.

use std::fmt::Write;

use crate::escape::escape;
use crate::scan::{Ceiling, Decision, Reason, Scan, Status};

/// A ordem das linhas do resumo (a de declaração de `Reason`). `reason_text` é um `match`
/// exaustivo: um `Reason` novo não compila até ganhar texto, mas só aparece no resumo se entrar
/// aqui também, e nada confere isso (limite conhecido: o compilador não enumera variantes).
const ORDER: [Reason; 13] = [
    Reason::OutsideList,
    Reason::Secret,
    Reason::SecretContent,
    Reason::NotText,
    Reason::AboveCeiling,
    Reason::NoAccess,
    Reason::Pruned,
    Reason::PathAboveCeiling,
    Reason::Symlink,
    Reason::SpecialFile,
    Reason::OtherDevice,
    Reason::Gitignore,
    Reason::HeraldExport,
];

fn reason_text(reason: Reason) -> &'static str {
    match reason {
        Reason::OutsideList => "fora da lista",
        Reason::Secret => "nome parece segredo",
        Reason::SecretContent => "segredo no conteúdo",
        Reason::NotText => "não é texto",
        Reason::AboveCeiling => "acima do teto",
        Reason::NoAccess => "sem acesso",
        Reason::Pruned => "podada",
        Reason::PathAboveCeiling => "caminho acima do teto",
        Reason::Symlink => "symlink",
        Reason::SpecialFile => "arquivo especial",
        Reason::OtherDevice => "outro dispositivo",
        Reason::Gitignore => "gitignore",
        Reason::HeraldExport => "caminho de export do herald",
    }
}

fn ceiling_name(ceiling: Ceiling) -> &'static str {
    match ceiling {
        Ceiling::Entries => "entradas",
        Ceiling::TotalBytes => "bytes permitidos",
        Ceiling::PermittedFiles => "arquivos permitidos",
        Ceiling::PrunedEntries => "itens podados",
        Ceiling::GitignoreBytes => "bytes de .gitignore",
        Ceiling::GitignoreGlobs => "globs de .gitignore",
        Ceiling::GitignoreWork => "trabalho do .gitignore",
    }
}

/// O texto de stdout: cabeçalho com a raiz, listagem do usuário, listagem do prompt e resumo.
/// Com teto excedido só saem o cabeçalho e o teto: não há lista parcial (ADR 0006).
#[must_use]
pub fn render(root: &[u8], scan: &Scan) -> String {
    // `write!` em `String` não falha; os `let _ =` abaixo só calam o `must_use`.
    let mut out = String::new();
    let _ = writeln!(out, "raiz: {}", escape(root));
    if let Status::CeilingExceeded(ceiling) = scan.status() {
        out.push_str("== resumo ==\n");
        let _ = writeln!(out, "varredura\tteto excedido: {}", ceiling_name(ceiling));
        return out;
    }
    out.push_str("== usuário ==\n");
    for e in scan.entries() {
        let path = escape(e.path());
        match e.decision() {
            Decision::Allowed => {
                let _ = writeln!(out, "{path}\tpermitido\t{}", e.size());
            }
            Decision::Ignored(reason) => {
                let _ = writeln!(
                    out,
                    "{path}\tignorado: {}\t{}",
                    reason_text(reason),
                    e.size()
                );
            }
        }
    }
    out.push_str("== prompt ==\n");
    for e in scan.prompt_entries() {
        let _ = writeln!(out, "{}\t{}", escape(e.path()), e.size());
    }
    out.push_str("== resumo ==\n");
    let _ = writeln!(out, "permitido\t{}", scan.prompt_entries().count());
    for reason in ORDER {
        let n = scan
            .entries()
            .iter()
            .filter(|e| e.decision() == Decision::Ignored(reason))
            .count();
        if n > 0 {
            let _ = writeln!(out, "ignorado: {}\t{n}", reason_text(reason));
        }
    }
    for path in scan.unusable_gitignores() {
        let _ = writeln!(out, ".gitignore não lido por inteiro\t{}", escape(path));
    }
    // A nota não promete que consertar leva a 0: parte das causas é do repo de terceiros
    // (caminho acima do teto) ou está na própria raiz, que não deixa nenhuma linha para listar. E
    // diz o lado perigoso do `.gitignore`: sem as regras dele, o que ele excluiria pode constar
    // como permitido (a lista do prompt fica MAIOR, não menor).
    let note = match scan.status() {
        Status::Complete => "completa (não quer dizer seguro para enviar)",
        _ => "incompleta (algo não pôde ser lido por inteiro: itens sem acesso ou com caminho acima do teto, a própria raiz, ou .gitignore cujas regras não foram aplicadas por inteiro, e então o que eles excluiriam pode constar como permitido; rodar de novo só muda se a causa for corrigida)",
    };
    let _ = writeln!(out, "varredura\t{note}");
    out
}

/// O código de saída da varredura: 0 completa, 3 teto excedido, 4 incompleta (2 e o uso errado
/// são da CLI, que ainda não tem um `Scan`).
#[must_use]
pub fn exit_code(scan: &Scan) -> u8 {
    match scan.status() {
        Status::Complete => 0,
        Status::CeilingExceeded(_) => 3,
        Status::Incomplete => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{Limits, LimitsSpec};
    use crate::scan::scan;
    use crate::testutil::Tree;

    const SAFE_NOTE: &str = "completa (não quer dizer seguro para enviar)";
    const INCOMPLETE_NOTE: &str = "incompleta (algo não pôde ser lido por inteiro: itens sem acesso ou com caminho acima do teto, a própria raiz, ou .gitignore cujas regras não foram aplicadas por inteiro, e então o que eles excluiriam pode constar como permitido; rodar de novo só muda se a causa for corrigida)";

    fn run(tree: &Tree) -> Scan {
        scan(tree.root(), &Limits::default()).expect("a raiz é válida")
    }

    fn limits(f: impl FnOnce(&mut LimitsSpec)) -> Limits {
        let mut spec = LimitsSpec::default();
        f(&mut spec);
        Limits::new(spec).expect("tetos válidos no teste")
    }

    fn section<'a>(text: &'a str, title: &str) -> Vec<&'a str> {
        let mut lines = text.lines().skip_while(|l| *l != title).skip(1);
        let mut out = Vec::new();
        for l in lines.by_ref() {
            if l.starts_with("== ") {
                break;
            }
            out.push(l);
        }
        out
    }

    #[test]
    fn a_normal_tree_prints_header_user_list_prompt_list_and_summary() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/guide.md", b"abc");
        t.write("docs/credentials.txt", b"k=v");
        t.write("src/main.rs", b"fn main(){}");
        let text = render(b"/home/u/proj", &run(&t));
        let want = "raiz: /home/u/proj\n\
== usuário ==\n\
README.md\tpermitido\t5\n\
docs/credentials.txt\tignorado: nome parece segredo\t3\n\
docs/guide.md\tpermitido\t3\n\
src/main.rs\tignorado: fora da lista\t11\n\
== prompt ==\n\
README.md\t5\n\
docs/guide.md\t3\n\
== resumo ==\n\
permitido\t2\n\
ignorado: fora da lista\t1\n\
ignorado: nome parece segredo\t1\n";
        assert_eq!(text, format!("{want}varredura\t{SAFE_NOTE}\n"));
    }

    #[test]
    fn an_empty_tree_still_prints_every_section_and_the_summary() {
        let t = Tree::new();
        let text = render(b"/r", &run(&t));
        assert_eq!(
            text,
            format!(
                "raiz: /r\n== usuário ==\n== prompt ==\n== resumo ==\npermitido\t0\nvarredura\t{SAFE_NOTE}\n"
            )
        );
    }

    #[test]
    fn every_reason_has_its_own_text_in_the_user_list_and_the_summary() {
        let t = Tree::new();
        t.write("README.md", b"x");
        t.write("docs/credentials.txt", b"x");
        t.write("docs/nul.md", b"a\0b");
        t.write("docs/token.md", b"password = \"hunter2-and-more\"");
        t.write("docs/big.md", &vec![b'a'; 70_000]);
        t.write("node_modules/x.md", b"x");
        t.write("docs/skip/a.md", b"x");
        t.write(".gitignore", b"docs/skip/\n");
        t.symlink(std::path::Path::new("README.md"), "docs/link.md");
        t.fifo("docs/pipe.md");
        t.write("docs/other.rs", b"x");
        t.write("docs/marketing/campaign-001/copies/ads.md", b"x");
        let text = render(b"/r", &run(&t));
        let user = section(&text, "== usuário ==");
        let find = |path: &str| -> String {
            user.iter()
                .find(|l| l.starts_with(&format!("{path}\t")))
                .map_or_else(|| format!("<ausente: {path}>"), |l| (*l).to_string())
        };
        let wrong: Vec<String> = [
            (
                "docs/credentials.txt",
                "docs/credentials.txt\tignorado: nome parece segredo\t1",
            ),
            ("docs/nul.md", "docs/nul.md\tignorado: não é texto\t3"),
            (
                "docs/token.md",
                "docs/token.md\tignorado: segredo no conteúdo\t29",
            ),
            ("docs/big.md", "docs/big.md\tignorado: acima do teto\t70000"),
            ("node_modules", "node_modules\tignorado: podada\t0"),
            ("docs/skip", "docs/skip\tignorado: gitignore\t0"),
            ("docs/link.md", "docs/link.md\tignorado: symlink\t0"),
            (
                "docs/pipe.md",
                "docs/pipe.md\tignorado: arquivo especial\t0",
            ),
            ("docs/other.rs", "docs/other.rs\tignorado: fora da lista\t1"),
            (
                "docs/marketing/campaign-001/copies/ads.md",
                "docs/marketing/campaign-001/copies/ads.md\tignorado: caminho de export do herald\t1",
            ),
        ]
        .iter()
        .filter(|(path, want)| find(path) != *want)
        .map(|(path, want)| format!("{path}: saiu {:?}, esperado {want:?}", find(path)))
        .collect();
        assert!(wrong.is_empty(), "{wrong:#?}\n{text}");
        let summary = section(&text, "== resumo ==");
        for line in [
            "ignorado: nome parece segredo\t1",
            "ignorado: segredo no conteúdo\t1",
            "ignorado: não é texto\t1",
            "ignorado: acima do teto\t1",
            "ignorado: podada\t1",
            "ignorado: gitignore\t1",
            "ignorado: symlink\t1",
            "ignorado: arquivo especial\t1",
            "ignorado: caminho de export do herald\t1",
            // `docs/other.rs` e o próprio `.gitignore`, que está fora da lista de permissão.
            "ignorado: fora da lista\t2",
        ] {
            assert!(summary.contains(&line), "resumo sem {line:?}: {summary:?}");
        }
    }

    #[test]
    fn a_path_above_the_ceiling_and_a_folder_without_access_have_their_own_text() {
        let t = Tree::new();
        t.write("README.md", b"x");
        t.write("docs/a.md", b"x");
        t.write("docs/sub/b.md", b"x");
        let s = scan(t.root(), &limits(|l| l.max_depth = 2)).expect("raiz");
        let text = render(b"/r", &s);
        assert!(
            text.contains("\ndocs/sub/b.md\tignorado: caminho acima do teto\t1\n"),
            "{text}"
        );
        assert!(
            section(&text, "== resumo ==").contains(&"ignorado: caminho acima do teto\t1"),
            "{text}"
        );

        let t = Tree::new();
        t.write("README.md", b"x");
        t.write("docs/a.md", b"x");
        if !t.deny("docs") {
            return;
        }
        let text = render(b"/r", &run(&t));
        assert!(text.contains("\ndocs\tignorado: sem acesso\t0\n"), "{text}");
        assert!(
            section(&text, "== resumo ==").contains(&"ignorado: sem acesso\t1"),
            "{text}"
        );
    }

    #[test]
    fn names_that_are_not_utf8_come_out_as_hex_and_differ_from_each_other() {
        use std::os::unix::ffi::OsStrExt;
        let t = Tree::new();
        t.write("README.md", b"x");
        for name in [&b"docs/a\xff.md"[..], &b"docs/a\xfe.md"[..]] {
            let p = t.root().join(std::ffi::OsStr::from_bytes(name));
            std::fs::create_dir_all(p.parent().expect("pai")).expect("pasta");
            std::fs::write(p, b"x").expect("gravar");
        }
        let sub = t.root().join(std::ffi::OsStr::from_bytes(b"sub\xff"));
        std::fs::create_dir_all(&sub).expect("pasta");
        std::os::unix::fs::symlink("../README.md", sub.join(".gitignore")).expect("symlink");
        let text = render(b"/r", &run(&t));
        let user = section(&text, "== usuário ==");
        assert!(user.contains(&"docs/a\\xff.md\tpermitido\t1"), "{user:?}");
        assert!(user.contains(&"docs/a\\xfe.md\tpermitido\t1"), "{user:?}");
        assert!(
            section(&text, "== resumo ==")
                .contains(&".gitignore não lido por inteiro\tsub\\xff/.gitignore"),
            "{text}"
        );
        assert!(
            !text.contains('\u{fffd}'),
            "substituição lossy na saída: {text}"
        );
    }

    #[test]
    fn hostile_names_never_add_lines_or_fields() {
        let t = Tree::new();
        t.write("README.md", b"x");
        t.write("docs/a\x1b[2J.md", b"x");
        t.write("docs/a\nb.md", b"x");
        t.write("docs/a\t5\tpermitido.md", b"x");
        t.write("docs/a.md 5 ignorado.md", b"x");
        let text = render(b"/r", &run(&t));
        let user = section(&text, "== usuário ==");
        let prompt = section(&text, "== prompt ==");
        assert_eq!(user.len(), 5, "{text}");
        assert_eq!(prompt.len(), 5, "{text}");
        for l in &user {
            assert_eq!(l.split('\t').count(), 3, "campos em {l:?}");
        }
        for l in &prompt {
            assert_eq!(l.split('\t').count(), 2, "campos em {l:?}");
        }
        assert!(
            user.contains(&"docs/a\\u{1b}[2J.md\tpermitido\t1"),
            "{user:?}"
        );
        assert!(user.contains(&"docs/a\\u{a}b.md\tpermitido\t1"), "{user:?}");
        assert!(
            user.contains(&"docs/a\\u{9}5\\u{9}permitido.md\tpermitido\t1"),
            "{user:?}"
        );
        assert!(
            !text
                .chars()
                .any(|c| c != '\n' && c != '\t' && c.is_control()),
            "controle cru na saída: {text:?}"
        );
    }

    #[test]
    fn the_header_shows_the_resolved_root_escaped() {
        let t = Tree::new();
        let text = render(b"/tmp/\x1b[31mx\xff", &run(&t));
        assert_eq!(text.lines().next(), Some("raiz: /tmp/\\u{1b}[31mx\\xff"));
    }

    #[test]
    fn an_unusable_gitignore_is_named_by_its_escaped_path_and_the_scan_is_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"x");
        t.symlink(std::path::Path::new("README.md"), ".gitignore");
        t.write("sub\x1b/docs/a.md", b"x");
        t.symlink(
            std::path::Path::new("../../README.md"),
            "sub\x1b/.gitignore",
        );
        let text = render(b"/r", &run(&t));
        let summary = section(&text, "== resumo ==");
        assert!(
            summary.contains(&".gitignore não lido por inteiro\t.gitignore"),
            "{summary:?}"
        );
        assert!(
            summary.contains(&".gitignore não lido por inteiro\tsub\\u{1b}/.gitignore"),
            "{summary:?}"
        );
        assert_eq!(
            summary.last(),
            Some(&format!("varredura\t{INCOMPLETE_NOTE}").as_str())
        );
    }

    #[test]
    fn a_usable_gitignore_is_not_reported() {
        let t = Tree::new();
        t.write("README.md", b"x");
        t.write(".gitignore", b"*.log\n");
        let text = render(b"/r", &run(&t));
        assert!(!text.contains("não lido por inteiro\t"), "{text}");
        assert!(
            text.ends_with(&format!("varredura\t{SAFE_NOTE}\n")),
            "{text}"
        );
    }

    #[test]
    fn a_ceiling_prints_the_header_and_the_ceiling_but_no_list() {
        let t = Tree::new();
        t.write("README.md", b"x");
        t.write("docs/a.md", b"x");
        let s = scan(t.root(), &limits(|l| l.max_entries = 1)).expect("raiz");
        let text = render(b"/r", &s);
        assert_eq!(
            text,
            "raiz: /r\n== resumo ==\nvarredura\tteto excedido: entradas\n"
        );
    }

    #[test]
    fn each_ceiling_has_its_own_name() {
        type Tweak = fn(&mut LimitsSpec);
        let cases: [(&str, Tweak); 7] = [
            ("entradas", |l| l.max_entries = 1),
            ("arquivos permitidos", |l| l.max_permitted_files = 1),
            ("bytes permitidos", |l| l.max_total_bytes = 1),
            ("itens podados", |l| l.max_pruned_entries = 1),
            ("bytes de .gitignore", |l| l.max_gitignore_total_bytes = 1),
            ("globs de .gitignore", |l| l.max_gitignore_globs = 1),
            ("trabalho do .gitignore", |l| l.max_gitignore_work = 1),
        ];
        let mut wrong = Vec::new();
        for (name, tweak) in cases {
            let t = Tree::new();
            t.write("README.md", b"xx");
            t.write("docs/a.md", b"xx");
            t.write("node_modules/x.md", b"x");
            t.write("target/x.md", b"x");
            t.write(".gitignore", b"*.log\n*.tmp\n");
            let s = scan(t.root(), &limits(tweak)).expect("raiz");
            let text = render(b"/r", &s);
            if !text.ends_with(&format!("varredura\tteto excedido: {name}\n")) {
                wrong.push(format!("{name}: saiu {text:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn exit_code_is_0_for_complete_4_for_incomplete_and_3_for_a_ceiling() {
        let complete = Tree::new();
        complete.write("README.md", b"x");
        let incomplete = Tree::new();
        incomplete.write("README.md", b"x");
        incomplete.symlink(std::path::Path::new("README.md"), ".gitignore");
        let capped = Tree::new();
        capped.write("README.md", b"x");
        capped.write("docs/a.md", b"x");
        let capped_scan = scan(capped.root(), &limits(|l| l.max_entries = 1)).expect("raiz");
        assert_eq!(
            [
                exit_code(&run(&complete)),
                exit_code(&run(&incomplete)),
                exit_code(&capped_scan)
            ],
            [0, 4, 3]
        );
    }
}

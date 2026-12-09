//! A varredura (ADR 0006, fatia 1a): percorre uma pasta **sem seguir link, sem executar nada e sem
//! rodar `git`**, e devolve, para cada arquivo, se ele é `Allowed` (pode ir ao prompt) ou
//! `Ignored(motivo)`. O texto mostrado ao usuário e o escape são da fatia 1b.
//!
//! Contrato de saída (a CLI da 1b o traduz em código de saída):
//! - `Err(InvalidRoot)`: a raiz não existe ou não é pasta (código 2);
//! - `Status::CeilingExceeded`: um teto de aborto foi passado e **não há lista parcial** (código 3);
//! - `Status::Incomplete`: algo não pôde ser lido ou passou do teto do caminho; a lista sai, e o
//!   item afetado vem marcado (código 4);
//! - `Status::Complete`: a listagem está completa (código 0), **nunca "seguro para enviar"**.
//!
//! A raiz escolhida e seus ancestrais podem ser symlink (escolha do usuário, ADR 0006); dentro da
//! raiz nenhum link é seguido (ADR 0005, T5).

use std::path::Path;

use crate::limits::Limits;

/// Por que um item **não** vai ao prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Fora da lista de permissão.
    OutsideList,
    /// O nome parece segredo (ADR 0005, T2).
    Secret,
    /// Tem byte NUL nos primeiros 8 KiB.
    NotText,
    /// Acima do teto de leitura por arquivo.
    AboveCeiling,
    /// Sem permissão ou erro de leitura.
    NoAccess,
    /// Pasta podada sem entrar (`node_modules`, `target`...).
    Pruned,
    /// Profundidade, componente ou caminho acima do teto.
    PathAboveCeiling,
    /// É um symlink (nunca seguido).
    Symlink,
    /// FIFO, dispositivo ou socket.
    SpecialFile,
    /// Pasta em outro dispositivo (ponto de montagem).
    OtherDevice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Ignored(Reason),
}

/// Qual teto de aborto foi passado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ceiling {
    Entries,
    TotalBytes,
    PermittedFiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Complete,
    Incomplete,
    CeilingExceeded(Ceiling),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    /// A raiz não existe ou não é uma pasta.
    InvalidRoot,
}

/// Um item da listagem: arquivo, ou pasta ignorada (podada, sem acesso, acima do teto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    path: Vec<u8>,
    size: u64,
    decision: Decision,
}

impl Entry {
    /// Caminho relativo à raiz, componentes separados por `/`, **em bytes** (o nome não é
    /// necessariamente UTF-8).
    #[must_use]
    pub fn path(&self) -> &[u8] {
        &self.path
    }

    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    #[must_use]
    pub fn decision(&self) -> Decision {
        self.decision
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    entries: Vec<Entry>,
    status: Status,
}

impl Scan {
    /// A listagem **do usuário**: tudo, com o motivo de cada `Ignored`, em ordem de caminho.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// A listagem **do prompt**: só o permitido. Itens excluídos não aparecem (um nome como
    /// `.env.production` já é dado, ADR 0005, T2).
    pub fn prompt_entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(|e| e.decision == Decision::Allowed)
    }

    #[must_use]
    pub fn status(&self) -> Status {
        self.status
    }
}

/// Varre `root` com os tetos de `limits`.
///
/// # Errors
/// `InvalidRoot` se a raiz não existe ou não é pasta.
pub fn scan(root: &Path, limits: &Limits) -> Result<Scan, ScanError> {
    scan_with_hook(root, limits, &mut |_| {})
}

/// Como `scan`, mas chama `after_listing` com o caminho relativo da pasta (vazio para a raiz)
/// **depois de listar os nomes e antes de ler qualquer arquivo dela**. É a costura dos testes de
/// "trocado depois da listagem" (TOCTOU); a produção passa um gancho vazio.
pub(crate) fn scan_with_hook(
    _root: &Path,
    _limits: &Limits,
    _after_listing: &mut dyn FnMut(&[u8]),
) -> Result<Scan, ScanError> {
    Ok(Scan {
        entries: Vec::new(),
        status: Status::Complete,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::limits::LimitsSpec;
    use crate::testutil::Tree;

    fn limits(f: impl FnOnce(&mut LimitsSpec)) -> Limits {
        let mut spec = LimitsSpec::default();
        f(&mut spec);
        Limits::new(spec).expect("tetos válidos no teste")
    }

    fn run(tree: &Tree) -> Scan {
        scan(tree.root(), &Limits::default()).expect("a raiz é válida")
    }

    fn run_with(tree: &Tree, l: &Limits) -> Scan {
        scan(tree.root(), l).expect("a raiz é válida")
    }

    fn decision(s: &Scan, path: &str) -> Option<Decision> {
        s.entries()
            .iter()
            .find(|e| e.path() == path.as_bytes())
            .map(Entry::decision)
    }

    fn allowed(s: &Scan) -> Vec<String> {
        s.prompt_entries()
            .map(|e| String::from_utf8_lossy(e.path()).into_owned())
            .collect()
    }

    fn all_paths(s: &Scan) -> Vec<String> {
        s.entries()
            .iter()
            .map(|e| String::from_utf8_lossy(e.path()).into_owned())
            .collect()
    }

    /// Premissa de todo teste de recusa: o arquivo válido ao lado **existe** na listagem. Sem isso
    /// o teste passa sobre um scanner que não lista nada.
    fn assert_readme_allowed(s: &Scan) {
        assert_eq!(
            decision(s, "README.md"),
            Some(Decision::Allowed),
            "premissa: README.md válido deveria estar permitido; entradas: {:?}",
            all_paths(s)
        );
    }

    /// Roda a varredura numa thread: um FIFO aberto por engano trava para sempre, e aqui isso
    /// vira falha em vez de um CI pendurado.
    fn run_or_fail_if_hung(tree: &Tree) -> Scan {
        let root = tree.root().to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(scan(&root, &Limits::default()));
        });
        rx.recv_timeout(Duration::from_secs(20))
            .expect("a varredura travou (um FIFO foi aberto?)")
            .expect("a raiz é válida")
    }

    #[test]
    fn lists_allowed_files_with_their_sizes_in_path_order() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        t.write("docs/a.md", b"# a");
        t.write("docs.txt", b"x");
        t.write("src/main.rs", b"fn main(){}");
        let s = run(&t);
        let got: Vec<(String, u64, Decision)> = s
            .entries()
            .iter()
            .map(|e| {
                (
                    String::from_utf8_lossy(e.path()).into_owned(),
                    e.size(),
                    e.decision(),
                )
            })
            .collect();
        let want = vec![
            ("README.md".to_string(), 5, Decision::Allowed),
            (
                "docs.txt".to_string(),
                1,
                Decision::Ignored(Reason::OutsideList),
            ),
            ("docs/a.md".to_string(), 3, Decision::Allowed),
            ("package.json".to_string(), 2, Decision::Allowed),
            (
                "src/main.rs".to_string(),
                11,
                Decision::Ignored(Reason::OutsideList),
            ),
        ];
        assert_eq!(got, want);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn the_prompt_list_has_only_what_is_allowed() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("src/main.rs", b"fn main(){}");
        t.write(".env.production", b"TOKEN=1");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
        assert_eq!(
            decision(&s, ".env.production"),
            Some(Decision::Ignored(Reason::Secret)),
            "o usuário vê o item excluído e o motivo"
        );
    }

    #[test]
    fn a_missing_root_or_a_file_as_root_is_invalid() {
        let t = Tree::new();
        t.write("README.md", b"x");
        assert!(
            scan(t.root(), &Limits::default()).is_ok(),
            "premissa: a raiz válida funciona"
        );
        assert_eq!(
            scan(&t.path("nao-existe"), &Limits::default()),
            Err(ScanError::InvalidRoot)
        );
        assert_eq!(
            scan(&t.path("README.md"), &Limits::default()),
            Err(ScanError::InvalidRoot)
        );
    }

    #[test]
    fn a_root_that_is_a_symlink_is_accepted_with_and_without_a_trailing_slash() {
        let real = Tree::new();
        real.write("README.md", b"hello");
        let holder = Tree::new();
        holder.symlink(real.root(), "link");
        let plain = scan(&holder.path("link"), &Limits::default()).expect("raiz symlink aceita");
        assert_readme_allowed(&plain);
        let mut with_slash = holder.path("link").into_os_string();
        with_slash.push("/");
        let slashed =
            scan(Path::new(with_slash.as_os_str()), &Limits::default())
                .expect("raiz symlink com barra final");
        assert_eq!(slashed, plain);
    }

    #[test]
    fn symlinks_inside_the_root_are_ignored_and_never_followed() {
        let outside = Tree::new();
        outside.write("secret.md", b"top secret");
        outside.write("README.md", b"outside readme");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.symlink(&outside.path("secret.md"), "docs/leak.md");
        t.symlink(outside.root(), "docs/linked-dir");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/leak.md"),
            Some(Decision::Ignored(Reason::Symlink))
        );
        assert_eq!(
            decision(&s, "docs/linked-dir"),
            Some(Decision::Ignored(Reason::Symlink))
        );
        assert_eq!(
            allowed(&s),
            vec!["README.md".to_string()],
            "nada de fora da raiz entra"
        );
    }

    #[test]
    fn a_symlink_in_an_intermediate_component_is_not_entered() {
        let outside = Tree::new();
        outside.write("docs/inner.md", b"outside");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.symlink(&outside.path("docs"), "docs");
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs"),
            Some(Decision::Ignored(Reason::Symlink))
        );
        assert_eq!(decision(&s, "docs/inner.md"), None);
    }

    #[test]
    fn a_file_swapped_for_a_symlink_after_the_listing_is_not_read() {
        let outside = Tree::new();
        outside.write("secret.md", b"top secret");
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        let swap_target = outside.path("secret.md");
        let readme = t.path("README.md");
        let s = scan_with_hook(t.root(), &Limits::default(), &mut |dir| {
            if dir.is_empty() {
                std::fs::remove_file(&readme).expect("remover o README");
                std::os::unix::fs::symlink(&swap_target, &readme).expect("trocar por symlink");
            }
        })
        .expect("a raiz é válida");
        assert_eq!(
            decision(&s, "package.json"),
            Some(Decision::Allowed),
            "premissa: o arquivo não trocado continua permitido"
        );
        assert_eq!(
            decision(&s, "README.md"),
            Some(Decision::Ignored(Reason::Symlink)),
            "o symlink posto depois da listagem não é lido"
        );
    }

    #[test]
    fn a_fifo_is_ignored_and_the_scan_does_not_hang() {
        let t = Tree::new();
        t.write("package.json", b"{}");
        t.fifo("README.md");
        let s = run_or_fail_if_hung(&t);
        assert_eq!(decision(&s, "package.json"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "README.md"),
            Some(Decision::Ignored(Reason::SpecialFile))
        );
    }

    #[test]
    fn an_unreadable_folder_beside_a_valid_file_makes_the_scan_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"# a");
        if !t.deny("docs") {
            return;
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs"),
            Some(Decision::Ignored(Reason::NoAccess))
        );
        assert_eq!(s.status(), Status::Incomplete, "sem acesso nunca é 'limpo'");
    }

    #[test]
    fn an_unreadable_candidate_file_is_no_access_and_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("package.json", b"{}");
        if !t.deny("package.json") {
            return;
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "package.json"),
            Some(Decision::Ignored(Reason::NoAccess))
        );
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn secret_names_that_the_list_would_allow_are_excluded_by_the_secret_rule() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        let names = [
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
        for n in names {
            t.write(n, b"x");
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        let wrong: Vec<String> = names
            .iter()
            .filter(|n| decision(&s, n) != Some(Decision::Ignored(Reason::Secret)))
            .map(|n| format!("{n}: {:?}", decision(&s, n)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(allowed(&s), vec!["README.md".to_string()]);
    }

    #[test]
    fn a_nul_in_the_first_8_kib_means_not_text_and_utf16_too() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/binary.md", b"abc\0def");
        t.write("docs/utf16.md", &[0xff, 0xfe, b'h', 0, b'i', 0]);
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/binary.md"),
            Some(Decision::Ignored(Reason::NotText))
        );
        assert_eq!(
            decision(&s, "docs/utf16.md"),
            Some(Decision::Ignored(Reason::NotText))
        );
    }

    #[test]
    fn a_nul_right_at_byte_8192_is_not_seen_and_the_file_passes_documented_limit() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        let mut late = vec![b'a'; 8192];
        late.push(0);
        t.write("docs/late-nul.md", &late);
        let mut early = vec![b'a'; 8191];
        early.push(0);
        t.write("docs/last-checked.md", &early);
        let s = run(&t);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/last-checked.md"),
            Some(Decision::Ignored(Reason::NotText)),
            "o byte 8191 (o último dos 8 KiB) é visto"
        );
        assert_eq!(
            decision(&s, "docs/late-nul.md"),
            Some(Decision::Allowed),
            "limite documentado: o veredito 'texto' é provisório, a fatia 4 revalida"
        );
    }

    #[test]
    fn the_per_file_ceiling_accepts_the_exact_size_and_refuses_one_more_never_truncating() {
        let l = limits(|s| s.max_file_bytes = 10);
        let t = Tree::new();
        t.write("README.md", &[b'a'; 10]);
        t.write("docs/over.md", &[b'a'; 11]);
        let s = run_with(&t, &l);
        assert_eq!(decision(&s, "README.md"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "docs/over.md"),
            Some(Decision::Ignored(Reason::AboveCeiling))
        );
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn the_total_bytes_ceiling_aborts_with_no_partial_list_one_byte_over() {
        let l = limits(|s| s.max_total_bytes = 10);
        let ok = Tree::new();
        ok.write("README.md", &[b'a'; 5]);
        ok.write("package.json", &[b'a'; 5]);
        let s = run_with(&ok, &l);
        assert_eq!(s.status(), Status::Complete, "5 + 5 cabe em 10");
        assert_eq!(allowed(&s).len(), 2);

        let over = Tree::new();
        over.write("README.md", &[b'a'; 5]);
        over.write("package.json", &[b'a'; 6]);
        let s = run_with(&over, &l);
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::TotalBytes));
        assert!(
            s.entries().is_empty(),
            "sem lista parcial: {:?}",
            all_paths(&s)
        );
    }

    #[test]
    fn only_allowed_files_count_toward_the_total_bytes() {
        let l = limits(|s| s.max_total_bytes = 10);
        let t = Tree::new();
        t.write("README.md", &[b'a'; 10]);
        t.write("src/big.rs", &[b'a'; 5_000]);
        let s = run_with(&t, &l);
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn the_permitted_files_ceiling_aborts_one_over() {
        let l = limits(|s| s.max_permitted_files = 2);
        let ok = Tree::new();
        ok.write("README.md", b"a");
        ok.write("package.json", b"a");
        assert_eq!(run_with(&ok, &l).status(), Status::Complete);

        let over = Tree::new();
        over.write("README.md", b"a");
        over.write("package.json", b"a");
        over.write("Cargo.toml", b"a");
        let s = run_with(&over, &l);
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PermittedFiles));
        assert!(s.entries().is_empty());
    }

    #[test]
    fn the_entries_ceiling_counts_files_and_folders_and_aborts_one_over() {
        // README.md, package.json, docs (pasta) e docs/a.md: 4 entradas.
        let build = || {
            let t = Tree::new();
            t.write("README.md", b"a");
            t.write("package.json", b"a");
            t.write("docs/a.md", b"a");
            t
        };
        let t = build();
        let s = run_with(&t, &limits(|s| s.max_entries = 4));
        assert_eq!(s.status(), Status::Complete, "4 entradas cabem em 4");
        assert_eq!(allowed(&s).len(), 3);

        let t = build();
        let s = run_with(&t, &limits(|s| s.max_entries = 3));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::Entries));
        assert!(s.entries().is_empty());
    }

    #[test]
    fn a_path_deeper_than_the_ceiling_is_ignored_and_the_scan_is_incomplete() {
        let l = limits(|s| s.max_depth = 2);
        let t = Tree::new();
        t.write("README.md", b"a");
        t.write("docs/a.md", b"a");
        t.write("docs/sub/b.md", b"a");
        let s = run_with(&t, &l);
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, "docs/a.md"),
            Some(Decision::Allowed),
            "profundidade 2 cabe em 2"
        );
        assert_eq!(
            decision(&s, "docs/sub/b.md"),
            Some(Decision::Ignored(Reason::PathAboveCeiling))
        );
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn a_component_or_path_over_the_byte_ceiling_is_ignored_exact_size_passes() {
        let l = limits(|s| s.max_component_bytes = 9);
        let t = Tree::new();
        t.write("README.md", b"a"); // 9 bytes: no teto exato
        t.write("README.rst", b"a"); // 10 bytes: um a mais
        let s = run_with(&t, &l);
        assert_eq!(decision(&s, "README.md"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "README.rst"),
            Some(Decision::Ignored(Reason::PathAboveCeiling))
        );
        assert_eq!(s.status(), Status::Incomplete);

        let l = limits(|s| s.max_path_bytes = 12);
        let t = Tree::new();
        t.write("docs/abcd.md", b"a"); // 12 bytes: no teto exato
        t.write("docs/abcde.md", b"a"); // 13 bytes: um a mais
        let s = run_with(&t, &l);
        assert_eq!(decision(&s, "docs/abcd.md"), Some(Decision::Allowed));
        assert_eq!(
            decision(&s, "docs/abcde.md"),
            Some(Decision::Ignored(Reason::PathAboveCeiling))
        );
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn an_abort_ceiling_beats_an_incomplete_scan() {
        let l = limits(|s| s.max_permitted_files = 1);
        let t = Tree::new();
        t.write("README.md", b"a");
        t.write("package.json", b"a");
        t.write("docs/a.md", b"a");
        if !t.deny("docs") {
            return;
        }
        let s = run_with(&t, &l);
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PermittedFiles));
        assert!(s.entries().is_empty());
    }

    #[test]
    fn pruned_folders_are_listed_without_children_and_do_not_count_as_entries() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        for dir in [
            "node_modules",
            "Node_Modules",
            "target",
            ".venv",
            "venv",
            "__pycache__",
        ] {
            t.write(&format!("{dir}/README.md"), b"inside");
        }
        // Só README.md conta: 1 entrada. Se a poda contasse, o teto de 1 estouraria.
        let s = run_with(&t, &limits(|s| s.max_entries = 1));
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Complete);
        let wrong: Vec<String> = [
            "node_modules",
            "Node_Modules",
            "target",
            ".venv",
            "venv",
            "__pycache__",
        ]
        .iter()
        .filter(|d| decision(&s, d) != Some(Decision::Ignored(Reason::Pruned)))
        .map(|d| d.to_string())
        .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        let children: Vec<String> = all_paths(&s)
            .into_iter()
            .filter(|p| p.contains('/'))
            .collect();
        assert!(
            children.is_empty(),
            "a pasta podada não é aberta: {children:?}"
        );
    }

    #[test]
    fn git_folder_and_gitmodules_are_never_listed_and_no_git_hook_runs() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitmodules", b"[submodule \"x\"]\n\tpath = x\n");
        let marker = t.path("marker-ran");
        let script = t.path("fsmonitor.sh");
        t.write(
            "fsmonitor.sh",
            format!("#!/bin/sh\ntouch {}\n", marker.display()).as_bytes(),
        );
        t.write(
            ".git/config",
            format!("[core]\n\tfsmonitor = {}\n", script.display()).as_bytes(),
        );
        t.write(".git/HEAD", b"ref: refs/heads/main\n");
        let s = run(&t);
        assert_readme_allowed(&s);
        let leaked: Vec<String> = all_paths(&s)
            .into_iter()
            .filter(|p| p.starts_with(".git"))
            .filter(|p| p != ".gitignore")
            .collect();
        assert!(leaked.is_empty(), "{leaked:?}");
        assert!(
            !marker.exists(),
            "o fsmonitor do .git/config não pode rodar"
        );
    }

    #[test]
    fn hostile_names_are_kept_as_exact_bytes_for_the_escape_to_handle() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        let hostile: [&[u8]; 3] = [b"docs/a\nb.md", b"docs/\x1b[2Jc.md", b"docs/\xff\xfed.md"];
        for h in hostile {
            let p = t.root().join(OsStr::from_bytes(h));
            std::fs::create_dir_all(p.parent().expect("pai")).expect("criar docs");
            std::fs::write(p, b"x").expect("gravar");
        }
        let s = run(&t);
        assert_readme_allowed(&s);
        let missing: Vec<String> = hostile
            .iter()
            .filter(|h| {
                !s.entries()
                    .iter()
                    .any(|e| e.path() == **h && e.decision() == Decision::Allowed)
            })
            .map(|h| format!("{h:?}"))
            .collect();
        assert!(missing.is_empty(), "nome alterado ou ausente: {missing:#?}");
    }
}

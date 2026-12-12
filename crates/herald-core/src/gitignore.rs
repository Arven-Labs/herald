//! `.gitignore` na varredura (ADR 0006, fatia 1b-1).
//!
//! Cada pasta visitada pode ter o seu `.gitignore`, lido **por nós**, com `openat` sem seguir link e
//! com teto de tamanho; a crate `ignore` só recebe as linhas (`add_line`) e responde `matched`, que
//! não tocam o disco. Nunca `GitignoreBuilder::add`, `Gitignore::global` nem `WalkBuilder` (abrem
//! arquivo seguindo link ou leem `~/.gitconfig`), e nunca o `.gitignore` de uma pasta acima da raiz
//! nem `.git/info/exclude` (ADR 0005, T11). Um `.gitignore` que não dá para ler vale como ausente e
//! a varredura sai incompleta; a soma dos bytes lidos tem teto, porque montar o matcher de um
//! arquivo de 64 KiB custou até ~0,2 s (medição da fatia 1b-1) e o repo é de terceiros.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use rustix::fs::{fstat, openat, FileType, Mode, OFlags};
use rustix::io::Errno;

use crate::limits::Limits;
use crate::scan::Ceiling;

/// O que a leitura de um `.gitignore` deixou na varredura.
pub(crate) struct Loaded {
    /// A camada da pasta, se havia um `.gitignore` utilizável.
    pub layer: Option<Gitignore>,
    /// Algo não pôde ser lido ou usado (a varredura sai incompleta).
    pub incomplete: bool,
    /// Bytes lidos, para o teto da soma.
    pub bytes: u64,
}

/// Abre sem seguir link e sem bloquear: um FIFO no lugar do arquivo não trava a varredura.
const OPEN_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

/// Caminho virtual `/<rel>`: o matcher só compara texto, e a raiz de cada camada é a sua pasta.
fn virtual_path(rel: &[u8]) -> PathBuf {
    let mut bytes = Vec::with_capacity(rel.len() + 1);
    bytes.push(b'/');
    bytes.extend_from_slice(rel);
    PathBuf::from(OsStr::from_bytes(&bytes))
}

/// Lê o `.gitignore` de `dir` (a pasta `rel`, vazio para a raiz). Ausente não é erro; qualquer
/// outra coisa que impeça o uso (link, FIFO, acima do teto, sem permissão, linha inválida) deixa
/// `incomplete`. `already` são os bytes de `.gitignore` já lidos na varredura: o que este arquivo
/// leu (mesmo o que passou do teto por arquivo e não será usado) entra na soma **antes** de montar
/// o matcher, e a soma acima do teto aborta (`GitignoreBytes`).
///
/// # Errors
/// `Ceiling::GitignoreBytes` se a soma passar de `max_gitignore_total_bytes`.
pub(crate) fn read(
    dir: &OwnedFd,
    rel: &[u8],
    limits: &Limits,
    already: u64,
) -> Result<Loaded, Ceiling> {
    let mut out = Loaded {
        layer: None,
        incomplete: false,
        bytes: 0,
    };
    let fd = match openat(dir, c".gitignore", OPEN_FLAGS, Mode::empty()) {
        Ok(fd) => fd,
        Err(e) if e == Errno::NOENT => return Ok(out),
        Err(_) => {
            out.incomplete = true;
            return Ok(out);
        }
    };
    let regular =
        fstat(&fd).is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::RegularFile);
    if !regular {
        out.incomplete = true;
        return Ok(out);
    }
    let max = limits.max_gitignore_bytes();
    let mut content = Vec::new();
    // Um byte a mais que o teto: o arquivo pode ter crescido depois do `fstat`.
    if File::from(fd)
        .take(max.saturating_add(1))
        .read_to_end(&mut content)
        .is_err()
    {
        out.incomplete = true;
        return Ok(out);
    }
    let len = u64::try_from(content.len()).unwrap_or(u64::MAX);
    out.bytes = len;
    if already.saturating_add(len) > limits.max_gitignore_total_bytes() {
        return Err(Ceiling::GitignoreBytes);
    }
    if len > max {
        out.incomplete = true;
        return Ok(out);
    }
    let mut builder = GitignoreBuilder::new(virtual_path(rel));
    for (i, raw) in content.split(|&b| b == b'\n').enumerate() {
        let mut line = raw;
        // Como o git: BOM no começo do arquivo e `\r` antes do `\n` não fazem parte do padrão.
        if i == 0 {
            line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
        }
        line = line.strip_suffix(b"\r").unwrap_or(line);
        let Ok(text) = std::str::from_utf8(line) else {
            out.incomplete = true;
            continue;
        };
        if builder.add_line(None, text).is_err() {
            out.incomplete = true;
        }
    }
    match builder.build() {
        Ok(layer) => out.layer = Some(layer),
        Err(_) => out.incomplete = true,
    }
    Ok(out)
}

/// Pontos somados a cada consulta, além dos bytes do caminho: o custo fixo medido (~0,3 µs) em
/// bytes equivalentes (~16 ns por byte).
const QUERY_BASE_POINTS: u64 = 20;

/// Mede o trabalho do matcher: cada consulta (um arquivo ou uma pasta) custa
/// `globs ativos × (bytes do caminho + 20)` pontos, porque cada glob pode ser uma regex consultada
/// em sequência sobre o caminho inteiro. Medição da fatia 1b-1, 1.000 globs `?.md` sobre 2.000
/// arquivos: 1,2 s com caminho de ~17 B e 30 s com ~900 B, ou seja ~16 ns por glob e por byte mais
/// ~0,3 µs fixos. Sem `.gitignore` o custo é zero.
#[derive(Default)]
pub(crate) struct Meter {
    stack_globs: u64,
    work: u64,
}

impl Meter {
    /// Uma camada com `globs` globs entrou na pilha.
    pub(crate) fn push(&mut self, globs: u64) {
        self.stack_globs = self.stack_globs.saturating_add(globs);
    }

    /// A camada com `globs` globs saiu da pilha.
    pub(crate) fn pop(&mut self, globs: u64) {
        self.stack_globs = self.stack_globs.saturating_sub(globs);
    }

    /// Globs das camadas ativas agora (a pilha, não a soma do que já foi lido).
    pub(crate) fn stack_globs(&self) -> u64 {
        self.stack_globs
    }

    /// Cobra uma consulta sobre um caminho de `path_len` bytes.
    ///
    /// # Errors
    /// `Ceiling::GitignoreWork` se o trabalho passar de `max_gitignore_work`.
    pub(crate) fn charge(&mut self, limits: &Limits, path_len: usize) -> Result<(), Ceiling> {
        let bytes = u64::try_from(path_len).unwrap_or(u64::MAX);
        let cost = self
            .stack_globs
            .saturating_mul(bytes.saturating_add(QUERY_BASE_POINTS));
        self.work = self.work.saturating_add(cost);
        if self.work > limits.max_gitignore_work() {
            Err(Ceiling::GitignoreWork)
        } else {
            Ok(())
        }
    }
}

/// `rel` (caminho relativo à raiz da varredura) está excluído pelas camadas, da mais funda para a
/// mais rasa: a primeira que decide (`ignore` ou `!`) vale, como no git.
pub(crate) fn excluded(stack: &[Gitignore], rel: &[u8], is_dir: bool) -> bool {
    let path = virtual_path(rel);
    for layer in stack.iter().rev() {
        let m = layer.matched(&path, is_dir);
        if m.is_ignore() {
            return true;
        }
        if m.is_whitelist() {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use crate::limits::{Limits, LimitsSpec};
    use crate::scan::{scan, Ceiling, Decision, Reason, Scan, Status};
    use crate::testutil::Tree;

    const GITIGNORED: Decision = Decision::Ignored(Reason::Gitignore);

    fn limits(f: impl FnOnce(&mut LimitsSpec)) -> Limits {
        let mut spec = LimitsSpec::default();
        f(&mut spec);
        Limits::new(spec).expect("tetos válidos no teste")
    }

    fn run(root: &Path) -> Scan {
        scan(root, &Limits::default()).expect("a raiz é válida")
    }

    fn run_with(root: &Path, l: &Limits) -> Scan {
        scan(root, l).expect("a raiz é válida")
    }

    fn decision(s: &Scan, path: &str) -> Option<Decision> {
        s.entries()
            .iter()
            .find(|e| e.path() == path.as_bytes())
            .map(|e| e.decision())
    }

    fn paths(s: &Scan) -> Vec<String> {
        s.entries()
            .iter()
            .map(|e| String::from_utf8_lossy(e.path()).into_owned())
            .collect()
    }

    /// Premissa de todo teste de recusa: o README válido ao lado existe e foi permitido.
    fn assert_readme_allowed(s: &Scan) {
        assert_eq!(
            decision(s, "README.md"),
            Some(Decision::Allowed),
            "premissa: README.md deveria estar permitido; entradas: {:?}",
            paths(s)
        );
    }

    /// Roda a varredura numa thread: um FIFO aberto por engano trava para sempre, e aqui isso vira
    /// falha em vez de um CI pendurado.
    fn run_or_fail_if_hung(root: &Path) -> Scan {
        let root = root.to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(scan(&root, &Limits::default()));
        });
        rx.recv_timeout(Duration::from_secs(20))
            .expect("a varredura travou (um FIFO foi aberto?)")
            .expect("a raiz é válida")
    }

    // ---- o que o `.gitignore` exclui e como aparece

    #[test]
    fn a_file_excluded_by_gitignore_is_listed_as_gitignore() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/old.md", b"old");
        t.write("docs/new.md", b"new");
        t.write(".gitignore", b"old.md\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, "docs/old.md"), Some(GITIGNORED));
        assert_eq!(decision(&s, "docs/new.md"), Some(Decision::Allowed));
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn a_directory_excluded_by_gitignore_is_listed_without_children() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("vendor/README.md", b"vendored");
        t.write("vendor/docs/a.md", b"a");
        t.write(".gitignore", b"vendor/\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, "vendor"), Some(GITIGNORED));
        let below: Vec<String> = paths(&s)
            .into_iter()
            .filter(|p| p.starts_with("vendor/"))
            .collect();
        assert!(below.is_empty(), "a pasta excluída foi aberta: {below:?}");
    }

    #[test]
    fn an_excluded_directory_does_not_count_toward_the_entry_ceiling() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitignore", b"vendor/\n");
        for i in 0..50 {
            t.write(&format!("vendor/f{i}.md"), b"x");
        }
        // Contam README.md e .gitignore (2); a pasta excluída e seus 50 arquivos não.
        let s = run_with(t.root(), &limits(|l| l.max_entries = 2));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "vendor"), Some(GITIGNORED));
        // O limite menos um recusa: README.md e .gitignore de fato contam.
        let s = run_with(t.root(), &limits(|l| l.max_entries = 1));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::Entries));
    }

    #[test]
    fn an_excluded_file_counts_toward_the_entry_ceiling() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitignore", b"*.log\n");
        for n in ["a", "b", "c", "d", "e"] {
            t.write(&format!("{n}.log"), b"x");
        }
        // README.md, .gitignore e 5 .log = 7 entradas.
        let s = run_with(t.root(), &limits(|l| l.max_entries = 7));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "a.log"), Some(GITIGNORED));
        assert_eq!(decision(&s, "e.log"), Some(GITIGNORED));
        let s = run_with(t.root(), &limits(|l| l.max_entries = 6));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::Entries));
    }

    #[test]
    fn negation_reincludes_a_file() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/keep.md", b"keep");
        t.write("docs/other.md", b"other");
        t.write(".gitignore", b"docs/*.md\n!docs/keep.md\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, "docs/other.md"), Some(GITIGNORED));
        assert_eq!(decision(&s, "docs/keep.md"), Some(Decision::Allowed));
    }

    #[test]
    fn negation_does_not_reinclude_inside_an_excluded_directory() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("vendor/README.md", b"vendored");
        t.write(".gitignore", b"vendor/\n!vendor/README.md\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, "vendor"), Some(GITIGNORED));
        assert_eq!(decision(&s, "vendor/README.md"), None);
    }

    #[test]
    fn a_nested_gitignore_overrides_the_parent_one() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/keep.md", b"keep");
        t.write("docs/other.md", b"other");
        t.write(".gitignore", b"docs/*.md\n");
        t.write("docs/.gitignore", b"!keep.md\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, "docs/other.md"), Some(GITIGNORED));
        assert_eq!(decision(&s, "docs/keep.md"), Some(Decision::Allowed));
    }

    #[test]
    fn a_nested_gitignore_applies_only_to_its_own_subtree() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"a");
        t.write("docs/sub/a.md", b"a");
        t.write("docs/sub/.gitignore", b"a.md\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, "docs/sub/a.md"), Some(GITIGNORED));
        assert_eq!(decision(&s, "docs/a.md"), Some(Decision::Allowed));
    }

    #[test]
    fn comments_and_a_trailing_slash_pattern_do_not_exclude_a_regular_file() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/old.md", b"old");
        // `# README.md` é comentário; `README.md/` só casa pasta.
        t.write(".gitignore", b"# README.md\nREADME.md/\ndocs/old.md\n");
        let s = run(t.root());
        assert_eq!(decision(&s, "docs/old.md"), Some(GITIGNORED), "premissa");
        assert_readme_allowed(&s);
    }

    // ---- precedência

    #[test]
    fn a_secret_name_stays_secret_when_it_is_also_gitignored() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/old.md", b"old");
        t.write("docs/credentials.md", b"x");
        t.write(".gitignore", b"docs/old.md\ndocs/credentials.md\n");
        let s = run(t.root());
        assert_eq!(decision(&s, "docs/old.md"), Some(GITIGNORED), "premissa");
        assert_eq!(
            decision(&s, "docs/credentials.md"),
            Some(Decision::Ignored(Reason::Secret))
        );
    }

    #[test]
    fn a_pruned_directory_stays_pruned_when_it_is_also_gitignored() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("node_modules/x/README.md", b"x");
        t.write("docs/old.md", b"old");
        t.write(".gitignore", b"node_modules/\ndocs/old.md\n");
        let s = run(t.root());
        assert_eq!(decision(&s, "docs/old.md"), Some(GITIGNORED), "premissa");
        assert_eq!(
            decision(&s, "node_modules"),
            Some(Decision::Ignored(Reason::Pruned))
        );
    }

    #[test]
    fn the_gitignore_file_itself_is_outside_the_allow_list() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitignore", b"nothing-matches-this\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(
            decision(&s, ".gitignore"),
            Some(Decision::Ignored(Reason::OutsideList))
        );
    }

    // ---- o que NÃO é lido

    #[test]
    fn a_gitignore_above_the_root_is_not_read() {
        let t = Tree::new();
        t.write("outer/.gitignore", b"README.md\n");
        t.write("outer/inner/README.md", b"hello");
        // Premissa: com a raiz em `outer`, o mesmo `.gitignore` vale.
        let s = run(&t.path("outer"));
        assert_eq!(
            decision(&s, "inner/README.md"),
            Some(GITIGNORED),
            "premissa"
        );
        // Com a raiz em `inner`, o `.gitignore` do pai não é lido.
        let s = run(&t.path("outer/inner"));
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn git_info_exclude_is_not_read() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/old.md", b"old");
        t.write(".gitignore", b"docs/old.md\n");
        t.write(".git/info/exclude", b"README.md\n");
        let s = run(t.root());
        assert_eq!(decision(&s, "docs/old.md"), Some(GITIGNORED), "premissa");
        assert_readme_allowed(&s);
    }

    // ---- `.gitignore` que não dá para ler: ausente e varredura incompleta

    #[test]
    fn a_symlink_gitignore_is_treated_as_absent_and_the_scan_is_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("elsewhere/rules", b"README.md\n");
        t.symlink(&t.path("elsewhere/rules"), ".gitignore");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn a_fifo_gitignore_does_not_hang_and_is_treated_as_absent() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.fifo(".gitignore");
        let s = run_or_fail_if_hung(t.root());
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Incomplete);
    }

    // ---- quais `.gitignore` ficaram inutilizáveis (fatia 1b-2, P-10 item 6)

    #[test]
    fn each_unusable_gitignore_is_named_by_its_path_in_byte_order() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("elsewhere/rules", b"x\n");
        t.symlink(&t.path("elsewhere/rules"), ".gitignore");
        t.fifo("sub/.gitignore");
        t.write("a/b/.gitignore", b"0123456789\n");
        t.write("c/.gitignore", b"\xff\n");
        t.write("d/.gitignore", b"{a,b\n");
        t.write("e/.gitignore", b"*.log\n");
        t.write("f/x.md", b"x");
        let s = run_with(t.root(), &limits(|l| l.max_gitignore_bytes = 10));
        assert_readme_allowed(&s);
        let names: Vec<String> = s
            .unusable_gitignores()
            .iter()
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect();
        assert_eq!(
            names,
            [
                ".gitignore",
                "a/b/.gitignore",
                "c/.gitignore",
                "d/.gitignore",
                "sub/.gitignore"
            ]
        );
    }

    #[test]
    fn a_usable_gitignore_is_not_listed_as_unusable() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitignore", b"*.log\n");
        t.write("sub/.gitignore", b"# so um comentario\n");
        let s = run(t.root());
        assert_eq!(s.status(), Status::Complete, "premissa");
        assert!(s.unusable_gitignores().is_empty());
    }

    #[test]
    fn an_unreadable_gitignore_is_treated_as_absent_and_the_scan_is_incomplete() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitignore", b"README.md\n");
        if !t.deny(".gitignore") {
            return;
        }
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn a_gitignore_at_the_size_ceiling_is_applied_and_one_byte_more_is_absent() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        // 10 + 89 + 1 = 100 bytes.
        t.write(
            ".gitignore",
            format!("README.md\n{}\n", "#".repeat(89)).as_bytes(),
        );
        let l = limits(|l| l.max_gitignore_bytes = 100);
        let s = run_with(t.root(), &l);
        assert_eq!(decision(&s, "README.md"), Some(GITIGNORED));
        assert_eq!(s.status(), Status::Complete);

        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(
            ".gitignore",
            format!("README.md\n{}\n", "#".repeat(90)).as_bytes(),
        );
        let s = run_with(t.root(), &l);
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Incomplete);
    }

    #[test]
    fn a_line_that_cannot_be_used_is_skipped_and_the_scan_is_incomplete() {
        let cases: [(&str, &[u8]); 2] = [
            // `[` sem fechar é literal na crate `ignore` (o git não casa nada com ele); `{a,b` é
            // recusado pela crate (`UnclosedAlternates`, globset 0.4.22), embora no git seja literal.
            // As duas divergências do git estão registradas no ADR 0006.
            ("glob inválido", b"{a,b\ndocs/old.md\n"),
            ("não UTF-8", b"\xff\xfe\ndocs/old.md\n"),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(name, content)| {
                let t = Tree::new();
                t.write("README.md", b"hello");
                t.write("docs/old.md", b"old");
                t.write(".gitignore", content);
                let s = run(t.root());
                let ok = decision(&s, "docs/old.md") == Some(GITIGNORED)
                    && decision(&s, "README.md") == Some(Decision::Allowed)
                    && s.status() == Status::Incomplete;
                (!ok).then(|| format!("{name}: {:?} {:?}", s.status(), paths(&s)))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    // ---- teto da soma dos `.gitignore`

    #[test]
    fn the_total_gitignore_bytes_ceiling_aborts_without_a_partial_list() {
        let build = || {
            let t = Tree::new();
            t.write("README.md", b"hello");
            t.write("docs/a.md", b"a");
            // 10 + 39 + 1 = 50 bytes em cada um, 100 no total.
            t.write(
                ".gitignore",
                format!("docs/a.md\n{}\n", "#".repeat(39)).as_bytes(),
            );
            t.write(
                "docs/.gitignore",
                format!("{}\n", "#".repeat(49)).as_bytes(),
            );
            t
        };
        let t = build();
        let s = run_with(t.root(), &limits(|l| l.max_gitignore_total_bytes = 100));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "docs/a.md"), Some(GITIGNORED), "premissa");

        let s = run_with(t.root(), &limits(|l| l.max_gitignore_total_bytes = 99));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreBytes));
        assert!(s.entries().is_empty(), "lista parcial: {:?}", paths(&s));
    }

    #[test]
    fn a_gitignore_over_the_size_ceiling_still_counts_toward_the_total() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"a");
        t.write("docs/sub/a.md", b"a");
        // 101 bytes cada (um acima do teto por arquivo de 100): nenhum é usado, mas cada um foi lido.
        let big = format!("{}\n", "#".repeat(100));
        t.write(".gitignore", big.as_bytes());
        t.write("docs/.gitignore", big.as_bytes());
        t.write("docs/sub/.gitignore", big.as_bytes());
        let each = |total: u64| {
            limits(|l| {
                l.max_gitignore_bytes = 100;
                l.max_gitignore_total_bytes = total;
            })
        };
        let s = run_with(t.root(), &each(303));
        assert_readme_allowed(&s);
        assert_eq!(
            s.status(),
            Status::Incomplete,
            "premissa: cada um é ilegível"
        );
        let s = run_with(t.root(), &each(302));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreBytes));
    }

    // ---- achados da revisão (CRLF, BOM, raiz da camada, pilha, pastas excluídas em massa)

    #[test]
    fn crlf_line_endings_and_a_bom_do_not_disable_the_rules() {
        let cases: [(&str, &[u8]); 4] = [
            ("CRLF", b"docs/old.md\r\nvendor/\r\n"),
            ("CR sem LF no fim", b"vendor/\ndocs/old.md\r"),
            ("BOM", b"\xef\xbb\xbfdocs/old.md\nvendor/\n"),
            ("BOM e CRLF", b"\xef\xbb\xbfdocs/old.md\r\nvendor/\r\n"),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(name, content)| {
                let t = Tree::new();
                t.write("README.md", b"hello");
                t.write("docs/old.md", b"old");
                t.write("vendor/README.md", b"vendored");
                t.write(".gitignore", content);
                let s = run(t.root());
                let ok = decision(&s, "docs/old.md") == Some(GITIGNORED)
                    && decision(&s, "vendor") == Some(GITIGNORED)
                    && decision(&s, "README.md") == Some(Decision::Allowed)
                    && s.status() == Status::Complete;
                (!ok).then(|| format!("{name}: {:?} {:?}", s.status(), paths(&s)))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_nested_pattern_is_anchored_at_its_own_directory() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"a");
        t.write("docs/sub/a.md", b"a");
        t.write("docs/sub/c.md", b"c");
        t.write("docs/other/sub/c.md", b"c");
        // `/a.md` vale só em `docs/`; `sub/c.md` (com barra) é relativo a `docs/`, não à raiz.
        t.write("docs/.gitignore", b"/a.md\nsub/c.md\n");
        let s = run(t.root());
        assert_readme_allowed(&s);
        assert_eq!(decision(&s, "docs/a.md"), Some(GITIGNORED));
        assert_eq!(decision(&s, "docs/sub/c.md"), Some(GITIGNORED));
        assert_eq!(decision(&s, "docs/sub/a.md"), Some(Decision::Allowed));
        assert_eq!(decision(&s, "docs/other/sub/c.md"), Some(Decision::Allowed));
    }

    #[test]
    fn a_nested_gitignore_stops_applying_to_siblings_read_after_its_directory() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/sub/a.md", b"a");
        t.write("docs/sub/.gitignore", b"a.md\n");
        // `docs/zz` e `zz` vêm depois de `docs/sub` e de `docs` na ordem de bytes.
        t.write("docs/zz/a.md", b"a");
        t.write("zz/docs/a.md", b"a");
        let s = run(t.root());
        assert_eq!(decision(&s, "docs/sub/a.md"), Some(GITIGNORED), "premissa");
        assert_eq!(decision(&s, "docs/zz/a.md"), Some(Decision::Allowed));
        assert_eq!(decision(&s, "zz/docs/a.md"), Some(Decision::Allowed));
    }

    // ---- custo do matcher (medição da fatia 1b-1: 13.000 globs `?.md` sobre 20.000 arquivos
    // passaram de 240 s, contra 89 ms sem regras; 16 camadas de 13.000 globs passaram de 2 GB)

    #[test]
    fn the_total_number_of_globs_has_a_ceiling() {
        let build = || {
            let t = Tree::new();
            t.write("README.md", b"hello");
            t.write("docs/a.md", b"a");
            // 3 globs (comentário e linha em branco não contam).
            t.write(".gitignore", b"# nada\ndocs/a.md\n\nzzz.md\nyyy.md\n");
            // 2 globs.
            t.write("docs/.gitignore", b"x.md\nw.md\n");
            t
        };
        let t = build();
        let with = |max: u64| limits(|l| l.max_gitignore_globs = max);
        let s = run_with(t.root(), &with(5));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "docs/a.md"), Some(GITIGNORED), "premissa");
        let s = run_with(t.root(), &with(4));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreGlobs));
        assert!(s.entries().is_empty(), "lista parcial: {:?}", paths(&s));
    }

    #[test]
    fn matcher_work_is_charged_per_file_and_per_directory_by_the_globs_in_the_stack() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"a");
        t.write("docs/b.md", b"b");
        // 2 globs na pilha; cada consulta custa globs × (bytes do caminho + 20), porque o custo
        // medido cresce com o caminho (1.000 globs, 2.000 arquivos: 1,2 s com caminho de ~17 B,
        // 30 s com ~900 B). Consultas: `docs` (4 B: 48), `.gitignore` (10 B: 60), `README.md`
        // (9 B: 58), `docs/a.md` e `docs/b.md` (9 B: 58 cada) = 282 pontos.
        t.write(".gitignore", b"docs/a.md\nzzz.md\n");
        let with = |max: u64| limits(|l| l.max_gitignore_work = max);
        let s = run_with(t.root(), &with(282));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "docs/a.md"), Some(GITIGNORED), "premissa");
        let s = run_with(t.root(), &with(281));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreWork));
        assert!(s.entries().is_empty(), "lista parcial: {:?}", paths(&s));
    }

    #[test]
    fn without_any_gitignore_the_matcher_costs_nothing() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("docs/a.md", b"a");
        let s = run_with(t.root(), &limits(|l| l.max_gitignore_work = 1));
        assert_readme_allowed(&s);
        assert_eq!(s.status(), Status::Complete);
    }

    #[test]
    fn a_layer_stops_costing_when_its_directory_is_left() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("a/x.md", b"x");
        t.write("b/y.md", b"y");
        t.write("a/.gitignore", b"zzz.md\n");
        t.write("b/.gitignore", b"yyy.md\n");
        // Raiz sem `.gitignore`: custa 0. Em `a` (1 glob): `a/.gitignore` (12 B: 32) e `a/x.md`
        // (6 B: 26) = 58. Em `b`, igual: 58. Total 116. Se a camada de `a` não saísse da pilha,
        // `b` pagaria por 2 globs: 174.
        let with = |max: u64| limits(|l| l.max_gitignore_work = max);
        let s = run_with(t.root(), &with(116));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        // `y.md` fora de `docs/` é `fora da lista`, mas foi consultado (e cobrado) antes disso.
        assert_eq!(
            decision(&s, "b/y.md"),
            Some(Decision::Ignored(Reason::OutsideList)),
            "premissa"
        );
        let s = run_with(t.root(), &with(115));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreWork));
    }

    #[test]
    fn a_nested_directory_is_charged_by_its_whole_path() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("a/sub/x.md", b"x");
        t.write(".gitignore", b"zzz.md\n");
        // 1 glob. Consultas: `a` (1 B: 21), `.gitignore` (10 B: 30), `README.md` (9 B: 29),
        // `a/sub` (5 B: 25) e `a/sub/x.md` (10 B: 30) = 135. Cobrar só o nome `sub` (3 B) daria 133.
        let with = |max: u64| limits(|l| l.max_gitignore_work = max);
        let s = run_with(t.root(), &with(135));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        let s = run_with(t.root(), &with(134));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreWork));
    }

    #[test]
    fn excluded_directories_over_the_component_ceiling_still_count_toward_their_ceiling() {
        let t = Tree::new();
        t.write(".gitignore", b"x*/\n");
        for dir in ["a", "b"] {
            for name in ["x1", "x2"] {
                t.write(&format!("{dir}/{name}/f.md"), b"f");
            }
        }
        // `x1` e `x2` (2 B) passam do teto de 1 B por componente, mas são pastas excluídas e
        // contam no teto próprio antes dele: 2 em `a` e 2 em `b`, nenhuma pasta passa de 3 sozinha.
        let with = |max: usize| {
            limits(|l| {
                l.max_component_bytes = 1;
                l.max_pruned_entries = max;
            })
        };
        let s = run_with(t.root(), &with(4));
        assert_eq!(s.status(), Status::Incomplete, "entradas: {:?}", paths(&s));
        assert_eq!(
            decision(&s, "b/x2"),
            Some(GITIGNORED),
            "premissa: a exclusão vale antes do teto do componente"
        );
        let s = run_with(t.root(), &with(3));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PrunedEntries));
    }

    #[test]
    fn git_and_pruned_directories_are_not_charged() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".git/config", b"x");
        t.write("node_modules/x/README.md", b"x");
        // 1 glob. Só `.gitignore` (10 B: 30) e `README.md` (9 B: 29) são consultados = 59;
        // `.git` e `node_modules` não.
        t.write(".gitignore", b"zzz.md\n");
        let s = run_with(t.root(), &limits(|l| l.max_gitignore_work = 59));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(
            decision(&s, "node_modules"),
            Some(Decision::Ignored(Reason::Pruned)),
            "premissa"
        );
    }

    #[test]
    fn sibling_gitignores_do_not_add_up_against_the_globs_ceiling() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("a/x.md", b"x");
        t.write("b/y.md", b"y");
        // 3 globs em cada irmão: a pilha ativa nunca passa de 3, a soma chega a 6.
        t.write("a/.gitignore", b"p1.md\np2.md\np3.md\n");
        t.write("b/.gitignore", b"q1.md\nq2.md\nq3.md\n");
        let with = |max: u64| limits(|l| l.max_gitignore_globs = max);
        let s = run_with(t.root(), &with(3));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        let s = run_with(t.root(), &with(2));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreGlobs));
    }

    #[test]
    fn excluded_directories_add_up_across_directories_against_their_ceiling() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitignore", b"x*/\n");
        for dir in ["a", "b"] {
            for i in 0..3 {
                t.write(&format!("{dir}/x{i}/f.md"), b"f");
            }
        }
        // 6 pastas excluídas em duas pastas-pai: nenhuma pasta-pai passa de 3 sozinha.
        let with = |max: usize| limits(|l| l.max_pruned_entries = max);
        let s = run_with(t.root(), &with(6));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "b/x2"), Some(GITIGNORED), "premissa");
        let s = run_with(t.root(), &with(5));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PrunedEntries));
    }

    #[test]
    fn an_excluded_directory_is_charged_once() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write("vendor/x.md", b"x");
        // 1 glob. Consultas: `vendor` (6 B: 26, uma só vez), `.gitignore` (10 B: 30) e `README.md`
        // (9 B: 29) = 85. Cobrada duas vezes (na listagem e ao percorrer) seriam 111.
        t.write(".gitignore", b"vendor/\n");
        let s = run_with(t.root(), &limits(|l| l.max_gitignore_work = 85));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "vendor"), Some(GITIGNORED), "premissa");
        let s = run_with(t.root(), &limits(|l| l.max_gitignore_work = 84));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::GitignoreWork));
    }

    #[test]
    fn excluded_directories_have_their_own_ceiling() {
        let t = Tree::new();
        t.write("README.md", b"hello");
        t.write(".gitignore", b"d*/\n");
        for i in 0..5 {
            t.write(&format!("d{i}/x.md"), b"x");
        }
        let with = |max: usize| limits(|l| l.max_pruned_entries = max);
        let s = run_with(t.root(), &with(5));
        assert_eq!(s.status(), Status::Complete, "entradas: {:?}", paths(&s));
        assert_eq!(decision(&s, "d4"), Some(GITIGNORED), "premissa");
        let s = run_with(t.root(), &with(4));
        assert_eq!(s.status(), Status::CeilingExceeded(Ceiling::PrunedEntries));
        assert!(s.entries().is_empty(), "lista parcial: {:?}", paths(&s));
    }
}

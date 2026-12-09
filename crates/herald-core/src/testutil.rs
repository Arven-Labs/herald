//! Fixtures dos testes: uma pasta temporária por teste, apagada no fim, sem crate nova (ADR 0006,
//! etapa 0: `tempfile` não foi aprovada). Nada aqui executa o conteúdo dos arquivos criados.

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub struct Tree {
    root: PathBuf,
    restore: RefCell<Vec<PathBuf>>,
}

impl Tree {
    pub fn new() -> Self {
        // O que protege é o `create_dir` (falha se o nome já existe, e não segue link): um link
        // plantado em /tmp por outro usuário não é seguido nem reaproveitado. O nome (pid, contador,
        // nanossegundos) é só para não colidir. Outro erro (TMPDIR ruim, disco cheio) para o teste.
        let root = loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let candidate = std::env::temp_dir().join(format!(
                "herald-core-test-{}-{n}-{nanos:x}",
                std::process::id()
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("criar a pasta do teste {}: {e}", candidate.display()),
            }
        };
        Self {
            root,
            restore: RefCell::new(Vec::new()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn write(&self, rel: &str, bytes: &[u8]) {
        let p = self.path(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("criar a pasta pai");
        }
        fs::write(p, bytes).expect("gravar o arquivo");
    }

    /// `rel` passa a apontar para `target` (caminho absoluto ou relativo ao link).
    pub fn symlink(&self, target: &Path, rel: &str) {
        let p = self.path(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("criar a pasta pai");
        }
        symlink(target, p).expect("criar o symlink");
    }

    pub fn fifo(&self, rel: &str) {
        let p = self.path(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("criar a pasta pai");
        }
        rustix::fs::mknodat(
            rustix::fs::CWD,
            p,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )
        .expect("criar o FIFO");
    }

    /// Tira a permissão de `rel` (`0o000`) e anota para devolvê-la antes de apagar a pasta.
    /// Devolve `false` quando a permissão não vale (rodando como root): o teste deve pular, dizendo.
    /// **No CI (`CI` definido) isso é falha, não pulo:** um teste verde que não rodou não prova nada.
    pub fn deny(&self, rel: &str) -> bool {
        let p = self.path(rel);
        self.chmod(&p, 0o000);
        let still_readable = if p.is_dir() {
            fs::read_dir(&p).is_ok()
        } else {
            fs::File::open(&p).is_ok()
        };
        Self::skipped_or_fail(still_readable)
    }

    /// Deixa a pasta `rel` legível mas sem `x` (`0o444`): dá para listar os nomes e não dá para
    /// olhar (`statat`) nenhuma entrada. Mesma regra de pulo que `deny`.
    pub fn deny_enter(&self, rel: &str) -> bool {
        let p = self.path(rel);
        self.chmod(&p, 0o444);
        let still_enterable = fs::read_dir(&p)
            .ok()
            .and_then(|mut it| it.next())
            .is_some_and(|e| e.is_ok_and(|e| fs::symlink_metadata(e.path()).is_ok()));
        Self::skipped_or_fail(still_enterable)
    }

    fn chmod(&self, p: &Path, mode: u32) {
        self.restore.borrow_mut().push(p.to_path_buf());
        fs::set_permissions(p, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    fn skipped_or_fail(permission_did_not_apply: bool) -> bool {
        if permission_did_not_apply {
            assert!(
                std::env::var_os("CI").is_none(),
                "a permissão não vale neste usuário (root?) e o CI não pode pular teste calado"
            );
            eprintln!("PULADO: a permissão não vale para este usuário (root?)");
        }
        !permission_did_not_apply
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        for p in self.restore.borrow().iter() {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

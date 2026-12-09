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
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("herald-core-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("criar a pasta do teste");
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
    pub fn deny(&self, rel: &str) -> bool {
        let p = self.path(rel);
        self.restore.borrow_mut().push(p.clone());
        fs::set_permissions(&p, fs::Permissions::from_mode(0o000)).expect("chmod 000");
        let still_readable = if p.is_dir() {
            fs::read_dir(&p).is_ok()
        } else {
            fs::File::open(&p).is_ok()
        };
        if still_readable {
            eprintln!("PULADO: a permissão 000 não vale para este usuário (root?)");
        }
        !still_readable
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

//! Grava o PNG da captura num arquivo novo: só para o dono e sem sobrescrever nada.

use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Grava `bytes` em `out`, que não pode existir (arquivo, link, link quebrado ou pasta): escreve
/// num temporário ao lado, `0600`, e publica com `hard_link`; em sistema de arquivos sem hard link,
/// cria direto no destino com `create_new`. Um erro de criação do temporário nunca vira
/// `AlreadyExists`; `AlreadyExists` só sai quando o destino existe.
///
/// # Errors
/// `AlreadyExists` quando `out` já existe; qualquer outra falha de E/S (pasta ausente, sem
/// permissão, disco cheio) vem com o erro original.
pub fn write_png_new(out: &Path, bytes: &[u8]) -> io::Result<()> {
    let create = |path: &Path| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .inspect_err(|_| {
                let _ = fs::remove_file(path);
            })
    };
    let folder = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let unique = RandomState::new().hash_one(std::process::id());
    let temporary = folder.join(format!(".herald-{unique:016x}.tmp"));
    // Um erro aqui não diz nada sobre a saída: nunca vira "o arquivo já existe".
    create(&temporary).map_err(io::Error::other)?;
    let published = match fs::hard_link(&temporary, out) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let _ = error;
            Ok(())
        }
        // Sistema de arquivos sem hard link (pendrive em FAT, por exemplo).
        Err(_) => create(out),
    };
    let _ = fs::remove_file(&temporary);
    published
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "herald-capture-write-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("pasta temporária");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("ler pasta")
            .map(|entry| {
                entry
                    .expect("entrada")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writes_the_bytes_owner_only_and_leaves_no_temporary() {
        let dir = Dir::new();
        let out = dir.path().join("captura.png");

        write_png_new(&out, b"\x89PNG\r\n\x1a\n").expect("gravar");

        assert_eq!(fs::read(&out).expect("ler"), b"\x89PNG\r\n\x1a\n");
        let mode = fs::metadata(&out).expect("modo").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "modo do arquivo: {mode:o}");
        assert_eq!(names(dir.path()), ["captura.png"]);
    }

    #[test]
    fn refuses_an_existing_file_symlink_dangling_symlink_or_folder_without_touching_it() {
        let dir = Dir::new();
        let existing = dir.path().join("existente.png");
        fs::write(&existing, b"antigo").expect("arquivo antigo");
        let target = dir.path().join("alvo.png");
        fs::write(&target, b"alvo").expect("alvo");
        let link = dir.path().join("link.png");
        symlink(&target, &link).expect("link");
        let dangling = dir.path().join("quebrado.png");
        symlink(dir.path().join("nao-existe.png"), &dangling).expect("link quebrado");
        let folder = dir.path().join("pasta.png");
        fs::create_dir(&folder).expect("pasta");
        let before = names(dir.path());

        for out in [&existing, &link, &dangling, &folder] {
            let error = write_png_new(out, b"novo").expect_err("devia recusar");
            assert_eq!(error.kind(), ErrorKind::AlreadyExists, "{out:?}");
        }

        assert_eq!(fs::read(&existing).expect("ler"), b"antigo");
        assert_eq!(fs::read(&target).expect("ler"), b"alvo");
        assert_eq!(names(dir.path()), before);
    }

    #[test]
    fn a_missing_folder_is_not_reported_as_the_destination_existing() {
        let dir = Dir::new();
        let out = dir.path().join("nao-existe").join("captura.png");

        let error = write_png_new(&out, b"x").expect_err("devia falhar");

        assert_ne!(error.kind(), ErrorKind::AlreadyExists);
        assert!(!dir.path().join("nao-existe").exists());
    }
}

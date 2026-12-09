//! MEDIÇÃO DESCARTÁVEL (NÃO MESCLAR): vetores que o `Meter` da fatia 1b-1 não cobre (revisão do
//! delta): uma linha de alternância enorme e caminhos longos. Falha de propósito no fim para o CI
//! imprimir os números. Só contagens, tempos e VmHWM.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use herald_core::limits::Limits;
use herald_core::scan::scan;

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("herald-medicao-{}-{name}", std::process::id()));
    fs::create_dir(&p).expect("criar pasta");
    p
}

fn hwm_kib() -> String {
    fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("VmHWM"))
        .unwrap_or("VmHWM: ?")
        .to_string()
}

fn question_lines(n: usize) -> String {
    "?.md\n".repeat(n)
}

fn measure(label: &str, root: &Path, out: &mut String) {
    let t = Instant::now();
    let (tx, rx) = std::sync::mpsc::channel();
    let root = root.to_path_buf();
    std::thread::spawn(move || {
        let r = scan(&root, &Limits::default());
        let _ = tx.send(match &r {
            Ok(s) => (s.entries().len(), format!("{:?}", s.status())),
            Err(e) => (0, format!("erro {e:?}")),
        });
    });
    let (n, status) = rx
        .recv_timeout(std::time::Duration::from_secs(200))
        .unwrap_or((0, "TIMEOUT_200s".to_string()));
    let ms = t.elapsed().as_millis();
    out.push_str(&format!(
        "{label}: scan_ms={ms} entradas={n} status={status} {}\n",
        hwm_kib()
    ));
}

/// `dirs` pastas com `per_dir` arquivos `.md` cada, direto sob `base`.
fn flat(base: &Path, dirs: usize, per_dir: usize) {
    for d in 0..dirs {
        let sub = base.join(format!("d{d:04}"));
        fs::create_dir_all(&sub).expect("subpasta");
        for f in 0..per_dir {
            fs::write(sub.join(format!("file{f:05}.md")), b"x").expect("gravar");
        }
    }
}

/// Uma cadeia de `depth` pastas de 34 bytes com `files` arquivos na folha (caminho ~ depth*35).
fn deep(base: &Path, depth: usize, files: usize) -> usize {
    let mut cur = base.to_path_buf();
    let mut len = 0;
    for level in 0..depth {
        let name = format!("{}{level:02}", "d".repeat(32));
        len += name.len() + 1;
        cur = cur.join(name);
    }
    fs::create_dir_all(&cur).expect("cadeia");
    for f in 0..files {
        fs::write(cur.join(format!("file{f:05}.md")), b"x").expect("gravar");
    }
    len
}

#[test]
fn medicao_regex_grande() {
    let mut out = String::new();

    // A: UMA linha de alternância `{*a0,*a1,...}` de ~64 KiB (1 glob, 1 ponto por consulta).
    let a = tmp("a");
    flat(&a, 200, 100);
    let mut line = String::from("{");
    let mut i = 0;
    while line.len() < 65_000 {
        line.push_str(&format!("*a{i},"));
        i += 1;
    }
    line.push_str("*z}\n");
    fs::write(a.join(".gitignore"), &line).expect("gitignore");
    out.push_str(&format!(
        "A: bytes_da_linha={} alternativas={i}\n",
        line.len()
    ));
    measure("A_alternancia_1_glob_20000_arquivos", &a, &mut out);

    // B1: 1.000 globs `?.md`, 2.000 arquivos em caminho CURTO (linha de base do B2).
    let b1 = tmp("b1");
    flat(&b1, 20, 100);
    fs::write(b1.join(".gitignore"), question_lines(1_000)).expect("gitignore");
    measure("B1_1000_globs_2000_arquivos_caminho_curto", &b1, &mut out);

    // B2: os mesmos 1.000 globs, 2.000 arquivos em caminho de ~900 bytes (25 níveis de 35 bytes).
    let b2 = tmp("b2");
    let len = deep(&b2, 25, 2_000);
    fs::write(b2.join(".gitignore"), question_lines(1_000)).expect("gitignore");
    out.push_str(&format!("B2: bytes_do_caminho_da_pasta={len}\n"));
    measure("B2_1000_globs_2000_arquivos_caminho_longo", &b2, &mut out);

    for p in [&a, &b1, &b2] {
        let _ = fs::remove_dir_all(p);
    }
    panic!("MEDICAO (esperado falhar)\n{out}");
}

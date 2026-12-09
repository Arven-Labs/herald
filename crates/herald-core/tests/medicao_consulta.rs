//! MEDIÇÃO DESCARTÁVEL (NÃO MESCLAR): custo de `scan()` com `.gitignore` hostil (fatia 1b-1).
//! Falha de propósito no fim para o CI imprimir os números. Só contagens, tempos e VmHWM.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use herald_core::limits::Limits;
use herald_core::scan::scan;

fn tmp() -> PathBuf {
    let p = std::env::temp_dir().join(format!("herald-medicao-{}", std::process::id()));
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

fn files(dir: &Path, dirs: usize, per_dir: usize) {
    for d in 0..dirs {
        let sub = dir.join(format!("d{d:04}"));
        fs::create_dir_all(&sub).expect("criar subpasta");
        for f in 0..per_dir {
            fs::write(sub.join(format!("file{f:05}.md")), b"x").expect("gravar");
        }
    }
}

fn question_lines(n: usize) -> String {
    let mut s = String::new();
    for _ in 0..n {
        s.push_str("?.md\n");
    }
    s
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
    // Teto de 240 s por cenário: um travamento vira "TIMEOUT" em vez de pendurar o CI.
    let (n, status) = rx
        .recv_timeout(std::time::Duration::from_secs(240))
        .unwrap_or((0, "TIMEOUT_240s".to_string()));
    let ms = t.elapsed().as_millis();
    out.push_str(&format!(
        "{label}: scan_ms={ms} entradas={n} status={status} {}\n",
        hwm_kib()
    ));
}

#[test]
fn medicao_consulta() {
    let mut out = String::new();

    // Linha de base: 20.000 arquivos .md, `.gitignore` vazio.
    let base = tmp();
    files(&base, 200, 100);
    fs::write(base.join(".gitignore"), b"").expect("gitignore");
    measure("base_sem_regras_20000_arquivos", &base, &mut out);

    // F-ext em escala: N linhas `?.md` sobre os mesmos 20.000 arquivos (para achar o custo por
    // arquivo e por glob). Para no primeiro TIMEOUT, porque a thread pendurada distorceria o resto.
    for n in [100usize, 250, 500, 1_000, 2_000, 4_000] {
        if out.contains("TIMEOUT") {
            break;
        }
        fs::write(base.join(".gitignore"), question_lines(n)).expect("gitignore");
        measure(&format!("F-ext_{n}_globs_20000_arquivos"), &base, &mut out);
    }

    // F-pilha em escala: L níveis com G linhas cada, 5.000 arquivos na folha.
    for (layers, globs) in [(4usize, 250usize), (4, 1_000), (8, 500), (16, 250)] {
        if out.contains("TIMEOUT") {
            break;
        }
        let pile = tmp_sub(&base, &format!("pilha-{layers}x{globs}"));
        let mut cur = pile.clone();
        for level in 0..layers {
            fs::write(cur.join(".gitignore"), question_lines(globs)).expect("gitignore");
            cur = cur.join(format!("n{level}"));
            fs::create_dir(&cur).expect("nivel");
        }
        for f in 0..5_000 {
            fs::write(cur.join(format!("file{f:05}.md")), b"x").expect("gravar");
        }
        measure(
            &format!("F-pilha_{layers}x{globs}_globs_5000_arquivos"),
            &pile,
            &mut out,
        );
    }

    let _ = fs::remove_dir_all(&base);
    panic!("MEDICAO (esperado falhar)\n{out}");
}

fn tmp_sub(base: &Path, name: &str) -> PathBuf {
    // Fora de `base` para não entrar na varredura da linha de base: usa o irmão.
    let p = base.with_file_name(format!(
        "{}-{name}",
        base.file_name().and_then(|n| n.to_str()).unwrap_or("m")
    ));
    fs::create_dir(&p).expect("criar pasta irmã");
    p
}

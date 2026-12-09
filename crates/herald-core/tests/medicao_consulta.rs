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

    // F-ext: 13.000 linhas `?.md` (65.000 bytes) e os mesmos 20.000 arquivos.
    fs::write(base.join(".gitignore"), question_lines(13_000)).expect("gitignore");
    measure("F-ext_13000_globs_20000_arquivos", &base, &mut out);

    // F-pilha: 16 níveis, cada um com 13.000 linhas (1.040.000 bytes no total), 5.000 arquivos na folha.
    let pile = tmp_sub(&base, "pilha");
    let mut cur = pile.clone();
    for level in 0..16 {
        fs::write(cur.join(".gitignore"), question_lines(13_000)).expect("gitignore");
        cur = cur.join(format!("n{level}"));
        fs::create_dir(&cur).expect("nivel");
    }
    for f in 0..5_000 {
        fs::write(cur.join(format!("file{f:05}.md")), b"x").expect("gravar");
    }
    measure("F-pilha_16x13000_globs_5000_arquivos", &pile, &mut out);

    // F-dfa: uma linha `*a` seguida de 60.000 `?`, 2.000 arquivos.
    let dfa = tmp_sub(&base, "dfa");
    files(&dfa, 20, 100);
    fs::write(
        dfa.join(".gitignore"),
        format!("*a{}\n", "?".repeat(60_000)),
    )
    .expect("gitignore");
    measure(
        "F-dfa_1_glob_60000_interrogacoes_2000_arquivos",
        &dfa,
        &mut out,
    );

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

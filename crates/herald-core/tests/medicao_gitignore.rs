//! MEDIÇÃO DESCARTÁVEL (NÃO MESCLAR): custo de `Gitignore::matched` com um `.gitignore` de 64 KiB.
//! Falha de propósito no fim para o CI imprimir os números no log. Só contagens e tempos.

use std::path::Path;
use std::time::Instant;

use ignore::gitignore::GitignoreBuilder;

fn measure(label: &str, lines: &[String], out: &mut String) {
    let bytes: usize = lines.iter().map(|l| l.len() + 1).sum();
    let root = Path::new("/r");
    let t0 = Instant::now();
    let mut b = GitignoreBuilder::new(root);
    let mut errs = 0usize;
    for l in lines {
        if b.add_line(Some(root.to_path_buf()), l).is_err() {
            errs += 1;
        }
    }
    let gi = b.build();
    let build_us = t0.elapsed().as_micros();
    let gi = match gi {
        Ok(g) => g,
        Err(_) => {
            out.push_str(&format!("{label}: build=erro\n"));
            return;
        }
    };
    // 1.000 arquivos com nomes longos e profundos, mais 1.000 pastas.
    let mut paths = Vec::new();
    for i in 0..1000 {
        paths.push((
            format!("/r/a/b/c/d/e/f/g/h/arquivo_com_nome_comprido_{i:04}_aaaaaaaaaaaaaaaaaaaa.md"),
            false,
        ));
        paths.push((format!("/r/pasta_{i:04}/sub/outra"), true));
    }
    let t1 = Instant::now();
    let mut hits = 0usize;
    for (p, d) in &paths {
        if gi.matched(Path::new(p), *d).is_ignore() {
            hits += 1;
        }
    }
    let match_us = t1.elapsed().as_micros();
    out.push_str(&format!(
        "{label}: linhas={} bytes={bytes} erros_de_linha={errs} globs={} build_us={build_us} consultas={} match_us={match_us} ignorados={hits}\n",
        lines.len(),
        gi.num_ignores(),
        paths.len()
    ));
}

#[test]
fn medicao_gitignore() {
    let mut out = String::new();
    // 1) linhas simples até 64 KiB
    let simple: Vec<String> = (0..4000).map(|i| format!("padrao_{i:05}.log")).collect();
    measure("simples", &simple, &mut out);
    // 2) globs com muitos curingas
    let stars: Vec<String> = (0..1000)
        .map(|i| format!("**/*a*a*a*a*a*a*a*a*b{i:03}"))
        .collect();
    measure("curingas", &stars, &mut out);
    // 3) uma linha só de 64 KiB - 1
    let big = vec![format!("{}{}", "a*".repeat(32_000), "b")];
    measure("linha_unica_64k", &big, &mut out);
    // 4) alternativas e classes
    let cls: Vec<String> = (0..2000)
        .map(|i| format!("[a-z][0-9]{{a,b,c}}x{i:04}*"))
        .collect();
    measure("classes", &cls, &mut out);
    // 5) 1 MiB não é lido (teto 64 KiB): só confirma que 64 KiB exatos de linhas cabem
    let many: Vec<String> = (0..16_000).map(|i| format!("p{i:05}")).collect();
    measure("16000_linhas_curtas", &many, &mut out);
    panic!("MEDICAO (esperado falhar)\n{out}");
}

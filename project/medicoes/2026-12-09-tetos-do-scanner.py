"""Medicao herald (ADR 0006): tamanho dos arquivos que a lista de permissao deixaria passar.

Le so a lista de arquivos RASTREADOS (`git ls-files`) de repositorios do dono e o
tamanho de cada um. Imprime so inteiros com rotulo fixo: nunca nome nem conteudo.
Uso: python3 -I 2026-12-09-tetos-do-scanner.py <raiz que contem os repositorios> <repo>...
"""
import os
import stat
import subprocess
import sys

RAIZ = sys.argv[1]
REPOS = sys.argv[2:]
TEXTO = {"", ".md", ".rst", ".txt", ".adoc"}
MANIFESTOS = {"package.json", "cargo.toml", "pyproject.toml", "pubspec.yaml",
              "go.mod", "gemfile", "composer.json", "pom.xml", "build.gradle"}


def pct(v, p):
    if not v:
        return 0
    v = sorted(v)
    return v[min(len(v) - 1, int(len(v) * p / 100))]


def classe(rel):
    partes = rel.split("/")
    nome = partes[-1].lower()
    ext = os.path.splitext(nome)[1]
    if nome in MANIFESTOS or (nome.startswith("requirements") and ext == ".txt"):
        return "manifesto"
    if nome.startswith("readme") and ext in TEXTO:
        return "readme"
    if ext in TEXTO - {""} and any(p.lower() in ("docs", "doc") for p in partes[:-1]):
        return "doc"
    if ext in TEXTO - {""} and partes[0].lower() == "project":
        return "project_fora_da_lista"
    return "outro"


tam = {"readme": [], "manifesto": [], "doc": [], "project_fora_da_lista": [], "outro": []}
permitidos_por_repo = []
bytes_permitidos_por_repo = []
total = 0
lidos = 0

for r in REPOS:
    d = os.path.join(RAIZ, r)
    if not os.path.isdir(os.path.join(d, ".git")):
        continue
    lidos += 1
    out = subprocess.run(
        ["git", "-C", d, "-c", "core.fsmonitor=false", "ls-files", "-z"],
        capture_output=True, check=True).stdout
    n_perm = 0
    b_perm = 0
    for b in (x for x in out.split(b"\0") if x):
        rel = os.fsdecode(b)
        st = os.lstat(os.path.join(d, rel))
        total += 1
        if not stat.S_ISREG(st.st_mode):
            continue
        c = classe(rel)
        tam[c].append(st.st_size)
        if c in ("readme", "manifesto", "doc"):
            n_perm += 1
            b_perm += st.st_size
    permitidos_por_repo.append(n_perm)
    bytes_permitidos_por_repo.append(b_perm)

soma = sum(len(v) for v in tam.values())
assert soma == total, "a soma das categorias nao bate com o total"
permitidos = tam["readme"] + tam["manifesto"] + tam["doc"]
print(f"repos_lidos={lidos} arquivos_rastreados={total} soma_categorias={soma}")
for c, v in tam.items():
    print(f"{c}: n={len(v)} max={max(v) if v else 0} p95={pct(v, 95)} soma={sum(v)}")
print(f"permitidos: n={len(permitidos)} max={max(permitidos)} p95={pct(permitidos, 95)} "
      f"soma={sum(permitidos)}")
print(f"permitidos_por_repo_max={max(permitidos_por_repo)} "
      f"bytes_permitidos_por_repo_max={max(bytes_permitidos_por_repo)}")
print(f"permitidos_acima_de_64KiB={sum(1 for x in permitidos if x > 65536)} "
      f"acima_de_256KiB={sum(1 for x in permitidos if x > 262144)}")

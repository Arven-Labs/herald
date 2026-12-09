# herald: Log de sessões

Mais recente no topo.

### 2026-12-09 — Sessão 4, corte do MVP (P-05, ADR 0006)

- **Sessão individual, plan mode.** O dono adiou P-02 (nome) e P-06 (licença do conteúdo gerado): "primeiro útil para mim". Registrado no `PENDING` como adiadas, sem bloqueio.
- **Decisões do dono:** P-05 antes da P-03; fatia 1 = núcleo `herald-core` mais CLI `scan`, sem Tauri, LLM, banco, rede nem `git`; tetos por medição.
- **Medição** (VM, `git ls-files` de 11 repos do workspace; `lume` não é repo git; script que só imprime inteiros): 5.205 arquivos rastreados, 0 symlinks; README max 15.492 B, manifesto max 7.321 B, doc p95 92.231 B (max 1.533.861), maior repo 1.386 arquivos, profundidade max 12, componente max 70 B. Soma das categorias conferida (5.205). Limites: só arquivos rastreados (subestima árvore sem `.gitignore`), amostra do dono, 0 symlinks na amostra.
- **Resultado:** ADR 0006 com 7 fatias (0 a 6), a fatia 1 e seus contratos de teste, lista de permissão e tetos como **hipóteses de folga**. O spike de captura virou a fatia 5; o trecho da ADR 0004 que o dava como primeiro item foi atualizado.
- **Limite honesto:** a fatia 1 não entrega o perfil do produto (SPEC §5.2); ele só chega na fatia 4.
- **Auditoria:** (preencher com o resultado do `security-auditor` antes de tirar o PR de rascunho).
- **Fica:** P-03, P-07, P-08; fatia 0 (CI Rust) pede confirmação do dono.

### 2026-12-09 — Sessão 3, modelo de ameaças (P-04, ADR 0005)

- **Sessão individual, plan mode.** O dono escolheu a P-04 e decidiu três pontos, todos na opção recomendada: `git` do sistema por processo no clone, lista de permissão para o que vai ao provedor, falhar fechado sem Secret Service.
- **Medido na VM** (git 2.56.1, repositório hostil de mentira em pasta do scratchpad, só `git`, sem build): `GIT_ALLOW_PROTOCOL=https` recusa o transporte `file`; submódulo `ext::` recusado e o comando não roda; `.githooks/` rastreado não é executado no clone; symlink para fora chega como symlink. **Não medido:** clone `https` real, filtros `.gitattributes`, LFS.
- **Lido na fonte:** a CSP do Tauri só vale se definida em `tauri.conf.json` (v2.tauri.app/security/csp). O erro do `keyring` 4.2.0 sem daemon **não foi lido** (README sem o caso; página de erro do docs.rs não achada): P-08.
- **1ª versão da ADR:** 10 ameaças, controles, o que foi medido ou lido, contratos de teste.
- **Auditoria** (`security-auditor`, PR #3): sem segredo nem dado pessoal; 9 importantes e 6 sugestões, todos de texto, aplicados na ADR (agora 13 ameaças). O auditor **mediu** na VM (git 2.56.1): `core.fsmonitor` no `.git/config` executa em `git status` e `git ls-files` (T11: o app não roda `git` em pasta local); o filtro global do usuário executa no clone (T4: ambiente isolado); `ext::` é recusado também sem `GIT_ALLOW_PROTOCOL`, então a minha medição de submódulo **não provava o controle** (corrigido na tabela). Também entraram: TOCTOU e arquivos especiais (T5), nomes com controle e bidi (T12), exfiltração por imagem em Markdown (T3 e T8), checagem de IP no resolvido (T7), persistência e export (T13), versão mínima do `git`.
- **Releitura do delta** (`security-auditor`, `c6789cf..960ec58`): sem crítico nem alto; 4 importantes e 6 menores, todos de texto, aplicados: regex da URL (medido: sem escapar o `.` passa `githubXcom`, e `a/..` passa), `-c filter.lfs.smudge=` sozinho não basta (medido), `check-ignore` também executa o `fsmonitor` (medido, 6 comandos executam e 6 não), redirecionamento do clone como controle pendente, ambiente do `git` construído do zero, duas listagens (ao usuário e ao prompt), lista de nomes de segredo, delimitador criptográfico, zip fora do escopo do SPEC. Só leitura, sem medição: `chromiumoxide`, crate `ignore`, `keyring`, `git-lfs` real, clone `https` real, Windows e macOS.
- **Mudança minha, fora do plano:** propostas desta sessão, não decisões do dono, que mudam o desenho, marcadas na ADR como "aguardam o aceite do dono ao mesclar": T11 (não rodar `git` em pasta local), T4 (ambiente isolado e URL validada), **T10 (proíbe a "Future Extension" da §5.3, mais estrita que a §8.5: muda produto)**, T7 (proxy de IP), T2 (prévia do envio) e T13. O `SPEC.md` **não foi alterado** e fica em divergência até o aceite. O merge aprova o modelo, não os mecanismos do P-08. Reversível: é texto.
- **P-04 rebaixado:** de "resolvida" para "modelo resolvido, mecanismos no P-08"; o P-08 ganhou 6 mecanismos e 6 leituras, e o spike da P-05 só começa depois do mecanismo de IP.
- **Fica:** P-02, P-03, P-05 a P-08.

### 2026-12-08 — Sessão 2, stack do app desktop (P-01, ADR 0004)

- **Sessão individual, plan mode.** O dono escolheu atacar a P-01.
- **Medição na VM** (Arch, Python 3.14.10, Playwright 1.65.3, PyInstaller 6.22.3, Chromium 159): sidecar PyInstaller `onefile` com Playwright sem navegador = 67.673.312 bytes, build 23,8 s, processo inteiro 1,02 a 1,09 s (captura 0,31 a 0,37 s); Chromium 414 MB, headless shell 282 MB. Só Linux, uma máquina, página `data:`. Não medido: instalador Tauri, Windows, macOS, `onedir`, `chromiumoxide`.
- **Primeira rodada falhou:** faltavam 8 bibliotecas do sistema (`libatk` e outras) e o script usava `bc`, ausente na VM. O dono instalou `at-spi2-core libxcomposite libxdamage libxrandr libxkbcommon alsa-lib` na VM; o script foi corrigido e rodou completo.
- **Decisão do dono, contra a recomendação da IA (a, sidecar Python, confiança média):** (b) Tauri com backend em Rust. ADR 0004 registra os dois lados, a regra do crate de negócio separado e a captura atrás de fronteira própria.
- **Dependências** (crates.io, 2026-12-08): `chromiumoxide` 0.9.1, última release 2026-02-25 (9 meses), MIT OR Apache-2.0; `headless_chrome` 1.0.22 como reserva. Veredito: adotar com ressalva, confiança baixa, até o spike.
- **Auditoria** (`security-auditor`, PR #2): sem segredo nem dado pessoal; números conferidos contra crates.io e GitHub. 5 achados importantes, todos de texto, aplicados: riscos da captura por CDP, sandbox e canal de CDP, integridade do Chromium baixado, `keyring` sem Secret Service no Linux, spike só depois do P-04. Sugestões aplicadas: "sem Python" não reduz superfície, webview do Tauri, condição da medição, referência ao workspace privado. Fora do que foi lido: o código do `chromiumoxide` e do `keyring` (premissas de ameaça, não achados).
- **Novo:** P-07 (origem do Chromium). P-05 ganhou o spike como primeiro item da fatia.
- **Não verificado:** nenhum build Tauri, nenhum teste do `chromiumoxide`, `cargo audit` e `cargo tree` não rodados; nomes dos pacotes de sistema vieram de memória e a conferência foi o `ldd` (nenhuma biblioteca faltando depois).
- **Fica:** P-02 a P-07.

### 2026-12-08 — Sessão 1, projeto criado (Fase 0 só docs)

- **Sessão individual, plan mode.** O dono trouxe o PRD "AI Marketing Studio", que virou este projeto.
- **Decisões do dono:** repo `Arven-Labs/herald`, público, MIT; nome `herald` (escolhido entre sugestões); stack decidida na Fase 0 com ADR; "Fase 1" = criar o projeto e as decisões, sem código.
- **Feito:** `SPEC.md` (PRD com títulos numerados em Markdown e o nome do projeto na linha de status; conteúdo igual), `OVERVIEW`, `INDEX`, `PENDING` (P-01 a P-06), ADRs 0001 a 0003, `LICENSE`, `README`, `SECURITY.md`, template de PR e job `guard`.
- **Auditoria:** `security-auditor` leu os 13 arquivos antes de publicar: nenhum achado crítico, alto ou médio. Aplicado: `permissions: contents: read` no workflow do guard.
- **Publicado:** `Arven-Labs/herald`, público, MIT, commit inicial `a9f3012` direto na `main`; `guard` verde na `main`. Depois: ruleset `protect-main` (`29048889`), secret scanning, push protection, alertas do Dependabot, `delete_branch_on_merge` e private vulnerability reporting, tudo lido de volta pela API.
- **Não verificado:** disponibilidade do nome (marca, pacotes; no GitHub só `Arven-Labs/herald`), push direto na `main` para ver o bloqueio, push protection com segredo de verdade.
- **Fica:** resolver as pendências da Fase 0 (P-01 a P-06).

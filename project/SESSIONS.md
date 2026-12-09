# herald: Log de sessões

Mais recente no topo.

### 2026-12-09 — Sessão 3, modelo de ameaças (P-04, ADR 0005)

- **Sessão individual, plan mode.** O dono escolheu a P-04 e decidiu três pontos, todos na opção recomendada: `git` do sistema por processo no clone, lista de permissão para o que vai ao provedor, falhar fechado sem Secret Service.
- **Medido na VM** (git 2.56.1, repositório hostil de mentira em pasta do scratchpad, só `git`, sem build): `GIT_ALLOW_PROTOCOL=https` recusa o transporte `file`; submódulo `ext::` recusado e o comando não roda; `.githooks/` rastreado não é executado no clone; symlink para fora chega como symlink. **Não medido:** clone `https` real, filtros `.gitattributes`, LFS.
- **Lido na fonte:** a CSP do Tauri só vale se definida em `tauri.conf.json` (v2.tauri.app/security/csp). O erro do `keyring` 4.2.0 sem daemon **não foi lido** (README sem o caso; página de erro do docs.rs não achada): P-08.
- **Resultado:** ADR 0005 com 10 ameaças e controles, atacantes e fronteiras, o que foi medido ou lido, contratos de teste para a P-05. P-04 resolvida; P-05 ganhou lista de permissão e tetos para fixar; P-08 nova com as hipóteses que sobraram.
- **Auditoria:** (preencher com o resultado do `security-auditor` antes de tirar o PR de rascunho).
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

# 0007: Casca Tauri (fatia 2a): corte 2a/2b, a webview não escolhe caminho, CSP e ACL executado

**Data:** 2026-12-12

## Contexto
A ADR 0006 define a fatia 2 como "Tauri e tela importar e ver o scan, com CSP e capabilities (ADR 0005, T8) e tetos configuráveis", sem dividi-la. A fatia 2a (Sessão 9, PR #64) entregou a casca; este registro fixa o que ela decidiu e o que a ADR 0006 não diz. Tudo aqui foi lido no código da `main` em 2026-12-12 (`src-tauri/src/lib.rs`, `build.rs`, `tauri.conf.json`, `capabilities/default.json`, `tests/`).

## Decisões
1. **Corte 2a/2b (dono, 2026-12-12).** A 2a é a casca: comandos Rust, CSP, capabilities e uma tela mínima **sem npm** (`ui/index.html` e `ui/main.js`, só `textContent`). A 2b traz React, TypeScript e Tailwind (ADR 0004). A fatia 3 (SQLite) segue depois da 2b.
2. **`src-tauri/` fica fora do workspace Cargo** (dono): `[workspace]` vazio, `Cargo.lock` próprio, `rust-version = "1.94"`, workflow `desktop.yml` novo com jobs `desktop` e `desktop-audit`. O job `rust` não ganhou dependência de webkit. Custo: dois locks e um workflow a mais. `desktop` e `desktop-audit` são checks obrigatórios do ruleset `protect-main` desde 2026-12-12.
3. **A webview não escolhe caminho (ADR 0005, T8).** O seletor de pasta abre no Rust (`blocking_pick_folder` em `spawn_blocking`). O único dado que a webview manda é `LimitsInput`: 12 campos `Option<u64>`, `deny_unknown_fields`, sem campo de caminho. A resposta é o mesmo texto da CLI (`herald_core::render`), com caminhos escapados. Descartado: a webview chamar `dialog:open` ou passar um caminho (um nome de arquivo hostil com script varreria qualquer pasta).
4. **ACL do app executado, não só configurado.** O `build.rs` usa `AppManifest::new().commands(&["import_folder"])`; sem ele o Tauri só confere o ACL de comando de plugin, e um comando do app ficaria aberto à webview (lido em `tauri` 2.13.0, `webview/mod.rs`). A capability `default` dá à janela `main` só `allow-import-folder`: sem `dialog:*`, `fs:*`, `shell`, `opener`. `tests/acl.rs` (3 testes, `tauri::test` com o contexto real) prova que comandos de plugin são recusados, que comando do app fora do manifesto é recusado e que `import_folder` passa do ACL.
5. **CSP** em `tauri.conf.json`: `default-src 'self'; img-src 'self' data:; connect-src ipc: http://ipc.localhost; frame-src 'none'; object-src 'none'; base-uri 'none'`. Sem `unsafe-inline`, `unsafe-eval` nem host remoto. Os valores de `ipc:` e `http://ipc.localhost` batem com a doc do `tauri-utils` 2.11.0; **a CSP efetiva só a janela real prova**, e ninguém a abriu (P-12).
6. **Uma importação por vez.** `ImportGuard` (`AtomicBool`, `compare_exchange`) devolve `Held`, que solta no `Drop` (fim, erro e pânico). Ordem em `import_capped`: ocupado, tetos, seletor, `canonicalize`, varredura, texto, teto de texto. Cancelar e falha do seletor têm o mesmo texto (a API só devolve `None`).
7. **Teto de 4 MiB na resposta (`MAX_REPLY_BYTES`).** Listagem acima disso vira `Kind::TooLarge`, sem lista parcial. **O valor é hipótese: nunca foi medido** no IPC real. O texto do erro não sugere reduzir os tetos, porque eles só abortam a varredura e não encolhem a listagem.

## Alternativas descartadas
- Tauri dentro do workspace Cargo: faria o job `rust` instalar webkit e ficar mais lento.
- Estrutura (tabelas) no DTO em vez do texto da CLI: zero código novo no núcleo e a mesma saída já auditada e mutada; só a 2b precisa de estrutura.
- Deixar o ACL só por leitura: a auditoria pediu o teste executado (I-3) e ele passou de primeira.

## Consequências
- Qualquer comando novo do app precisa entrar no `AppManifest` **e** na capability; os testes de `config.rs` e `acl.rs` quebram se um dos dois ficar para trás.
- **Não verificado por ninguém:** janela real, CSP efetiva, IPC com `withGlobalTauri`, seletor de pasta sem portal XDG, JS em execução, Windows e macOS, o teto de 4 MiB medido. Lista completa no P-12 do `PENDING.md`.
- A 2b herda a CSP e a regra "a webview não escolhe caminho"; trocar `withGlobalTauri` por um bundler muda a CSP e o ACL e pede nova leitura.

# 0008: Projetos persistidos (fatia 3): crate `herald-store`, SQLite com `rusqlite`, registro mínimo em disco

**Data:** 2026-12-13

## Contexto
A ADR 0006 define a fatia 3 como "projetos persistidos (SQLite): vários projetos sobrevivem a reabrir o app". A ADR 0004 já escolheu SQLite e deixou a biblioteca de fora (linha 52). A ADR 0005 (T13) deixou pendente o que vai ao disco. A SPEC §7.4 lista muito mais coisa para o SQLite (perfis, análises, gerações), mas isso é das fatias 4 e seguintes. Esta ADR cobre só o registro de projetos.

## Decisões
1. **Crate `crates/herald-store` no workspace da raiz** (leitura do `arquiteto`, 2026-12-13). Cumpre a ADR 0004 ("persistência num crate separado do `src-tauri`") e a SPEC §7.5 (lógica independente do runtime). É testado pelo job `rust`, sem as libs do webkit (como o núcleo, ADR 0007 decisão 2). Não fica no `herald-core` (crate de segurança, sem banco, ADR 0006) nem no `src-tauri` (os testes só rodariam no job `desktop`). Reverter: apagar a pasta, uma linha de `members` e as entradas do lock.
2. **`rusqlite` 0.44.0 com a feature `bundled`, fixada com `=`** (dono, 2026-12-13). Medido em 2026-12-13: MIT, mantenedores `thomcc` e `gwenn` no registro, `rust-version` 1.89 no `Cargo.toml` da 0.44.0, 13 crates transitivas (todas MIT, Apache-2.0 ou Zlib), nenhuma com aviso no OSV (controle: o OSV devolve os 3 RUSTSEC do `serde_json` 1.0.154), SQLite embutido 3.55.0, `build.rs` com `cc`, `links = "sqlite3"`. O `unsafe` fica dentro da dependência; o nosso crate segue com `forbid(unsafe_code)`. **Descartadas:** `sqlx` (assíncrono, MSRV 1.94, pesado para poucas linhas; só compensaria numa troca para Postgres, que hoje é YAGNI, SPEC §7.5) e `tauri-plugin-sql` (expõe o banco à webview, contra a ADR 0005 T8). O crate novo declara `rust-version = "1.89"` (o workspace declara 1.88).
3. **O que fica em disco (T13): só o registro.** Tabela `projects(id INTEGER PRIMARY KEY AUTOINCREMENT, root BLOB NOT NULL UNIQUE)` e `PRAGMA user_version = 1`. Nenhum conteúdo de arquivo, nenhum nome de arquivo, nenhuma listagem. **Atenção:** o `root` contém o nome completo da pasta, que é texto não confiável; o que se evita é gravar *mais* do que o caminho. O nome de exibição **não é gravado** (uma coluna a menos e nada que dessincronize); a casca o deriva de `file_name(root)` na leitura. O `escape` do núcleo neutraliza só controle e bidi; HTML é defesa do React, da CSP e de `app/src/sources.test.ts` (ADR 0007), não do `escape`.
4. **O caminho gravado é a raiz canônica** (dono, 2026-12-13), a que o scan de fato varre. `link`, `link/` e o destino viram o mesmo projeto. A canonicalização é da casca (PR B); o store grava os bytes que recebe. Limite: se o link mudar de destino, o projeto continua no destino antigo.
5. **API fechada, sem vazamento do `rusqlite`.** `Error` com variantes fixas (`Unavailable`, `NotFound`, `Full`, `NewerVersion`, `NotADatabase`), sem `#[from] rusqlite::Error` nem texto do SQLite (que poderia chegar à webview). `ProjectId(i64)` newtype. `Project { id, root: PathBuf }` sem `serde`. O store não depende do `herald-core`: DTO, nome e escape moram na casca.
6. **Falha fechada, sem apagar nada.** `Store::open(dir)` recusa arquivo que não é SQLite e `user_version` maior que o do app, e **não** o altera. Quem escolhe o que fazer com a recusa é a casca (PR B): o app abre sem persistência e a tela diz que os projetos não puderam ser salvos. Sem recuperação automática de banco corrompido (limite no PENDING).
7. **Permissões:** pasta `0700` e arquivo `0600`, definidos pelo código antes de o SQLite abrir, inclusive em pasta já existente com `0755`. Não conferido na ADR: o modo do `-journal` e do `-wal`; um teste mede e o registro diz o que saiu.
8. **Limites de tamanho:** no máximo 1.000 projetos (`add` de caminho já registrado devolve o id existente, mesmo com o teto cheio), e `list()` leva `LIMIT` (o arquivo pode ser editado por fora). `busy_timeout` de 2 s; esquema e `user_version` criados numa transação `BEGIN IMMEDIATE`.

## Alternativas
Gravar também o último scan (rejeitado pelo dono: grava em disco nomes que hoje só existem na memória). Gravar o caminho como escolhido no seletor (rejeitado: três projetos para o mesmo lugar e `open` pode varrer outra pasta). Gravar os dois (YAGNI: nenhum consumidor).

## Consequências
- Pasta de dados do app vem de `app_data_dir()`, que deriva do `identifier` do `tauri.conf.json`: renomeá-lo deixa o banco órfão em silêncio.
- O build ganha um compilador C (`cc`) e a auditoria passa a olhar o SQLite embutido; o `Cargo.lock` da raiz e o do `src-tauri` precisam do mesmo `libsqlite3-sys` (conferido no PR B).
- Remover um projeto apaga só a linha do registro; nunca toca na pasta do usuário.

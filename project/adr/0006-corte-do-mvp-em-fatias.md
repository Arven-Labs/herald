# 0006: Corte do MVP em fatias; a 1ª é um núcleo com CLI de varredura

**Data:** 2026-12-09

## Contexto
O PRD lista 13 funcionalidades (`SPEC.md` §3.1) e 5 fases (§11). As ADRs 0004 (stack) e 0005 (ameaças) já estão fechadas, mas não há ordem de entrega. O dono quer algo **útil para ele primeiro**; nome, marca e licença do conteúdo gerado (P-02, P-06) ficam para depois, por decisão dele em 2026-12-09, e **não bloqueiam** nada daqui.

A ADR 0005 deixou para esta ADR a **lista exata de permissão** e os **tetos numéricos**.

## Decisões do dono (2026-12-09)
1. **Ordem das frentes:** P-05 (este corte) antes da P-03 (provedores).
2. **Fatia 1:** **crate de núcleo (`herald-core`) mais CLI `herald scan <pasta>`**. Sem Tauri, sem tela, sem LLM, sem banco, sem rede, sem `git`.
3. **Tetos:** saem de **medição** nos repos do workspace.

## Fatias (cada uma é um PR ou poucos)

| # | Fatia | Entrega testável | Depende de |
|---|---|---|---|
| 0 | Esqueleto do repo Rust (workspace Cargo) e **CI Rust**: fmt, clippy `-D warnings`, test | `cargo test` verde no CI | **confirmação do dono** (mudar CI é AGENTS.md §4) |
| 1 | **`herald-core` (scanner) e CLI `scan`** | Varre uma pasta local e imprime **duas listagens**: a mostrada ao usuário (com o motivo de cada "ignorado") e a que iria ao prompt (só o permitido) | fatia 0; avaliação das dependências (`padrao/dependencias-novas.md`) |
| 2 | Tauri e tela "importar e ver o scan" | Escolher a pasta e ver as duas listagens; CSP e capabilities (ADR 0005, T8) | fatia 1; build no PC do dono (ADR 0017) |
| 3 | Projetos persistidos (SQLite) | Vários projetos sobrevivem a reabrir o app | fatia 2 |
| 4 | Provedor de LLM, keyring e **perfil do produto** editável (SPEC §5.2) | Perfil com confirmado, inferido e suposição; edição; persistência; T9 | P-03; P-08 (a) |
| 5 | **Spike de captura** e screenshots (SPEC §5.3) | URL local, viewport, `full_page` | P-07; P-08 item 1; o `security-auditor` lê o plano |
| 6 | Copy (§5.5), imagens (§5.6) e export (§5.7) | Pacote exportado | provedor de imagem |

O clone do GitHub (ADR 0005, T4) entra entre as fatias 3 e 4, quando o dono quiser: o SPEC o lista no MVP, mas a fatia 1 só precisa de pasta local.

## Fatia 1: o que fica fixado

**Forma:** `herald-core` é biblioteca e **não depende da CLI**; `herald-cli` é um cliente dela. O Tauri (fatia 2) será outro cliente. Isso é o `padrao/modularidade.md` (núcleo funciona sozinho, testado sem janela) e o PRD §7.5.

**Comando:** `herald scan <pasta>`. Saída: lista **ao usuário** (cada item com `permitido` ou `ignorado: <motivo>`) e lista **ao prompt** (só os permitidos, só caminho e tamanho). Código de saída diferente de zero se a raiz não existe, não é pasta ou excede um teto de varredura.

**O que a fatia 1 NÃO faz:** gerar perfil, chamar provedor, persistir, abrir rede, rodar `git` (ADR 0005, T11), ler `.git/` ou `.gitmodules`.

### Lista de permissão (proposta, ADR 0005, T2)
Decidida por **nome canônico e extensão, sobre arquivo regular**, depois de excluir os padrões de segredo da ADR 0005. Entram:
- `README*` (qualquer extensão);
- manifestos: `package.json`, `Cargo.toml`, `pyproject.toml`, `pubspec.yaml`, `go.mod`, `Gemfile`, `composer.json`, `pom.xml`, `build.gradle`, `requirements*.txt`;
- documentação: `*.md`, `*.rst`, `*.txt`, `*.adoc` dentro de `docs/` ou `doc/`.

**Não entram, e portanto nunca vão ao prompt:** código-fonte (decisão sobre "trechos de código" fica para a fatia 4, quando houver quem os consuma), lockfiles, qualquer outro arquivo. Os lockfiles e o resto aparecem na lista ao usuário como `ignorado: fora da lista`. A convenção `project/` deste workspace **não** é tratada como documentação genérica.

### Tetos (proposta, derivados da medição abaixo)

| Teto | Valor proposto | Medido | Estado |
|---|---|---|---|
| Leitura de arquivo permitido | 262.144 B (256 KiB) | README max 15.492; manifesto max 7.321; doc p95 92.231, p99 625.658, max 1.533.861 | Hipótese de corte: documentos entre p95 e o teto passam; os acima ficam `ignorado: acima do teto`, nunca truncados |
| Arquivos visitados por varredura | 50.000; acima disso a varredura **aborta** (falha fechada), em vez de devolver lista parcial | Maior repo rastreado: 1.386 | Hipótese. Árvore **não rastreada** (por exemplo `node_modules`) é bem maior que a medida |
| Profundidade de caminho | 32 componentes | Máximo 12 | Hipótese de folga |
| Componente de nome | 255 B (limite comum de sistema de arquivos) | Máximo 70 | Hipótese de folga |
| Caminho inteiro | 1.024 B | Máximo 128 | Hipótese de folga |

**Medição (2026-12-09, VM, `git ls-files` de 11 repos do workspace; script que imprime só inteiros com rótulo fixo, sem nome de arquivo nem conteúdo):** 5.205 arquivos rastreados, `regulares=5205 symlinks=0 nao_regulares=0`; categorias: README 42 (max 15.492; p95 12.449), manifesto 67 (max 7.321; p95 4.461), lockfile 32 (max 424.397), doc 323 (max 1.533.861; p95 92.231; p99 625.658), outro 4.741 (max 876.576; p95 34.051). **A soma das categorias (5.205) confere com o total.** Bytes rastreados: 62.879.276.

**Limites da medição:** 11 dos 12 repos (o `lume` não é repositório git aqui); **só arquivos rastreados**, ou seja, depois do `.gitignore`, o que subestima a árvore de uma pasta importada sem ele; amostra de projetos do dono (Rust, Dart, Python, TypeScript); a categoria "doc" é uma heurística de caminho e inclui registros longos, por isso o máximo de 1,5 MB; **symlinks e arquivos especiais: 0 na amostra, então ela não diz nada sobre a frequência deles** (o controle da ADR 0005, T5, não depende disso). Os tetos são **configuráveis** a partir da fatia 2.

### Contratos de teste da fatia 1
Cada linha vira teste; os de segurança também passam por mutação (AGENTS.md §3 D):
- symlink direto, em componente intermediário e trocado depois da listagem: não é lido nem entra como conteúdo (T5);
- FIFO e arquivo de dispositivo: recusados (T5);
- `..` e caminho absoluto recusados (T5);
- arquivo acima do teto: aparece como `ignorado: acima do teto`, nunca truncado (T6);
- `.git/config` com `core.fsmonitor` apontando para um marcador, e o app **não executa nada**: o marcador não aparece (T11);
- `.git/` e `.gitmodules` em nenhuma das duas listagens;
- nome com `\n` e outro com U+202E: escapados na listagem; não fecham o bloco (T12);
- nome de item excluído **não** aparece na lista ao prompt, e aparece na lista ao usuário com o motivo (T2);
- `.ENV`, `Credentials` e `prod.env` excluídos (caixa ignorada, T2);
- raiz inexistente, ou arquivo no lugar de pasta: saída diferente de zero com mensagem;
- varredura acima do teto de arquivos aborta, sem lista parcial.

### Dependências a avaliar na fatia 1 (não decididas aqui)
- Leitura de `.gitignore`: parser próprio ou a crate `ignore`. **Hipótese, não lida:** que a `ignore` só parseia e não executa nada, e que sobe aos diretórios pai (ADR 0005, T11); avaliação em `padrao/dependencias-novas.md` no PR da fatia.
- Abertura sem seguir link: `openat` com `O_NOFOLLOW` ou uma crate de capability. Mecanismo pendente do P-08 item 4; decidido no plano da fatia.
- Classes de caractere de controle e bidi (T12): tabela própria de faixas, para não adicionar dependência por uma lista curta (a decidir no plano).
- **Toda dependência nova pede aprovação do dono** (AGENTS.md §3 E).

## Alternativas descartadas
- **Começar pela tela (Tauri):** mistura build do Tauri, que só roda no PC do dono (ADR 0017), com a lógica de segurança, e atrasa o ciclo de teste.
- **Começar pelo perfil com LLM:** é o valor do produto, mas depende de P-03, keyring e P-08(a), e entraria sobre um scanner que ainda não foi testado.
- **Fatia vertical fina (pasta, scan, perfil mínimo, tela):** uma entrega maior e mais difícil de revisar; vai contra a regra de mudanças pequenas e revisáveis.

## Consequências
- **A fatia 1 sozinha não entrega o valor principal do produto** (o perfil, SPEC §5.2, "core component"): ele só chega na fatia 4. O que ela entrega é a fronteira de confiança nº 1 da ADR 0005, testada, e uma CLI útil para ver, antes de qualquer IA, **o que o herald enviaria** de um projeto.
- A fatia 0 e cada dependência da fatia 1 pedem confirmação do dono (§4 e §3 E); o `security-auditor` lê a fatia 1 antes de sair de rascunho (parsing de entrada externa).
- Os valores dos tetos são hipóteses de folga sobre uma amostra pequena; a primeira rodada em repos de outro perfil pode mostrar que estão apertados ou frouxos, e isso entra no registro, não no código escondido.
- Esta ADR não escolhe provedor (P-03), origem do Chromium (P-07) nem os mecanismos do P-08.

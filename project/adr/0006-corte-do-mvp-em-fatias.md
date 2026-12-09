# 0006: Corte do MVP em fatias; a 1ª é um núcleo com CLI de varredura

**Data:** 2026-12-09

## Contexto
O PRD lista 13 funcionalidades (`SPEC.md` §3.1) e 5 fases (§11). As ADRs 0004 (stack) e 0005 (ameaças) já estão fechadas, mas não há ordem de entrega. O dono quer algo **útil para ele primeiro**; nome, marca e licença do conteúdo gerado (P-02, P-06) ficam para depois, por decisão dele em 2026-12-09, e **não bloqueiam** nada daqui.

A ADR 0005 deixou para esta ADR a **lista exata de permissão** e os **tetos numéricos**. **Tudo o que esta ADR fixa para a fatia 1 é proposta**: o merge a aceita como proposta, e o plano da fatia 1 a confirma ou ajusta.

## Decisões do dono (2026-12-09)
1. **Ordem das frentes:** P-05 (este corte) antes da P-03 (provedores).
2. **Fatia 1:** **crate de núcleo (`herald-core`) mais CLI `herald scan <pasta>`**. Sem Tauri, sem tela, sem LLM, sem banco, sem rede, sem `git`.
3. **Tetos:** saem de **medição** nos repos do workspace.

## Fatias (cada uma é um PR ou poucos)

| # | Fatia | Entrega testável | Depende de |
|---|---|---|---|
| 0 | Esqueleto do repo Rust (workspace Cargo) e **CI Rust**: fmt, clippy `-D warnings`, test | `cargo test` verde no CI | **confirmação do dono** (mudar CI é AGENTS.md §4) |
| 1 | **`herald-core` (scanner) e CLI `scan`** | Varre uma pasta local e imprime **duas listagens** de **nomes e tamanhos**: a mostrada ao usuário (com o motivo de cada "ignorado") e a que iria ao prompt (só o permitido) | fatia 0; avaliação das dependências; P-08 item 4 (abrir sem seguir link) |
| 2 | Tauri e tela "importar e ver o scan" | Escolher a pasta e ver as duas listagens; CSP e capabilities (ADR 0005, T8); tetos configuráveis | fatia 1; build no PC do dono (ADR 0017) |
| 3 | Projetos persistidos (SQLite) | Vários projetos sobrevivem a reabrir o app | fatia 2 |
| 4 | Provedor de LLM, keyring e **perfil do produto** editável (SPEC §5.2) | Perfil com confirmado, inferido e suposição; edição; persistência; T9; **varredura de segredo por conteúdo** | P-03; P-08 (a) |
| 5 | **Spike de captura** e screenshots (SPEC §5.3) | URL local, viewport, `full_page` | P-07; P-08 item 1; o `security-auditor` lê o plano |
| 6 | Copy (§5.5), imagens (§5.6) e export (§5.7) | Pacote exportado | provedor de imagem |

O clone do GitHub (ADR 0005, T4) entra entre as fatias 3 e 4, quando o dono quiser: o SPEC o lista no MVP, mas a fatia 1 só precisa de pasta local.

## Fatia 1: o que fica fixado

**Forma:** `herald-core` é biblioteca e **não depende da CLI**; `herald-cli` é um cliente dela. O Tauri (fatia 2) será outro cliente (`padrao/modularidade.md`, PRD §7.5). Os tetos são um `Limits` **injetável** no núcleo, para os testes baixarem o limite sem criar 50.000 arquivos.

**Comando:** `herald scan <pasta>`. Duas listagens, **uma entrada por linha, com o terminador emitido pelo programa, nunca pelo nome**: a do usuário (cada item `permitido` ou `ignorado: <motivo>`) e a do prompt (só os permitidos, só caminho relativo e tamanho).

**O que a fatia 1 mostra e o que não mostra.** Ela mostra **nomes e tamanhos**, não conteúdo. Ela **não prova** que o que sairia está livre de segredo: a **varredura de padrões de segredo por conteúdo** (ADR 0005, T2: um token dentro de `build.gradle`, `requirements.txt` com `--index-url https://__token__:...@`, `docs/*.md` com `Authorization: Bearer`) **é adiada para a fatia 4 e é condição de qualquer envio a provedor**, com lista de padrões e testes próprios.

**O que a fatia 1 NÃO faz:** gerar perfil, chamar provedor, persistir, abrir rede, rodar `git` (T11), ler `.git/` ou `.gitmodules`.

**Códigos de saída:** `0` varredura completa; `2` raiz inválida (não existe, não é pasta, ou **é um symlink**); `3` teto excedido (aborta sem lista parcial); `4` varredura incompleta (pasta sem acesso, `.gitignore` que não pôde ser lido): a lista sai, cada item afetado vem como `ignorado: sem acesso`, e o código `4` impede ler "nada ali" como "limpo". Um symlink **acima** da raiz escolhida (`~/projetos` apontando para outro disco) é escolha do usuário e é aceito; T5 vale **dentro** da raiz. Arquivo recusado individualmente (acima do teto, não é texto) **não** muda o código de saída: aparece na lista com o motivo.

### Exclusões próprias (SPEC §5.1)
Além do `.gitignore`, a varredura **poda sem entrar e sem contar**: `.git`, `node_modules`, `target`, `.venv`, `venv`, `__pycache__`. Hipótese de lista; sem ela, quem importa uma pasta sem `.gitignore` aborta no teto de entradas (custo assumido: na fatia 1 não há flag para subir o teto, só na fatia 2).

### Lista de permissão (proposta, ADR 0005, T2)
Decidida por **nome canônico e extensão, sobre arquivo regular, sem diferenciar maiúsculas**, em **qualquer profundidade** fora das pastas podadas, **depois** de excluir os padrões de segredo da ADR 0005 (a ordem é: padrão de segredo nega, só então a lista permite). Entram:
- `README*` com extensão de texto: `.md`, `.rst`, `.txt`, `.adoc` ou nenhuma (`README.sqlite`, `README.zip` e `README.env` **não**);
- manifestos: `package.json`, `Cargo.toml`, `pyproject.toml`, `pubspec.yaml`, `go.mod`, `Gemfile`, `composer.json`, `pom.xml`, `build.gradle`, `requirements*.txt`;
- documentação: `*.md`, `*.rst`, `*.txt`, `*.adoc` dentro de uma pasta chamada `docs` ou `doc`, em qualquer nível.

Antes de entrar, o arquivo precisa ser **texto**: sem byte NUL nos primeiros 8 KiB (único conteúdo que a fatia 1 lê). Binário aparece como `ignorado: não é texto`.

**Não entram, e portanto nunca vão ao prompt:** código-fonte (a decisão sobre "trechos de código" fica para a fatia 4), lockfiles, e qualquer outro arquivo, inclusive `project/` deste workspace, que **não** é tratado como documentação genérica. Eles aparecem na lista ao usuário como `ignorado: fora da lista`.

**Limite conhecido:** o caminho de um arquivo permitido inclui as pastas pelo caminho (`docs/contrato-acme/README.md`); o nome de uma pasta que não foi excluída vai ao prompt. Não há controle melhor sem perder a estrutura (SPEC §5.2).

### Tetos (proposta, derivados da medição abaixo)

| Teto | Valor proposto | Medido | Estado |
|---|---|---|---|
| Leitura de arquivo permitido | 65.536 B (64 KiB), igual para README, manifesto e doc | README max 15.492; manifesto max 7.321; doc max 12.719; **nenhum dos 121 permitidos passa de 64 KiB** | Hipótese de folga (4× o maior). Acima do teto: `ignorado: acima do teto`, nunca truncado |
| Total de bytes permitidos por varredura | 1.048.576 B (1 MiB) | Maior total por repo: 90.686 | Hipótese de folga (11×); acima aborta com código `3` |
| Arquivos permitidos por varredura | 1.000 | Maior repo: 45 | Hipótese (22×) |
| Entradas (arquivos e pastas) visitadas | 100.000; acima aborta com código `3` | Maior repo rastreado: 1.386 **arquivos** (pastas **não** foram medidas) | Hipótese; árvore **não rastreada** é maior que a medida |
| Profundidade de caminho | 32 componentes | Máximo 12 | Hipótese de folga |
| Componente de nome | 255 B | Máximo 70 | Limite comum de sistema de arquivos; **no Linux ele já é imposto pelo sistema**, então não tem teste próprio, só o `+1` do nosso `Limits` |
| Caminho relativo à raiz | 1.024 B | Máximo 128 | Hipótese de folga |
| `.gitignore` lido | 65.536 B | não medido | Hipótese. Aberto sem seguir link; symlink, FIFO ou acima do teto: tratado como ausente e a varredura sai `4` |

**Medição (2026-12-09, VM, `git ls-files` de 11 repos do workspace; o script está em `project/medicoes/2026-12-09-tetos-do-scanner.py` e imprime só inteiros com rótulo fixo):** 5.205 arquivos rastreados. Classificados **pela própria lista de permissão**: README 42 (max 15.492; p95 12.449), manifesto 67 (max 7.321; p95 4.461), doc 12 (max 12.719), **permitidos 121** (max 15.492; soma 247.871; no máximo 45 e 90.686 B por repo). Fora da lista: `project/` 311 arquivos de texto (max 1.533.861), outros 4.773 (max 876.576). **A soma das categorias (5.205) confere com o total.**

**Correção de uma medição anterior desta mesma ADR:** a primeira versão classificava como "doc" os arquivos de `project/` (311) e afirmava p95 de 92.231 B e máximo de 1,5 MB para a "doc". Esses arquivos **não** passam pela lista, então o teto de 256 KiB daquela versão descrevia um conjunto que o scanner não lê. Foi achado pela auditoria e refeito.

**Limites da medição:** 11 dos 12 repos (o `lume` não é repositório git aqui); **só arquivos rastreados**, ou seja, depois do `.gitignore`, o que subestima a árvore de uma pasta importada sem ele; amostra de projetos do dono (Rust, Dart, Python, TypeScript) e só 12 documentos em `docs/`; pastas não contadas; **symlinks e arquivos especiais: 0 na amostra** (o controle da ADR 0005, T5, não depende da frequência); a lista usa glob de caixa ignorada e a sonda do auditor usou `fnmatch` do Python, cuja semântica pode diferir da de produção.

### Escape da saída (ADR 0005, T12)
A saída usa **lista de permitidos**, não de proibidos: passam como estão só as categorias Unicode letra (L), número (N), pontuação (P), símbolo (S) e o espaço ASCII. **Tudo o mais é escrito como `\u{HEX}`**: controle (Cc, incluindo ESC, `\r`, `\b`, DEL e os C1 U+0085, U+009B, U+009D), formato (Cf: bidi, largura zero, tag characters U+E0001 e U+E0020 a U+E007F), separadores (Zl e Zp: U+2028 e U+2029; espaços não ASCII), marcas (M, incluindo variation selectors), uso privado e não atribuídos, mais uma lista curta de invisíveis dentro de L e S (U+3164, U+2800). A **barra invertida vira `\\`**, para o escape ser **injetivo** (um arquivo chamado literalmente `\u{202e}` não fica igual ao que tem U+202E). Nome com bytes **não UTF-8** sai como `\xNN`, não como substituição `lossy`, para dois arquivos diferentes não parecerem iguais. A mesma função vale para **mensagens de erro** que repetem o caminho. Custo aceito: nomes em Unicode decomposto (NFD) aparecem com as marcas escapadas. **A tabela de categorias pede dado de Unicode: uma crate pequena ou tabela própria; decidido no plano, com aprovação do dono.**

### Contratos de teste da fatia 1
Cada linha vira teste; os de segurança também passam por mutação (AGENTS.md §3 D). Todo teto tem o **limite exato aceito e o limite mais um recusado**, usando o `Limits` injetável.
- **Raiz:** inexistente, arquivo no lugar de pasta, e **raiz que é symlink**: saída `2`. Symlink **acima** da raiz: aceito.
- **Dentro da raiz:** symlink direto, em componente intermediário e **trocado depois da listagem**: não é lido nem entra como conteúdo (T5). FIFO e arquivo de dispositivo: recusados (T5). `..` e caminho absoluto recusados.
- **Pasta sem acesso (`0o000`) ao lado de um arquivo válido:** o arquivo válido sai, a pasta vem `ignorado: sem acesso`, **saída `4`** (nunca "limpo").
- **Segredo e lista (a exclusão tem de ser o que nega):** `README.env`, `README.ENV`, `README.pem`, `docs/credentials.txt`, `docs/Credentials.md`, `docs/kubeconfig.md`, `docs/id_rsa.txt`, `docs/.env.md`, `docs/terraform.tfstate.md` são **excluídos**; a mutação "tirar a exclusão de segredo" **tem** de derrubá-los. (Os exemplos antigos `.ENV`, `Credentials` e `prod.env` já eram negados só pela lista e não provavam a exclusão.) `readme.md` em minúsculas e `docs/x.md` em qualquer nível **entram**.
- **Texto e teto:** arquivo com NUL: `ignorado: não é texto`; acima do teto: `ignorado: acima do teto`, nunca truncado; varredura acima do teto de entradas: saída `3`, sem lista parcial.
- **`.gitignore`:** como symlink, FIFO e acima do teto: tratado como ausente, saída `4`.
- **`.git/config` com `core.fsmonitor` apontando para um marcador:** o app **não executa nada**, o marcador não aparece (T11). `.git/` e `.gitmodules` em nenhuma das duas listagens.
- **Nomes hostis**, cada um escapado e sem alterar o resto da linha: `\x1b[2J`, `\x1b]8;;http://x\x07`, `a\rb`, `a\x08b`, `\x7f`, `\u{9b}`, `\u{2028}`, `\u{e0041}`, `\xff`, o literal `\u{202e}` e o nome com U+202E; um nome com `\n` não produz uma segunda linha.
- **Nome excluído** não aparece na lista ao prompt, e aparece na lista ao usuário com o motivo (T2).

### Dependências a avaliar na fatia 1 (não decididas aqui)
- Leitura de `.gitignore`: parser próprio ou a crate `ignore`. **Hipótese, não lida** (a crate não estava disponível para leitura local): que ela só parseia e não executa nada, e que **sobe aos diretórios pai e lê `.git/info/exclude` e `core.excludesFile`** (ADR 0005, T11); o abridor dela pode seguir link, por isso os contratos do `.gitignore` acima. Avaliação em `padrao/dependencias-novas.md` no PR da fatia.
- Abertura sem seguir link: `openat` com `O_NOFOLLOW` ou crate de capability (P-08 item 4).
- Categorias Unicode para o escape: crate pequena ou tabela própria.
- **Toda dependência nova pede aprovação do dono** (AGENTS.md §3 E).

## Alternativas descartadas
- **Começar pela tela (Tauri):** mistura build do Tauri, que só roda no PC do dono (ADR 0017), com a lógica de segurança, e atrasa o ciclo de teste.
- **Começar pelo perfil com LLM:** é o valor do produto, mas depende de P-03, keyring e P-08(a), e entraria sobre um scanner que ainda não foi testado.
- **Fatia vertical fina (pasta, scan, perfil mínimo, tela):** uma entrega maior e mais difícil de revisar; vai contra a regra de mudanças pequenas e revisáveis.
- **Lista de proibidos para o escape da saída:** esquece categorias (tag characters, U+2028).

## Consequências
- **A fatia 1 sozinha não entrega o valor principal do produto** (o perfil, SPEC §5.2, "core component"): ele só chega na fatia 4. O que ela entrega é a fronteira de confiança nº 1 da ADR 0005, testada, e uma CLI para ver, antes de qualquer IA, **quais arquivos e que tamanhos o herald consideraria enviar**, sem ver o conteúdo.
- **Custo do "falhar fechado" nos tetos:** quem importa uma pasta enorme e sem `.gitignore` aborta com código `3`, e na fatia 1 não há flag para subir o teto. Um repositório hostil com mais de 100.000 entradas também faz o import abortar (negação de serviço local de baixa gravidade: ele só nega o próprio import).
- A fatia 0 e cada dependência da fatia 1 pedem confirmação do dono (§4 e §3 E); o `security-auditor` lê a fatia 1 antes de sair de rascunho (parsing de entrada externa).
- Os valores dos tetos são hipóteses de folga sobre uma amostra pequena; a primeira rodada em repos de outro perfil pode mostrar que estão apertados ou frouxos, e isso entra no registro, não no código escondido.
- Esta ADR não escolhe provedor (P-03), origem do Chromium (P-07) nem os mecanismos do P-08.

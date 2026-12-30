# 0006: Corte do MVP em fatias; a 1ª é um núcleo com CLI de varredura

**Data:** 2026-12-09

## Contexto
O PRD lista 13 funcionalidades (`SPEC.md` §3.1) e 5 fases (§11). As ADRs 0004 (stack) e 0005 (ameaças) já estão fechadas, mas não há ordem de entrega. O dono quer algo **útil para ele primeiro**; nome, marca e licença do conteúdo gerado (P-02, P-06) ficam para depois, por decisão dele em 2026-12-09, e **não bloqueiam** nada daqui.

A ADR 0005 deixou para esta ADR a **lista exata de permissão** e os **tetos numéricos**. **Tudo o que esta ADR fixa para a fatia 1 é proposta**: o merge a aceita como proposta, e o plano da fatia 1 a confirma ou ajusta. O que **diverge de outros documentos** e o merge passa a aceitar: (a) a **ordem das fatias** difere das 5 fases do `SPEC.md` §11, e **código-fonte fica fora do prompt até a fatia 4**, embora a §5.2 o liste como alvo de análise; (b) a **raiz escolhida e seus ancestrais podem ser symlink** (escolha do usuário), o que ajusta o T5 da ADR 0005, anotado lá; (c) o `SPEC.md` **não foi alterado**.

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

**O que a fatia 1 mostra e o que não mostra** *(texto da fatia 1; a fatia 4a muda a leitura e o motivo — ver "Atualização da fatia 4a" no fim).* Ela mostra **nomes e tamanhos**, não conteúdo. Ela **não prova** que o que sairia está livre de segredo: a **varredura de padrões de segredo por conteúdo** (ADR 0005, T2: um token dentro de `build.gradle`, `requirements.txt` com `--index-url https://__token__:...@`, `docs/*.md` com `Authorization: Bearer`) **é adiada para a fatia 4 e é condição de qualquer envio a provedor**, com lista de padrões e testes próprios.

**O que a fatia 1 NÃO faz:** gerar perfil, chamar provedor, persistir, abrir rede, rodar `git` (T11), ler `.git/` ou `.gitmodules`.

**Códigos de saída:** `0` **listagem completa, nunca "seguro para enviar"**: a CLI imprime no fim um **resumo por motivo** (quantos permitidos, quantos `ignorado: <motivo>`), para um README recusado não ser lido como limpo; `2` raiz inválida (não existe ou não é pasta); `3` teto excedido (aborta sem lista parcial); `4` varredura incompleta: **qualquer erro de E/S** em pasta, `.gitignore` ou na leitura do conteúdo de um candidato (fatia 4a: `max_file_bytes + 1`; na fatia 1, os 8 KiB iniciais; sem permissão, erro de disco) vira `ignorado: sem acesso` e código `4`. **Precedência:** `3` vence `4` (nada é listado). **A raiz escolhida e seus ancestrais podem ser symlink** (por exemplo `~/projetos` em outro disco): é escolha explícita do usuário, e a CLI **imprime a raiz resolvida, escapada, no cabeçalho** para ele ver onde varreu; recusar a raiz symlink foi descartado porque `link/` (barra final) o contornaria (**medido** pelo auditor no Linux: `lstat("link/")` segue o link). T5 vale **dentro** da raiz. Arquivo recusado individualmente (acima do teto, não é texto) **não** muda o código de saída: aparece na lista com o motivo.

**Fatia 1b-2 (implementada, PR #45): o que a CLI fixou além da tabela.** `64` uso errado (`herald`, `herald scan`, argumento a mais ou comando desconhecido; `-h` e `--version` **não** existem e saem 64) e `74` erro ao escrever o stdout que **não** é `BrokenPipe` (disco cheio, E/S): sem ele a listagem truncada sairia `0`. `BrokenPipe` (`| head`) mantém o código da varredura. **Formato (uma saída só, em seções):** `raiz: <raiz resolvida, escapada>`; `== usuário ==` (`caminho⇥permitido⇥tamanho` ou `caminho⇥ignorado: <motivo>⇥tamanho`); `== prompt ==` (`caminho⇥tamanho`); `== resumo ==` (`permitido⇥N`, uma linha `ignorado: <motivo>⇥N` por motivo com contagem, uma linha `.gitignore não lido por inteiro⇥<caminho>` por arquivo e `varredura⇥<nota>`). Com teto excedido saem só o cabeçalho e `varredura⇥teto excedido: <teto>`, sem lista. Erros no stderr. **A nota de "incompleta" não promete que consertar leva a `0`** e diz que, sem as regras de um `.gitignore` não lido, o que ele excluiria pode constar como permitido (a lista do prompt fica maior). Motivos: `fora da lista`, `nome parece segredo`, `segredo no conteúdo` (fatia 4a), `não é texto`, `acima do teto`, `sem acesso`, `podada`, `caminho acima do teto`, `symlink`, `arquivo especial`, `outro dispositivo`, `gitignore`.

**Fatia 5c-1 (`herald capture <url> <saida.png> [--app-local]`):** dois códigos novos, `5` captura recusada (política, flag, proxy não confirmado, destino) e `6` captura que falhou (navegador, conexão, certificado, página). `2` também vale para URL inválida e saída que já existe, `74` para erro de gravação.

**Fatia 5c-2 (`[--app-local] [--viewport LxA] [--full-page]`):** `2` também vale para viewport fora de 200x200 a 3840x2160; `5` também para página que abriu outra janela. Página acima de 16384 px sai cortada, com aviso no stderr e código `0` (ADR 0012).

**Ação por teto:**

| Teto | Ao passar |
|---|---|
| Entradas **listadas** (100.000: a pasta é lida só até o teto, contando o que as pastas-pai já listaram, para uma pasta com milhões de nomes não gastar memória antes de abortar), bytes permitidos totais (1 MiB), arquivos permitidos (1.000), itens podados (10.000: pastas podadas e as variantes de caixa de `.git`/`.gitmodules`, que não contam como entrada mas custam um `statat` cada; padrão hipótese, sem medição) | aborta, código `3`, sem lista parcial |
| Profundidade (32), componente (255 B), caminho (1.024 B) | o item **e tudo abaixo dele** vira `ignorado: caminho acima do teto`, e a varredura sai com código `4` |
| Arquivo permitido acima de 64 KiB | `ignorado: acima do teto`, código inalterado |

Um `docs/` de site gerado (mkdocs, Docusaurus) com mais de 1.000 `.md` **aborta com `3`**: custo assumido e dito, sem flag na fatia 1.

### Exclusões próprias (SPEC §5.1)
Além do `.gitignore`, a varredura **poda sem entrar e sem contar**, sem diferenciar maiúsculas (`Node_Modules` também): `.git`, `node_modules`, `target`, `.venv`, `venv`, `__pycache__`. Pasta ignorada pelo `.gitignore` também não é entrada nem conta nas 100.000 (**fatia 1b-1: ela aparece `ignorado: gitignore`, sem filhos, não é aberta e conta nas 10.000 podadas**; arquivo excluído aparece `ignorado: gitignore` e conta como entrada). **A pasta podada aparece na lista do usuário como `ignorado: podada`, sem filhos**, para um `target/` ou `venv/` com README legítimo não sumir em silêncio; `.git/` e `.gitmodules` são a **exceção**: não aparecem em nenhuma listagem. Hipótese de lista; sem ela, quem importa uma pasta sem `.gitignore` aborta no teto de entradas (custo assumido: na fatia 1 não há flag para subir o teto, só na fatia 2).

### Lista de permissão (proposta, ADR 0005, T2)
Decidida por **nome canônico e extensão, sobre arquivo regular, sem diferenciar maiúsculas**, em **qualquer profundidade** fora das pastas podadas, **depois** de excluir os padrões de segredo da ADR 0005 (a ordem é: padrão de segredo nega, só então a lista permite). Entram:
- `README*` com extensão de texto: `.md`, `.rst`, `.txt`, `.adoc` ou nenhuma (`README.sqlite`, `README.zip`, `README.md.bak` e `README.env` **não**). "Extensão" é o que vem depois do **último** ponto; `README.` (ponto final) conta como extensão vazia **só no nome exato `README.`** (fixado na fatia 1a): `README.sh.`, `README.md.` e `READMEfoo.` **não** entram. `README_secrets.txt` e `READMEfoo` **entram** pela regra: o conteúdo é limite conhecido da ADR 0005;
- manifestos: `package.json`, `Cargo.toml`, `pyproject.toml`, `pubspec.yaml`, `go.mod`, `Gemfile`, `composer.json`, `pom.xml`, `build.gradle`, `requirements*.txt`;
- documentação: `*.md`, `*.rst`, `*.txt`, `*.adoc` dentro de uma pasta chamada `docs` ou `doc`, em qualquer nível.

**Os padrões de segredo valem para cada segmento do nome separado por ponto e para cada componente de pasta**, não só para o nome inteiro: `README.env.md`, `docs/prod.env.md`, `docs/private.key.md`, `credentials/README.md` e `.env/README.md` são **excluídos**.

*(Texto da fatia 1; a fatia 4a lê o conteúdo inteiro e revalida — ver "Atualização da fatia 4a" no fim.)* Antes de entrar, o arquivo precisa ser **texto**: sem byte NUL nos primeiros 8 KiB (único conteúdo que a fatia 1 lê). Binário aparece como `ignorado: não é texto` (UTF-16 com ASCII tem NUL e é recusado: falha fechada; **a 1b-2 deixou o texto curto, sem a dica "(ou UTF-16)"**, decisão da IA, reversível). **O veredito "texto" é provisório:** um arquivo com binário depois do byte 8.192, ou UTF-8 inválido, passa; **a fatia 4 relê e revalida o conteúdo realmente enviado**, com leitura limitada e sem confiar no `stat`, para não haver troca entre a listagem e o envio.

**Não entram, e portanto nunca vão ao prompt:** código-fonte (a decisão sobre "trechos de código" fica para a fatia 4), lockfiles, e qualquer outro arquivo, inclusive `project/` deste workspace, que **não** é tratado como documentação genérica. Eles aparecem na lista ao usuário como `ignorado: fora da lista`.

**Limite conhecido:** o caminho de um arquivo permitido inclui as pastas pelo caminho (`docs/contrato-acme/README.md`); o nome de uma pasta que não foi excluída vai ao prompt. Não há controle melhor sem perder a estrutura (SPEC §5.2).

### Tetos (proposta, derivados da medição abaixo)

| Teto | Valor proposto | Medido | Estado |
|---|---|---|---|
| Leitura de arquivo permitido | 65.536 B (64 KiB), igual para README, manifesto e doc | README max 15.492; manifesto max 7.321; doc max 12.719; **nenhum dos 121 permitidos passa de 64 KiB** | Hipótese de folga (4× o maior). Acima do teto: `ignorado: acima do teto`, nunca truncado |
| Total de bytes permitidos por varredura | 1.048.576 B (1 MiB) | Maior total por repo: 90.686 | Hipótese de folga (11×); acima aborta com código `3` |
| Arquivos permitidos por varredura | 1.000 | Maior repo: 45 | Hipótese (22×) |
| Entradas (arquivos e pastas) listadas | 100.000; acima aborta com código `3` | Maior repo rastreado: 1.386 **arquivos** (pastas **não** foram medidas) | Hipótese; árvore **não rastreada** é maior que a medida |
| Profundidade de caminho | 32 componentes | Máximo 12 | Hipótese de folga |
| Componente de nome | 255 B | Máximo 70 | Limite comum de sistema de arquivos; **no Linux ele já é imposto pelo sistema**, então não tem teste próprio, só o `+1` do nosso `Limits` |
| Caminho relativo à raiz | 1.024 B | Máximo 128 | Hipótese de folga |
| `.gitignore` lido | 65.536 B | não medido | Hipótese. Aberto sem seguir link; symlink, FIFO ou acima do teto: tratado como ausente e a varredura sai `4` |
| Soma dos bytes dos `.gitignore` (fatia 1b-1) | 1.048.576 B (1 MiB); um arquivo acima do teto individual também soma | não medido | Hipótese; acima aborta com código `3` (`GitignoreBytes`) |
| Globs das camadas ativas (1b-1) | 10.000 (da raiz até a pasta atual; irmãs não se somam) | 13.000 globs em 16 camadas passaram de 2 GB | Hipótese; acima aborta com `3` (`GitignoreGlobs`) |
| Trabalho do matcher (1b-1) | 3.000.000.000 pontos; cada consulta custa globs ativos × (bytes do caminho + 20) | **só para globs `?.md`:** ~16 ns por glob e por byte (1,2 s com caminho de ~17 B, 30 s com ~900 B, 1.000 globs × 2.000 arquivos) ⇒ ~50 s | Hipótese; acima aborta com `3` (`GitignoreWork`). Alternância de 64 KiB e padrões com retrocesso **não medidos** (P-10) |

**`Limits` é validado no construtor** (cada valor maior que zero e com um teto superior, e copiado para campos fixos): `0` ou `usize::MAX` desligariam o limite sem erro, e a fatia 2 os deixa configuráveis. Não coberto na fatia 1, registrado como limite: **hard link** para fora da árvore (o arquivo é regular), **ponto de montagem** dentro da árvore (a varredura **não atravessa** outro dispositivo, como `find -xdev`, a confirmar com teste) e **homóglifos** nos nomes.

**Medição (2026-12-09, VM, `git ls-files` de 11 repos do workspace; o script está em `project/medicoes/2026-12-09-tetos-do-scanner.py`, imprime só inteiros com rótulo fixo e registra o HEAD de cada repo; comando: `python3 -I ... /home/masterlxz/workspace anchor arca arven bahazar herald kin lume nodus polis trellis truthid warden`):** o script mede **a classificação pela lista** e também profundidade, componente e caminho; **não aplica** a poda, os padrões de segredo nem o teste de NUL (uma sonda do auditor sobre os mesmos 5.205 arquivos achou 0 permitidos em pasta podada, 0 com nome de segredo e 0 com NUL, então os números não mudariam). Os tamanhos vêm da árvore de trabalho (`lstat`), e uma 2ª rodada, horas depois, mudou a soma dos arquivos **fora** da lista (os repos mudaram) sem mudar os 121 permitidos. O `skinradar` é repositório git do workspace e **não entrou** (a medição cobre os 12 projetos da lista, com `lume` ausente). 5.205 arquivos rastreados. Classificados **pela própria lista de permissão**: README 42 (max 15.492; p95 12.449), manifesto 67 (max 7.321; p95 4.461), doc 12 (max 12.719), **permitidos 121** (max 15.492; soma 247.871; no máximo 45 e 90.686 B por repo). Fora da lista: `project/` 311 arquivos de texto (max 1.533.861), outros 4.773 (max 876.576). **A soma das categorias (5.205) confere com o total.**

**Correção de uma medição anterior desta mesma ADR:** a primeira versão classificava como "doc" os arquivos de `project/` (311) e afirmava p95 de 92.231 B e máximo de 1,5 MB para a "doc". Esses arquivos **não** passam pela lista, então o teto de 256 KiB daquela versão descrevia um conjunto que o scanner não lê. Foi achado pela auditoria e refeito.

**Limites da medição:** 11 dos 12 repos (o `lume` não é repositório git aqui); **só arquivos rastreados**, ou seja, depois do `.gitignore`, o que subestima a árvore de uma pasta importada sem ele; amostra de projetos do dono (Rust, Dart, Python, TypeScript) e só 12 documentos em `docs/`; pastas não contadas; **symlinks e arquivos especiais: 0 na amostra** (o controle da ADR 0005, T5, não depende da frequência); a lista usa glob de caixa ignorada e a sonda do auditor usou `fnmatch` do Python, cuja semântica pode diferir da de produção.

### Escape da saída (ADR 0005, T12)
A saída usa **lista de permitidos**, não de proibidos: passam como estão só as categorias Unicode letra (L), número (N), pontuação (P), símbolo (S) e o espaço ASCII. **Tudo o mais é escrito como `\u{HEX}`**: controle (Cc, incluindo ESC, `\r`, `\b`, DEL e os C1 U+0085, U+009B, U+009D), formato (Cf: bidi, largura zero, tag characters U+E0001 e U+E0020 a U+E007F), separadores (Zl e Zp: U+2028 e U+2029; espaços não ASCII), marcas (M, incluindo variation selectors), uso privado e não atribuídos, mais os **invisíveis dentro de L e S, que vêm da propriedade Unicode `Default_Ignorable_Code_Point`, não de uma lista de memória** (medidos como Lo ou So: U+3164, U+2800, U+115F, U+1160, U+FFA0, U+FFFC). **Correção (1b-2, achada pelo revisor):** U+2800 e U+FFFC **não** são da propriedade; entram por acréscimo manual, só fail-closed. As 17 faixas da propriedade em `escape.rs` batem com o `ucd-16.0.0` da `regex-syntax` (conferência do revisor, não do CI). A **versão do Unicode da tabela é fixada** (a da VM é 16.0.0); não atribuído escapa, o que é seguro. A **barra invertida vira `\\`** e o formato é **canônico** (`\u{...}` em hexadecimal minúsculo, sem zeros à esquerda; `\xNN` em minúsculo), para o escape ser **injetivo** (um arquivo chamado literalmente `\u{202e}` não fica igual ao que tem U+202E). **Os campos de cada linha são separados por TAB**, que é escapado dentro dos nomes: um nome como `a.md 5 ignorado` não imita campos, e espaços finais ou duplos continuam visíveis. Homóglifos passam: limite conhecido. Nome com bytes **não UTF-8** sai como `\xNN`, não como substituição `lossy`, para dois arquivos diferentes não parecerem iguais. A mesma função vale para **mensagens de erro** que repetem o caminho. **Na CLI `scan` (Sessão 39, P-11 (10)):** o caminho na mensagem de erro de raiz inválida vai escapado e entre FSI (U+2068) e PDI (U+2069), como um `<bdi>`, para letras R/AL não reordenarem a frase (o mesmo isolado da captura e do export; o helper `isolated` mora em `herald_core::escape`, e a casca o usa no texto de `unreadable_root` desde a Sessão 41, P-14 (10)); o cabeçalho `raiz:` e as linhas de dados continuam só com `escape`. Custo aceito: nomes em Unicode decomposto (NFD) aparecem com as marcas escapadas. **A tabela de categorias pede dado de Unicode: uma crate pequena ou tabela própria; decidido no plano, com aprovação do dono.**

### Contratos de teste da fatia 1
Cada linha vira teste; os de segurança também passam por mutação (AGENTS.md §3 D). Todo teto tem o **limite exato aceito e o limite mais um recusado**, usando o `Limits` injetável.
- **Raiz:** inexistente e arquivo no lugar de pasta: saída `2`. Raiz symlink, **com e sem barra final**, e symlink acima da raiz: aceitos, e o cabeçalho mostra a raiz resolvida escapada.
- **Dentro da raiz:** symlink direto, em componente intermediário e **trocado depois da listagem**: não é lido nem entra como conteúdo (T5). FIFO e arquivo de dispositivo: recusados (T5). Segunda pasta em outro dispositivo (ponto de montagem): não atravessada. **`..` e caminho absoluto** valem para a API do núcleo que recebe caminho relativo (e para o futuro clone): o `readdir` de um scan local nunca os devolve, e o `<pasta>` da CLI costuma ser absoluto.
- **Tetos:** cada teto da tabela "Ação por teto" tem o limite exato aceito e o `+1` com a ação e o código da tabela; precedência `3` sobre `4`; erro de E/S na leitura de um candidato (README `0o000`) vira `ignorado: sem acesso` e `4`.
- **Pasta sem acesso (`0o000`) ao lado de um arquivo válido:** o arquivo válido sai, a pasta vem `ignorado: sem acesso`, **saída `4`** (nunca "limpo").
- **Segredo e lista (a exclusão tem de ser o que nega):** `README.env`, `README.ENV`, `README.pem`, `docs/credentials.txt`, `docs/Credentials.md`, `docs/kubeconfig.md`, `docs/id_rsa.txt`, `docs/.env.md`, `docs/terraform.tfstate.md`, `README.env.md`, `docs/prod.env.md`, `docs/private.key.md`, `credentials/README.md`, `.env/README.md` são **excluídos**; a mutação "tirar a exclusão de segredo" **tem** de derrubá-los. (`README.env`, `README.ENV` e `README.pem` já são negados só pela regra de extensão do README e **não** provam a exclusão; ficam como teste da extensão.) (Os exemplos antigos `.ENV`, `Credentials` e `prod.env` já eram negados só pela lista e não provavam a exclusão.) `readme.md` em minúsculas e `docs/x.md` em qualquer nível **entram**.
- **Texto e teto:** arquivo com NUL: `ignorado: não é texto`; acima do teto: `ignorado: acima do teto`, nunca truncado; varredura acima do teto de entradas: saída `3`, sem lista parcial.
- **`.gitignore`:** como symlink, FIFO e acima do teto: tratado como ausente, saída `4`.
- **`.git/config` com `core.fsmonitor` apontando para um marcador:** o app **não executa nada**, o marcador não aparece (T11). `.git/` e `.gitmodules` em nenhuma das duas listagens.
- **Nomes hostis**, cada um escapado e sem alterar o resto da linha: `\x1b[2J`, `\x1b]8;;http://x\x07`, `a\rb`, `a\x08b`, `\x7f`, `\u{9b}`, `\u{2028}`, `\u{e0041}`, `\xff`, o literal `\u{202e}` e o nome com U+202E; um nome com `\n` não produz uma segunda linha.
- **Escape:** nome `a.md 5 ignorado` e nome com TAB não imitam campos; `\u{202e}` literal e U+202E real saem diferentes; `README.` e `README` sem extensão têm caso próprio; a pasta podada aparece `ignorado: podada`, sem filhos, e `.gitmodules` não aparece.
- **Nome excluído** não aparece na lista ao prompt, e aparece na lista ao usuário com o motivo (T2).

### Dependências a avaliar na fatia 1 (não decididas aqui)
- **Decidido na fatia 1b-1 (2026-12-09): crate `ignore =0.4.35`, só `GitignoreBuilder::add_line` e `Gitignore::matched`** (nunca `add`, `Gitignore::global` nem `WalkBuilder`, que abrem arquivo seguindo link ou leem o `~/.gitconfig`); o arquivo é lido por nós com `openat` e `O_NOFOLLOW`. Uma camada por pasta, a mais funda que decide vence; `!` não reinclui dentro de pasta excluída (ela não é aberta). Linha não UTF-8 ou glob inválido: pulada e a varredura sai incompleta; CRLF e BOM tratados como o git. Segredo vence o `.gitignore`, que vence a lista de permissão; pasta podada vence o `.gitignore`. **A crate foi lida pelo auditor e pelos revisores; o `unsafe` das transitivas não foi auditado.** A hipótese abaixo era do planejamento:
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

## Atualização da fatia 4a (PR #149, 2026-12-24)
- **Leitura do conteúdo:** o candidato permitido pela lista é lido **inteiro** (limitado a `max_file_bytes + 1`), não só os 8 KiB. O que crescer entre o `fstat` e a leitura vira `ignorado: acima do teto` (tamanho mostrado nunca menor que os bytes lidos); NUL ou UTF-8 inválido em **qualquer** posição vira `ignorado: não é texto`. Vale para o `herald scan` e para o `collect`, que relê a raiz antes do envio; o chamador só envia com `Status::Complete`.
- **Motivo novo:** `ignorado: segredo no conteúdo` (`Reason::SecretContent`), para conteúdo que casa um padrão de segredo (ADR 0005, T2; a lista mora em `herald-core/src/secrets.rs`). **Tamanho mostrado:** `len` lido em permitido, `não é texto` e `segredo no conteúdo`; o do descritor agora quando cresceu entre o `fstat` e a leitura (nunca menor que `len`, ver `grown_size`); o do `fstat`/`statat` quando o arquivo já chegava acima do teto, é especial ou há erro de abertura/`fstat`. Os tetos de permitidos e de bytes contam os bytes lidos dos permitidos.
- **`collect`:** refaz a varredura e devolve `Scan` fresco + `Content { path, text }` dos permitidos, na ordem de caminho; `Debug` de `Content`/`Collected` redige o texto. O conteúdo de arquivo que só passa a ser recusado depois da listagem (ex.: recebeu segredo) fica fora de `contents`.
- **Dependência:** `regex = "=1.13.2"` (só esta crate nova; as transitivas já estavam no lock via `ignore`).
- **Limites abertos:** P-15 (custo de leitura/varredura fora do teto de bytes permitidos, heurística de conteúdo e `Status::Incomplete` no `collect`).

## Atualização da fatia 4c (PR #203, 2026-12-24): backend do perfil, persistência e confirmação
A fatia 4 foi quebrada em 4a/4b (ADRs 0009 e 0005), 4c (esta: `herald-analysis`, `herald-store` v2 e comandos de provedor/prévia/geração/perfil) e 4d (tela). A 4c entrega o perfil do produto do SPEC §5.2 com `confirmed`/`inferred`/`assumption`, edição via `save_profile`, persistência e a confirmação do 1º envio (T2) — detalhes na ADR 0010. Continua fora da 4c: a tela React, regenerar uma seção sem repetir a análise, imagem (`/images/generations`, fatia 6), captura, clone GitHub e export. A 4d (tela, em 4d-1, 4d-2 e 4d-3) fechou a fatia 4; a 4d-3 regenera uma seção por vez (PR #289), reenviando os arquivos permitidos (ADR 0010).

## Atualização da fatia 6 (2026-12-28): copy e export
A 6a gera os textos de marketing (ADR 0013) e a 6b os exporta para uma pasta (PR #440, ADR 0014). Da fatia 6 faltam as imagens (§5.6) e, no pacote, o perfil, os prints e os criativos (§5.7).

**P-19 (1):** a varredura ganhou o motivo `caminho de export do herald`, avaliado depois da lista de permissão. A ordem passa a ser: segredo, `.gitignore`, lista, export do herald, e só então a leitura (ADR 0014).

## Atualização da fatia 5 (2026-12-29, Sessão 32): a captura na casca (5c-3)
O comando Tauri `capture_page` e a tela de captura levam `herald capture` para o app: URL/app local, tela, página inteira, seletor de salvar em Rust (mostra `host:porta`) e gravação por `write_png_new` (compartilhado com a CLI). A política, o proxy e as flags do `herald-capture` não mudaram (ADR 0012). Prints no pacote (`screenshots/`) e gestão de capturas no app continuam fora (P-20).

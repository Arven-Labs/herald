# 0005: Modelo de ameaças da importação e da captura

**Data:** 2026-12-09

## Contexto
O herald lê repositórios (pasta local e GitHub) que são **entrada não confiável** (`SPEC.md` §5.1 e §8), manda parte deles a provedores de IA externos, navega em URLs por um Chromium controlado por CDP (ADR 0004) e guarda chaves de API. Esta ADR fixa as regras de segurança **antes de qualquer código** (AGENTS.md §4).

Convenção: cada afirmação sobre ferramenta diz se foi **medida** (rodei, e o que exatamente), **lida na fonte** ou é **hipótese**. Controle sem mecanismo escolhido é marcado **"mecanismo pendente"** e vira item do P-08. É modelo de ameaças, não prova de segurança.

## Ativos
Chave de API do provedor; conteúdo do repositório (pode ser privado); capturas de tela; perfil do produto, textos gerados e histórico de geração; arquivos locais do usuário fora do repositório; token do GitHub.

## Atacantes e fronteiras de confiança
**Atacante:** autor de um repositório, pasta ou README hostil que o usuário importa (inclusive um zip com o `.git` junto); página navegada pela captura; texto devolvido pela IA (também não confiável); alguém que escreve num diretório que o app lê enquanto ele lê. **Fora de escopo:** malware local do mesmo usuário (lê o keyring e a memória do app de qualquer jeito) e o provedor de IA que o usuário escolheu confiar.

Fronteiras, onde o dado deixa de ser nosso e é validado **na entrada**:
1. repositório → app (arquivos, nomes, caminhos, symlinks, `.git`, `.gitmodules`);
2. app → provedor externo (o que sai);
3. provedor → app (a resposta da IA);
4. app → Chromium → URL (CDP);
5. app → webview React (texto de repositório, de IA e de página renderizado na tela);
6. app → `git` e rede (clone);
7. app → disco e pacote exportado (histórico, capturas, export).

## Decisões do dono (2026-12-09)
1. **Clone do GitHub:** `git` do sistema por processo, protocolos limitados, sem hooks, raso. Sem `git2` nem `gix`.
2. **O que vai a um provedor externo:** **lista de permissão.** O que não está na lista não sai.
3. **Sem Secret Service no Linux:** **falhar fechado, sem salvar.** A chave de API não vai a disco.

Controles abaixo que **não** estão nessas três decisões são **proposta desta ADR** (da IA, dos achados do `security-auditor`), mudam o desenho e **aguardam o aceite do dono ao mesclar**.

## Ameaças e controles

| # | Ameaça | Controle |
|---|---|---|
| T1 | **Injeção de prompt** em README, código ou nome de arquivo | O conteúdo do repositório entra no prompt só como dado, dentro de delimitador **aleatório por requisição**, nunca como instrução. A IA não recebe ferramenta com efeito (sem rede, sem arquivo, sem execução). A saída é não confiável (T3). O perfil separa confirmado, inferido e suposição (SPEC §5.2). Não há defesa completa contra injeção. A frase "o pior é um texto ruim que o usuário revisa" **só vale se T3 e T8 impedirem a saída da IA de carregar dado para fora** (imagem remota, link) |
| T2 | **Segredo vaza ao provedor** | **Lista de permissão** (decisão 2), decidida por **nome canônico e extensão, sobre arquivo regular**, **depois** de excluir o que casa em padrões de segredo (`.env*`, `*.pem`, `*.key`, `credentials*`, `.npmrc`, `.pypirc` e semelhantes). Manifestos (`package.json`, `Cargo.toml`, `pyproject.toml`) podem carregar token: passam pela varredura de padrões antes de sair. **"Trechos de código" só entram se a P-05 os definir explicitamente**; se entrarem, a varredura de padrões é a única camada sobre código e isso é dito na fatia. **Nomes de itens excluídos não saem na listagem** (um nome como `.env.production` ou `contrato-acme/` já é dado). O alvo de um symlink (`readlink`) nunca vai ao prompt. O usuário vê o que vai sair antes do 1º envio de cada projeto (decisão desta ADR; o SPEC §8.8 só pede transparência). A lista exata e os tetos são da P-05 |
| T3 | **Saída da IA, de página ou de repositório** vira ataque (XSS, exfiltração, phishing) | Tratada como texto: escapada na UI, nunca interpretada como HTML nem executada. **Markdown renderizado não carrega recurso remoto** (imagem, `iframe`, fonte): a tela de revisão usa `img-src 'self' data:` e sem rede (T8). Links só `http` e `https`, mostrados com o destino. No **export** (HTML ou Markdown) o link e o nome vindos da IA também são escapados e validados |
| T4 | **Clone hostil** | `git` do sistema, **ambiente isolado**: `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_SYSTEM=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`, `HOME` e `init.templateDir` vazios, `GIT_TERMINAL_PROMPT=0`. `GIT_ALLOW_PROTOCOL=https`, `--depth 1`, `--no-recurse-submodules`, `-c core.hooksPath=/dev/null`, filtros LFS neutralizados (`-c filter.lfs.smudge= -c filter.lfs.process= -c filter.lfs.required=false` e `GIT_LFS_SKIP_SMUDGE=1`). A URL é validada (`^https://github.com/<dono>/<repo>(.git)?$`, sem `usuario:senha@`), passada **depois de `--`**, e o diretório do clone tem **id gerado**, nunca `dono/repo`. **Teto de tamanho: mecanismo pendente** (o `git` não tem teto nativo e baixa antes de o app contar; candidatos: `timeout` com monitor de bytes, `--filter=blob:limit=<n>`, `--no-checkout` seguido de `git ls-tree -r -l -z` e checkout esparso só do que a lista de permissão aceita). **Token do GitHub: mecanismo pendente** (`GIT_ASKPASS` ou `GIT_CONFIG_COUNT/KEY/VALUE` com escopo `http.https://github.com/.extraHeader`; **nunca** `-c` com o token, que fica no `argv`), escopado ao host `github.com`, sem gravar no `.git/config` |
| T5 | **Caminho e arquivo especial:** symlink, `..`, absoluto, nome enorme, FIFO, dispositivo, troca entre checagem e uso (TOCTOU) | Symlink **nunca é seguido**: vira "ignorado" na listagem, vale também para componente intermediário do caminho e para a raiz escolhida. Só **arquivo regular**. Abertura por componente sem seguir link, e `fstat` depois do `open` para recusar o que não é regular; leitura **com limite**, sem confiar no `stat` (arquivo que cresce). Teto de profundidade e de comprimento de nome. **Mecanismo pendente** (`openat` com `O_NOFOLLOW` ou crate de capability como `cap-std`) |
| T6 | **Arquivo gigante ou bomba** (zip, CSV, lockfile) | Teto de tamanho por arquivo e de total; acima do teto o arquivo é **recusado e listado como ignorado**, nunca truncado em silêncio |
| T7 | **Captura por CDP** navega onde não devia | Só `http` e `https`; `file:`, `chrome:`, `view-source:`, `javascript:` e `data:` recusados. IP privado, loopback e link-local (inclui `0.0.0.0`, `::1`, IPv4 mapeado em IPv6, decimal/octal/hex, `localhost.`, `.local`, `100.64.0.0/10`, `169.254.169.254`) barrados, com exceção explícita só quando o usuário configura "app local" (SPEC §5.3, cenário 2). **A checagem de IP precisa ser feita no IP resolvido, não na URL** (rebinding): **mecanismo pendente**, e a ADR indica um **proxy local** (`--proxy-server`) que resolve, valida e conecta, que também cobre WebSocket e subrequisição de service worker. Alvos novos (`window.open`, `Target.setAutoAttach`), downloads automáticos e permissões do navegador negados. Perfil descartável, sem cookies. Sandbox ligado em produção; o CI que precisar desligá-lo é exceção documentada, não herdada. Canal de CDP **por pipe ou loopback efêmero, hipótese**: não li o `chromiumoxide`. A captura nunca é enviada a provedor sem confirmação, e vale a mesma regra de T1 para o texto dentro da imagem (canal de injeção e pode ter dado pessoal) |
| T8 | **Webview do Tauri** vira ponte para os comandos Rust | CSP restrita definida em `tauri.conf.json` (**sem ela não vale nada**), com `default-src 'self'`, `img-src 'self' data:`, `connect-src` só `ipc:` e o IPC do Tauri, `frame-src 'none'`, nenhum recurso remoto na tela de revisão. Capabilities mínimas. **Nenhum comando devolve segredo ao frontend** depois de salvo. Os valores exatos saem da doc do Tauri na fatia; aqui são a regra |
| T9 | **Chave de API** exposta | Guardada no keyring do sistema. **Sem Secret Service, falha fechada** (decisão 3): a chave não é gravada, o usuário a digita a cada sessão e a tela diz como ligar um chaveiro. Chave fora de prompt, de log, de mensagem de erro e de `argv`. **Hipótese:** que "falha de gravação" seja distinguível de "erro real" (P-08) |
| T10 | **Executar código do repositório** | **Nunca** (SPEC §8.4). A "Future Extension" da §5.3 (subir servidor de desenvolvimento) fica **proibida** até outra ADR. Isso é **mais estrito que o SPEC §8.5**, que admite rodar app local com configuração explícita: é mudança de produto, e está dita aqui |
| T11 | **`.git` local hostil**: o `.git/config` de uma pasta importada manda executar comando | **Medido:** `git status` e `git ls-files` num repositório cujo `.git/config` tem `core.fsmonitor=<comando>` **executam o comando**, mesmo com `-c core.hooksPath=`; `git log` e `git rev-parse` não. Controle: **o app não roda `git` em pasta local importada.** `.gitignore` é lido por parser próprio ou pela crate `ignore`, e `.git/` é tratado como diretório excluído. Se um dia o app precisar de `git` na fonte local, só com `-c core.fsmonitor=false`, o ambiente isolado de T4 e uma ADR nova. Não medidos, mesmo vetor: `.git` que é arquivo `gitdir:`, `core.worktree`, `include.path`, `core.sshCommand`, `diff.external`, `textconv` |
| T12 | **Nome de arquivo** com caracteres de controle ou Unicode bidirecional (`\n`, ESC, U+202E, U+2066 a U+2069, largura zero) | Listagem por **`-z` / enumeração própria**, nunca texto separado por `\n`. Nomes com categoria Cc, Cf ou bidi são **recusados ou mostrados escapados** (`\u{202e}` literal) na UI e na tela de "o que vai sair"; no prompt só entram escapados. Delimitador aleatório (T1) impede um nome de fechar o bloco |
| T13 | **Dado que chega ao disco e ao pacote** | Decisão pendente para a fatia de persistência: guardar o prompt e a resposta no SQLite ou só metadados; arquivos do app com permissão `0600`; o que a exclusão de projeto apaga (clone, capturas, histórico). O pacote exportado pode ter trecho de repositório privado, captura de app local com dado real e texto da IA: o usuário confirma o conteúdo antes de exportar, e nomes de arquivo do pacote vêm de id gerado ou são validados contra `..` e separadores (zip-slip) |

## O que foi medido ou lido

| Afirmação | Estado |
|---|---|
| `GIT_ALLOW_PROTOCOL=https` recusa o transporte `file` (`fatal: transport 'file' not allowed`) | **Medido** (git 2.56.1, VM Arch, repositório de teste local). O auditor mediu também recusa de caminho, `http://` e `ext::`. **Clone `https` real e redirecionamento (`https` para outro host, para `http`) não foram medidos**: T4 não afirma que a variável cobre redirecionamento |
| Submódulo `ext::` e `--recurse-submodules` | Medido, mas **`ext::` é recusado pelo padrão do git mesmo sem `GIT_ALLOW_PROTOCOL`**: a medição **não prova o controle**. O controle de produção é `--no-recurse-submodules` (não recorrer), **não medido** como defesa |
| `.githooks/` rastreado não é executado no clone | Medido, **sem contraste** (nada o aciona). O que protege de verdade é hook global ou de template do usuário, e isso é T4 (ambiente isolado). `core.hooksPath` vazio e `/dev/null` desligaram os hooks de `.git/hooks` na 2.56.1 (auditor); a forma `/dev/null` é a adotada |
| Filtro global do usuário (por exemplo o `smudge` do `git-lfs`) executa no clone com `.gitattributes` hostil | **Medido pelo auditor**; `GIT_CONFIG_GLOBAL=/dev/null` ou `-c filter.x.smudge=` evitam. É o caso comum para quem instalou `git-lfs`. `.lfsconfig` hostil com `git-lfs` real: **não medido** (a VM não tem `git-lfs`) |
| `core.fsmonitor` no `.git/config` executa em `git status` e `git ls-files` | **Medido pelo auditor** (T11) |
| Symlink do repositório chega como symlink apontando para fora | Medido no Linux. Em Windows sem privilégio o `git` cria um arquivo de texto: limite, não afeta a conclusão |
| A CSP do Tauri só vale se definida em `tauri.conf.json` | **Lido na fonte:** v2.tauri.app/security/csp, 2026-12-09. Os valores de T8 **não** vêm da doc |
| `keyring` 4.2.0 sem daemon: erro e fallback | **Hipótese, não lido** (P-08) |
| `chromiumoxide`: interceptação de rede, pipe de CDP, alvos e downloads | **Hipótese, não lido** |
| Versão do `git` | Só 2.56.1 medida. **Versão mínima exigida e checagem de `git --version`: pendente.** Houve CVEs de clone e submódulo em 2024 e 2025 (de memória do auditor, **a conferir** nos avisos oficiais) |

## Alternativas descartadas
- **`git2` ou `gix`:** dependência nova e grande; comportamento com submódulos e symlinks não lido.
- **Lista de bloqueio** para o que vai ao provedor: erra para o lado de vazar o que não foi previsto.
- **Arquivo cifrado por senha** como fallback da chave: é criptografia nossa (AGENTS.md §4), pede biblioteca auditada e auditoria própria; fica fora do MVP.
- **`git` na pasta local** para ler `.gitignore`: executa código do `.git` hostil (T11).

## Consequências
- **Custo da lista de permissão:** a IA tem menos contexto, e o perfil do produto sai mais pobre em projetos com README fraco. Aceito: errar por falta é o erro barato para segredo.
- **Custo do "falhar fechado":** quem não tem Secret Service **sempre** cai em digitar a chave a cada sessão. A UI precisa de um texto próprio que diga isso e como sair; é tarefa da fatia de configuração de provedores.
- **Custo de não rodar `git` em pasta local:** a leitura de `.gitignore` e a listagem passam a ser código nosso (e a precisar de teste), em vez de `git ls-files`.
- **Limites conhecidos:** injeção de prompt não tem defesa completa (T1); segredo fora dos padrões e dentro da lista (por exemplo no README) ainda sai, e a revisão do usuário é a última camada; texto em captura enviada a modelo de visão; Windows e macOS não analisados (nomes reservados, colisão de caixa, symlink).
- **O P-04 fica resolvido como modelo, não como mecanismo.** Os mecanismos pendentes (teto de clone, token, abertura sem seguir link, checagem de IP no resolvido, versão mínima do `git`) viram o **P-08** e são **condição do spike de captura** (P-05).
- **Contratos de teste para a P-05** (cada um vira teste da fatia): symlink para fora, em componente intermediário ou trocado depois da listagem, não é lido; FIFO e dispositivo recusados; `..` e caminho absoluto recusados; arquivo acima do teto aparece como ignorado; pasta com `.git/config` com `core.fsmonitor` apontando para um marcador, o marcador **não** aparece; `gitconfig` global com filtro e `.gitattributes` com `filter=`, nenhum marcador depois do clone; nome com `\n` e outro com U+202E aparecem escapados e não fecham o bloco do prompt; `file:`, `chrome:`, `127.0.0.1` e um host que resolve para loopback recusados na captura, inclusive por redirecionamento; chave de API ausente de qualquer log e de qualquer resposta ao frontend; sem chaveiro, a chave não é gravada; arquivo fora da lista de permissão e nome de item excluído não entram no prompt; saída da IA com `<script>` e com `![](https://x/?q=)` aparece como texto e não faz requisição.
- Esta ADR não escolhe a lista exata de permissão, os tetos numéricos nem a origem do Chromium (P-05 e P-07).

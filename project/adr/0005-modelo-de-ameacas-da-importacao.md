# 0005: Modelo de ameaças da importação e da captura

**Data:** 2026-12-09

## Contexto
O herald lê repositórios (pasta local e GitHub) que são **entrada não confiável** (`SPEC.md` §5.1 e §8), manda parte deles a provedores de IA externos, navega em URLs por um Chromium controlado por CDP (ADR 0004) e guarda chaves de API. Esta ADR fixa as regras de segurança **antes de qualquer código** (AGENTS.md §4) e é a condição para o spike de captura da P-05.

Convenção: cada afirmação sobre ferramenta diz se foi **medida** (rodei), **lida na fonte** (doc da versão) ou é **hipótese**. É modelo de ameaças, não prova de segurança.

## Ativos
Chave de API do provedor; conteúdo do repositório (pode ser privado); capturas de tela; perfil do produto e textos gerados; arquivos locais do usuário fora do repositório.

## Atacantes e fronteiras de confiança
**Atacante:** autor de um repositório ou README hostil que o usuário importa; página navegada pela captura; texto devolvido pela IA (também não confiável); alguém que escreve num diretório que o app lê. **Fora de escopo:** malware local do mesmo usuário (lê o keyring e a memória do app de qualquer jeito) e o provedor de IA que o usuário escolheu confiar.

Fronteiras, onde o dado deixa de ser nosso e é validado **na entrada**:
1. repositório → app (arquivos, nomes, caminhos, symlinks, `.gitmodules`);
2. app → provedor externo (o que sai);
3. provedor → app (a resposta da IA);
4. app → Chromium → URL (CDP);
5. app → webview React (texto de repo, de IA e de página renderizado na tela);
6. app → `git` e rede (clone).

## Decisões do dono (2026-12-09)
1. **Clone do GitHub:** `git` do sistema por processo, protocolos limitados, sem hooks, raso. Sem `git2` nem `gix`.
2. **O que vai a um provedor externo:** **lista de permissão.** O que não está na lista não sai.
3. **Sem Secret Service no Linux:** **falhar fechado, sem salvar.** A chave de API não vai a disco.

## Ameaças e controles

| # | Ameaça | Controle (decisão) |
|---|---|---|
| T1 | **Injeção de prompt** em README, código ou nome de arquivo | O conteúdo do repositório entra no prompt só como dado delimitado, nunca como instrução. A IA não recebe ferramenta com efeito (sem rede, sem arquivo, sem execução). A saída é não confiável (T3). O perfil separa confirmado, inferido e suposição (SPEC §5.2). Não há defesa completa contra injeção: o limite é "o pior que ela faz é um texto ruim que o usuário revisa antes de exportar" (SPEC §1.3, aprovação humana) |
| T2 | **Segredo vaza ao provedor** | **Lista de permissão** (decisão 2): só tipos listados (README, docs, manifestos, listagem de nomes e trechos limitados) saem. Varredura de padrões de segredo (chaves, tokens, `-----BEGIN`) sobre o que sairia, como 2ª camada; achado remove o trecho e avisa. O usuário vê o que vai sair antes do 1º envio de cada projeto (SPEC §8.8). A lista exata e os tetos são decisão da P-05 |
| T3 | **Saída da IA ou de página** vira ataque (XSS, link, execução) | Tratada como texto: escapada na UI, nunca interpretada como HTML nem executada; links só `http` e `https` e mostrados com o destino |
| T4 | **Clone hostil** | `git` do sistema com `GIT_ALLOW_PROTOCOL=https`, `--depth 1`, `--no-recurse-submodules`, `core.hooksPath` vazio, diretório de destino exclusivo do app. Sem LFS. Teto de tamanho e de número de arquivos. Repositório privado só por método de autenticação configurado explicitamente (SPEC §5.1), com o token fora de URL, de log e de `argv` |
| T5 | **Caminho:** symlink para fora, `..`, caminho absoluto, nome enorme | Symlink **nunca é seguido**: vira "ignorado" na listagem. Todo caminho é resolvido e recusado se sai da raiz do projeto. Teto de profundidade e de comprimento de nome |
| T6 | **Arquivo gigante ou bomba** (zip, CSV, lockfile) | Teto de tamanho por arquivo e de total; acima do teto o arquivo é **recusado e listado como ignorado**, nunca truncado em silêncio |
| T7 | **Captura por CDP** navega onde não devia (`file:`, `chrome:`, `view-source:`, `javascript:`, metadados de nuvem, serviços em loopback) | Só `http` e `https`. IP privado, loopback e link-local barrados, com exceção explícita só quando o usuário configura "app local" (SPEC §8.5). Cada redirecionamento e cada subrequisição passam pela mesma checagem (interceptação de rede do CDP). Perfil de navegador descartável, sem cookies nem credenciais. Sandbox do Chromium ligado em produção; o CI que precisar desligá-lo é exceção documentada, não herdada. Canal de CDP por pipe ou loopback efêmero, não exposto a outros processos. A captura nunca é enviada a provedor sem confirmação |
| T8 | **Webview do Tauri** vira ponte para os comandos Rust (XSS no React) | CSP restrita definida em `tauri.conf.json` e capabilities mínimas. **Nenhum comando devolve segredo ao frontend** depois de salvo |
| T9 | **Chave de API** exposta | Guardada no keyring do sistema. **Sem Secret Service, falha fechada** (decisão 3): a chave não é gravada, o usuário a digita a cada sessão e a tela diz como ligar um chaveiro. Chave fora de prompt, de log, de mensagem de erro e de `argv` |
| T10 | **Executar código do repositório** | **Nunca** (SPEC §8.4). A "Future Extension" da §5.3 (subir servidor de desenvolvimento) fica **proibida** até outra ADR |

## O que foi medido ou lido

| Afirmação | Estado |
|---|---|
| `GIT_ALLOW_PROTOCOL=https` recusa outro transporte (`fatal: transport 'file' not allowed`) | **Medido**, git 2.56.1, VM Arch. Só o caminho de recusa; **um clone `https` de verdade não foi medido** |
| Com `--recurse-submodules`, um submódulo `ext::` é recusado sob `GIT_ALLOW_PROTOCOL=file` e o comando nele não roda (`transport 'ext' not allowed`, nenhum arquivo criado) | **Medido**, mesma versão, repositório de teste local |
| Um diretório `.githooks/` rastreado vem como arquivo comum e **não é executado** no clone; hook em `.git/hooks` não vem no clone | **Medido** (hook não rodou). Vale só enquanto nada do app definir `core.hooksPath` para dentro do repositório clonado |
| Um symlink do repositório chega como symlink, apontando para fora (`-> /etc/hostname`) | **Medido**: o clone o cria, então T5 (nunca seguir) é necessário |
| O app Tauri só aplica CSP **se ela estiver definida** em `tauri.conf.json`; recomenda restringir os hosts e evitar scripts remotos | **Lido na fonte**: doc oficial v2.tauri.app/security/csp, 2026-12-09 |
| `keyring` 4.2.0 sem daemon de Secret Service: qual erro devolve, e se há fallback embutido | **Hipótese, não lido.** A ADR não depende do erro exato: o app trata qualquer falha de gravação ou leitura como "sem chaveiro". O README do crate não trata do caso; o erro exato precisa de leitura da fonte antes do código |
| Filtros `.gitattributes` (`filter=`) e LFS no clone | **Não medido.** Filtro precisa de configuração no `git config` do usuário, não do repositório (hipótese); LFS fica desligado por T4 |

## Alternativas descartadas
- **`git2` ou `gix`:** dependência nova e grande; comportamento com submódulos e symlinks não lido.
- **Lista de bloqueio** para o que vai ao provedor: erra para o lado de vazar o que não foi previsto.
- **Arquivo cifrado por senha** como fallback da chave: é criptografia nossa (AGENTS.md §4), pede biblioteca auditada e auditoria própria; fica fora do MVP.

## Consequências
- **Custo da lista de permissão:** a IA tem menos contexto, e o perfil do produto sai mais pobre em projetos com README fraco. Aceito: errar por falta é o erro barato para segredo.
- **Custo do "falhar fechado":** quem não tem Secret Service **sempre** cai em digitar a chave a cada sessão. A UI precisa de um texto próprio que diga isso e como sair (instalar ou ligar um chaveiro); esse texto é tarefa da fatia de configuração de provedores.
- **Limites conhecidos:** injeção de prompt não tem defesa completa (T1); repositório que cabe nos tetos e tem segredo fora dos padrões e dentro da lista (por exemplo, no README) ainda sai, e a revisão do usuário é a última camada; DNS rebinding contra a checagem de IP exige resolver e fixar o IP antes de conectar (a ser tratado no spike, não verificado aqui).
- **Contratos de teste para a P-05** (cada um vira teste da fatia): symlink para fora não é lido nem listado como conteúdo; `..` e caminho absoluto recusados; arquivo acima do teto aparece como ignorado; `file:`, `chrome:` e `127.0.0.1` recusados na captura, inclusive por redirecionamento; chave de API ausente de qualquer log e de qualquer resposta ao frontend; sem chaveiro, a chave não é gravada; arquivo fora da lista de permissão não entra no prompt; saída da IA com `<script>` aparece como texto.
- Esta ADR não escolhe a lista exata de permissão, os tetos numéricos nem a origem do Chromium (P-05 e P-07).

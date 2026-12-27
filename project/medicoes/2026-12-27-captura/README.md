# Medição do navegador da captura: Chrome 158.0.8127.88 num runner `ubuntu-24.04`, headless, com `chromiumoxide` 0.9.1

Fatia 5a (Sessão 22). **Vale para essa condição**: não foi medido no PC do dono, em Arch ou outra distro, nem com o Chromium snap.

Duas rodadas no GitHub Actions: runs `52062072750` (head `7572915`) e `52062583038` (head `ddc677f`), na branch descartável `mut/medicao-captura` (PR #322, fechado sem merge). A 2ª só acrescentou o controle sem proxy e o registro de `CONNECT` ao teste de WebRTC.

Aqui ficam a cópia do harness: `run.py`, `main.rs`, `Cargo.toml` (sem o lock) e `workflow.yml` (inerte nesta pasta).

## Como ler
Cada pedido levou um nonce, procurado no log do proxy de teste e no do destino: **via proxy**, **direto** ou **não feito** (nenhum dos dois; não prova bloqueio). O proxy responde por tabela fixa e não encaminha para fora. "Padrão" é a lista de flags do `chromiumoxide`; "candidata" é a mesma sem `disable-popup-blocking`. A candidata só rodou em B1, B2, B3/B4 e no popup, com o mesmo resultado da padrão em B1 a B4; o resto (navegador, download e DNS) rodou só com a padrão.

## Navegador
| # | Pergunta | Resultado |
|---|---|---|
| A1 | Sandbox no `/opt/google/chrome` | **Ativo**: renderer com `Seccomp: 2` e namespaces `user`, `pid` e `net` próprios. Controle `no_sandbox`: `Seccomp: 0`, namespaces do host. Igual pelo lançador `/usr/bin/google-chrome`. `apparmor_restrict_unprivileged_userns=1`. O Chromium em zip do runner **não abre** (`No usable sandbox`) |
| A2 | `full_page` | Página de 3000 px capturada inteira. **A 2ª captura sai com 780 px de largura** (a 1ª sai com o viewport pedido, 800 ou 1200). Causa lida: o `chromiumoxide` limpa o override de métricas depois do `full_page` (`handler/page.rs:445-446`), e o viewport se perde. 1 erro no fluxo do handler por execução do A2 (tipo não registrado) |
| A3 | Certificado | **O padrão aceita certificado inválido** e o servidor recebe o HTTP. Com `respect_https_errors()`: `ERR_CERT_AUTHORITY_INVALID`, servidor não recebe o HTTP; certificado válido (CA no NSS do `HOME`) segue aceito. Os casos passam pelo proxy por `CONNECT` (nos dois com `respect_https_errors()` isso é dedução: a coluna do log acumula os anteriores, mas `*.test` não resolve fora do proxy) |
| A4 | `Browser.getBrowserCommandLine` | **Mostra o que o lançador acrescenta** (lançador de teste: `--no-sandbox`, `--no-proxy-server` e um 2º `--proxy-bypass-list`, os três visíveis). O `google-chrome` do runner não acrescentou **nome** de flag em relação ao binário (os valores não foram comparados, fora o `--proxy-bypass-list`). O Chrome acrescenta flags próprias (`--flag-switches-begin/end`, `--noerrdialogs`, `--ozone-*`, `--use-angle`), que uma lista de aceitas teria de incluir. Qual `--proxy-bypass-list` vence: não medido |
| A5 | Outro usuário | **`nobody` leu o `webSocketDebuggerUrl`** em `http://127.0.0.1:<porta>/json/version`. Só a leitura foi medida; que quem tem essa URL controla o navegador é o funcionamento do CDP, não testado aqui |
| A6 | Sobras | Contados os processos com o caminho do perfil na linha de comando, 3 s depois. `close`, `kill` e `drop`: nenhum processo vivo; o perfil passado pelo chamador fica no disco. `/tmp/com.google.Chrome.*` sobrou com `kill` e `drop` nas duas rodadas, e com `close` em uma delas. **`SIGKILL` no programa: o navegador continua vivo (12 processos)**. Algo também escreve em `HOME` (`.local/share`, `.cache/fontconfig`; o teste usou um `HOME` temporário e o lançador `/usr/bin/google-chrome`, então parte pode ser dele) |
| A7 | Variável de ambiente | **Medido:** com `SSLKEYLOGFILE` (passada por `BrowserConfig::env`), o navegador grava as chaves TLS. **Lido, não medido:** o ambiente do processo pai é herdado, porque o `chromiumoxide` 0.9.1 só acrescenta variáveis (`envs`), sem `env_clear` nem `env_remove` |

## Rede
### B1: o que desvia do proxy
Canais: navegação, redirecionamento a partir de origem pública, `fetch`, redirecionamento em `fetch`, WebSocket, service worker, `window.open` e `fetch` a partir de origem pública. Igual nas duas listas de flags.

| Destino | Sem `<-loopback>` | Com `--proxy-bypass-list=<-loopback>` |
|---|---|---|
| `127.0.0.1`, `localhost`, `localhost.`, `x.localhost`, `[::1]`, `[::ffff:127.0.0.1]`, `2130706433`, `169.254.77.1` | **direto** | via proxy |
| `0.0.0.0`, `[::]`, IP não loopback do runner | via proxy | via proxy |
| `[fe80::77]` (sem zona) | não feito | via proxy |

A página de origem "pública" alcançou o loopback por `fetch`, sem erro no JS. Isso não diz como o Chrome trata rede local fora daqui: essa página foi servida por um proxy em `127.0.0.1`. Para o herald, quem tem de recusar o destino é o proxy.

Na 2ª rodada, o canal service worker de uma configuração (padrão, sem `<-loopback>`) estourou o prazo de 25 s: esse canal, nessa configuração, só foi medido na 1ª.

### B2: WebRTC e WebTransport, para o IP do próprio runner
| Caso | STUN (UDP) | Candidato remoto direto (UDP) | TURN por TCP | WebTransport |
|---|---|---|---|---|
| Sem proxy e sem a flag (controle) | chega direto | chega direto | chega direto | chega direto |
| Com proxy, sem a flag | **chega direto** | **chega direto** | pelo proxy (`CONNECT`) | não sai |
| Com proxy e `disable_non_proxied_udp` | não sai | não sai | pelo proxy (`CONNECT`) | não sai |
| Com proxy, a flag e a política `WebRtcIPHandling: default` | **chega direto** | **chega direto** | pelo proxy (`CONNECT`) | não sai |

**A política do sistema anula a flag.**

### B3 e B4: quando algo vence o `--proxy-server`
Critério positivo candidato: o proxy recebe o pedido a um nome que só ele resolve **e** o pedido a `127.0.0.1`.

| Caso | O critério passa? |
|---|---|
| Sem política; só `URLBlocklist` (controle de que a política é lida) | sim |
| `ProxyMode=direct`; `ProxySettings` direct; PAC direct | não |
| `ProxyMode=fixed_servers` e PAC para outro proxy | não (o nome vai ao outro proxy) |
| Flags `--no-proxy-server` e `--proxy-pac-url` | não |

O critério **falhou nos 7 casos** em que algo venceu a flag e passou nos 2 sem. **Os 7 trocam o proxy inteiro.** O teste só prova o caminho dos dois hosts que pede: um desvio por host (um `--proxy-bypass-list` a mais, uma extensão que escolha por endereço) não foi medido, e pela regra da flag passaria. Ele não substitui a conferência da linha de comando, e não enxerga `WebRtcIPHandling`. **Não medido:** extensão forçada por política (exige CRX assinado) e política alterada durante a captura.

### B5: downloads, popups e DNS
- **Download:** sem negar, o arquivo é gravado; com `Browser.setDownloadBehavior=deny`, não.
- **Popup sem gesto:** abre com o padrão do `chromiumoxide`; bloqueado com a lista candidata. **Com gesto do usuário abre nas duas** (canal `window.open` de B1): tirar a flag não basta para negar alvos novos.
- **DNS:** sem proxy, o `tcpdump` viu o nome navegado e o `dns-prefetch`; com proxy, não viu nenhum dos dois. O harness não registrou se, com proxy, a navegação e o `dns-prefetch` aconteceram, e por isso também não diz se `--host-resolver-rules` tem efeito.

## Fora do que foi medido
Chromium snap; autenticação do proxy em "app local"; extensão forçada; política pela nuvem; qual de duas flags repetidas vence; IPv6 global; destinos fora do próprio runner; `https` e `wss` nos destinos de B1 (tudo foi `http` e `ws`); IP em octal ou hexadecimal; download em alvo novo; outros valores de `WebRtcIPHandling`; variáveis que os lançadores leem; uso de memória de uma página muito alta com `full_page`.

# 0012: O proxy que decide para onde a captura pode ir

**Data:** 2026-12-27

## Contexto
A ADR 0005 (T7) exige que a captura só alcance endereços permitidos, checando o **IP resolvido** e não a URL, por causa de rebinding. A ADR 0006 (fatia 5) e o P-08 (1) apontaram um proxy local. A fatia 5a mediu que, com `<-loopback>`, o Chrome 158 manda ao proxy os destinos testados. A fatia 5b escreveu o proxy, ainda sem navegador.

## Decisão
Crate `herald-capture`. `Proxy::start(Target)` sobe em `127.0.0.1`, numa thread com runtime próprio, resolve cada destino, decide e conecta **no mesmo `SocketAddr` que conferiu**. `hyper` e `tokio` (dono, 2026-12-27); o único crate novo no lock é o `httpdate`, exigido pelo modo servidor do `hyper`.

- **Sempre barrado**, mesmo em app local: link-local, não especificado, multicast, faixas especiais da IANA, endereços de metadados de nuvem e a porta do próprio proxy.
- **Público:** IPv4 fora das faixas especiais; IPv6 em `2000::/3` fora das especiais; IPv4 mapeado é julgado como IPv4.
- **A própria máquina por IP global** é recusada: o proxy compara o destino com o IP de origem que o sistema usaria e, se forem diferentes, tenta um `bind` no destino (é o que pega um IPv4 secundário).
- **App local libera só o host:porta digitado** (dono). Aceita então também loopback, RFC 1918 e `fc00::/7`, com os IPs fixados na partida; `localhost` e `*.localhost` são loopback sem DNS. **Resposta com IP público e local juntos é recusada** (dono, fatia 5c-1): um site de fora responderia os dois para ganhar a exceção.
- `.local` é recusado pelo nome, fora do app local digitado.
- Um endereço proibido na resposta do DNS recusa o destino inteiro. Os aprovados são tentados em ordem, cada um com sua parte de um prazo único que inclui o DNS.
- Só `CONNECT host:porta` e `http://` absoluto. O `Host` recebido nunca escolhe o destino; cabeçalhos hop-by-hop saem nos dois sentidos; conexão nova por pedido; `407` e `101` do destino viram `502`.
- **Registro:** cada destino entra na chegada como `Pending` e recebe o resultado depois, só `host:porta`, com teto de entradas e contadores do que ficou de fora. É o que a fatia 5c usa para o teste positivo e para saber que a página foi barrada.

## Alternativas descartadas
- **Conferir a URL, ou o nome, e deixar o navegador conectar:** resolve duas vezes, e o rebinding passa entre elas.
- **Interceptação pelo CDP:** não cobre a subrequisição de service worker nem fixa o IP conectado (hipótese, não medido).
- **Escrever o servidor HTTP à mão:** parsing de entrada hostil é o que uma biblioteca mantida faz melhor.
- **App local liberando toda a rede local:** a página capturada alcançaria o roteador e os outros serviços da casa.

## Consequências
- `localhost` e `127.0.0.1` são origens diferentes, e uma API em outra porta do mesmo app é recusada.
- O proxy sozinho não protege: quem faz o navegador passar por ele são as flags e o teste positivo (fatia 5c-1).
- O navegador tem de morrer **antes** do `Proxy`: depois, outro processo pode ocupar a porta.
- A partida do proxy bloqueia enquanto resolve o nome do app local (até 10 s).

## A captura sobre o proxy (fatia 5c-1)
A fronteira da ADR 0004 é `herald_capture::capture(&Target) -> Report`; o proxy e o registro são internos, e `Proxy::start` saiu.

- **Teste positivo antes da URL:** um nome `.invalid` aleatório e uma porta desta máquina têm de aparecer no registro.
- **O print só sai se** a URL final é `http(s)`, não é página de erro do Chrome e algum pedido ao `host:porta` dela passou. A última entrada não decide: um pedido da própria página ainda aberto ou caído derrubava uma captura boa (dono).
- **Em página de erro,** a última entrada escolhe o texto, e `--app-local` só é sugerido se nenhum pedido àquele destino passou.
- **A marca de página de erro é a única defesa** contra gravar uma recarga que o proxy recusou. Medido por `http` no Chrome do CI (testes `a_reload_*`), não no Chromium do Arch nem por `https`.
- **Sem espera própria para navegação por script:** no Chrome do CI o print já a aguarda (destino de 2 s; causa não conhecida). Uma contagem por `frameStartedLoading` foi escrita e apagada, porque nenhum teste a distinguia.

## Limites abertos
- **Nome de casa com IPv4 local e IPv6 global** é recusado mesmo com `--app-local`, e o texto não diz a saída, que é digitar o IP.
- **Página sem `load` em 30 s** (limite de navegação do `chromiumoxide`) não é capturada (dono). Download e resposta sem documento esperam esses 30 s.
- **Sem texto próprio:** perfil temporário que não dá para criar (`TMPDIR` fora do UTF-8 ou sem escrita) sai como falha do navegador, e falha ao subir o proxy sai como "não consegui conectar ao destino".
- **A pasta de saída só é conferida no fim:** um erro de digitação custa a captura.
- **Alvos novos e permissões do navegador** não são negados (ADR 0005, T7): P-08, fatia 5c-2.
- **App local** não aceita `0.0.0.0` digitado, `100.64/10` (inclui Tailscale) nem nome que responda `fe80::`.
- **Sua rede:** vizinhos com IPv6 global, e o roteador pelo IP público da casa, continuam alcançáveis.
- **Sem autenticação:** outro usuário da máquina pode usar o proxy durante a captura.
- **Própria máquina:** com `net.ipv4.ip_nonlocal_bind=1` (ou o equivalente IPv6), um IPv4 público secundário volta a passar, sem aviso (medido pelo auditor no kernel).
- **Disponibilidade da própria captura, não acesso:** um túnel cujo destino não fecha segura a vaga até o `Drop`; consultas DNS lentas ocupam o pool de threads; o prazo da resposta inclui o envio do corpo; depois do cabeçalho não há prazo; um IP lento tem só a sua fração dos 10 s.
- **Registro:** o que o `hyper` recusa antes de entregar o pedido (linha inválida, cabeçalho grande demais) não é contado; `rejected == 0` não quer dizer "nada malformado chegou".
- **Não medido:** `ws://` via `CONNECT` no Chrome real pelo proxy do produto; `TCP_NODELAY` ausente nos túneis; macOS e Windows. Rede só com NAT64 não captura (hipótese).

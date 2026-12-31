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
A fronteira da ADR 0004 é `herald_capture::capture(&Target, &CaptureOptions) -> Report`; o proxy e o registro são internos, e `Proxy::start` saiu.

- **Teste positivo antes da URL:** um nome `.invalid` aleatório e uma porta desta máquina têm de aparecer no registro.
- **O print só sai se** a URL final é `http(s)`, não é página de erro do Chrome e algum pedido ao `host:porta` dela passou. A última entrada não decide: um pedido da própria página ainda aberto ou caído derrubava uma captura boa (dono).
- **Em página de erro,** a última entrada escolhe o texto, e `--app-local` só é sugerido se nenhum pedido àquele destino passou.
- **A marca de página de erro é a única defesa** contra gravar uma recarga que o proxy recusou. Medido por `http` no Chrome do CI (testes `a_reload_*`), não no Chromium do Arch nem por `https`.
- **Sem espera própria para navegação por script:** no Chrome do CI o print já a aguarda (destino de 2 s; causa não conhecida). Uma contagem por `frameStartedLoading` foi escrita e apagada, porque nenhum teste a distinguia.

## Janela, permissões, tela e página inteira (fatia 5c-2)
- **Janela nova é detectada e recusada, não impedida** (dono): os alvos do tipo página de antes da URL são comparados com os de depois do print. Nenhuma flag nova: `--block-new-web-contents` só existe no headless-shell (fonte do Chromium 158, lida pelo auditor).
- **Permissões negadas antes da URL:** as seis que o Chrome do CI concedia sem pergunta (acelerômetro, giroscópio, magnetômetro, `background-sync`, `payment-handler`, wake lock) e localização, notificação, câmera e microfone, para o caso de uma política do sistema (não medido se o `setPermission` vence a política). Não é a lista completa do Chrome.
- **Toque desligado:** o `chromiumoxide` liga a emulação em toda página (medido: `pointer: coarse` era verdade na 5c-1).
- **Tela:** `--viewport` de 200x200 a 3840x2160, padrão 1280x800.
- **Página inteira:** recorte além da tela, sem mudar a tela do CSS (`100vh` continua do mesmo tamanho), com teto de 16384 px, cortado e avisado. A altura é relida depois do print; se mudou, o print é refeito uma vez.

### Limites da 5c-2
- Janela que abre e se fecha antes da conferência, ou abre depois dela, não é vista; os pedidos dela passam pelo proxy.
- **Prerender não reproduzido:** um teste com `speculationrules` não conseguiu fazer o Chrome do CI prerenderizar (`/next` foi pedido e o documento não rodou, run 52208526142), e foi retirado (dono). Pela fonte, `getTargets` não lista a página prerenderizada (leitura do auditor, não medida). Se listar, o efeito é recusar uma captura boa.
- `background-fetch` não é negado por `setPermission` (leitura do auditor); `clipboard-write` e `pointer-lock` não estão na lista. Um nome de permissão que o Chrome não reconheça derruba toda captura como falha do navegador.
- **Custo do pior caso** (3840x16384 de ruído, Chrome do CI, um print, run 52201847174): 10,6 s, navegador de 1,8 para 3,6 GB (RSS somado, conta memória compartilhada mais de uma vez), herald 675 MB. O dono manteve o teto. Página que muda de altura é impressa duas vezes, o que pode dobrar o tempo (não medido).
- A página recebe um `resize` durante o print; o que muda depois da medida do print entregue fica de fora, sem aviso. O mesmo para largura além da tela, rolagem interna e conteúdo preguiçoso.
- **Redirecionamento por script lento:** o auditor apontou, pela fonte, que o print inteiro poderia medir o destino pela metade; o teste com destino lento não reproduziu.
- O tamanho do PNG devolvido não é conferido contra o recorte pedido.
- Se o herald for morto por falta de memória, o perfil temporário fica e o navegador pode continuar aberto.
- Nada disso foi medido no Chromium do Arch.

## Limites abertos
- **Nome de casa com IPv4 local e IPv6 global** é recusado mesmo com `--app-local`, e o texto não diz a saída, que é digitar o IP.
- **Página sem `load` em 30 s** (limite de navegação do `chromiumoxide`) não é capturada (dono). Download e resposta sem documento esperam esses 30 s.
- **Sem texto próprio:** perfil temporário que não dá para criar (`TMPDIR` fora do UTF-8 ou sem escrita) sai como falha do navegador, e falha ao subir o proxy sai como "não consegui conectar ao destino".
- **A pasta de saída só é conferida no fim:** um erro de digitação custa a captura.
- **Janela nova e permissões:** ver a seção da fatia 5c-2.
- **App local** não aceita `0.0.0.0` digitado, `100.64/10` (inclui Tailscale) nem nome que responda `fe80::`.
- **Sua rede:** vizinhos com IPv6 global, e o roteador pelo IP público da casa, continuam alcançáveis.
- **Sem autenticação:** outro usuário da máquina pode usar o proxy durante a captura.
- **Própria máquina:** com `net.ipv4.ip_nonlocal_bind=1` (ou o equivalente IPv6), um IPv4 público secundário volta a passar, sem aviso (medido pelo auditor no kernel).
- **Disponibilidade da própria captura, não acesso:** um túnel cujo destino não fecha segura a vaga até o `Drop`; consultas DNS lentas ocupam o pool de threads; o prazo da resposta inclui o envio do corpo; depois do cabeçalho não há prazo; um IP lento tem só a sua fração dos 10 s.
- **Registro:** o que o `hyper` recusa antes de entregar o pedido (linha inválida, cabeçalho grande demais) não é contado; `rejected == 0` não quer dizer "nada malformado chegou".
- **Não medido:** `ws://` via `CONNECT` no Chrome real pelo proxy do produto; `TCP_NODELAY` ausente nos túneis; macOS e Windows. Rede só com NAT64 não captura (hipótese).

## A captura na casca (fatia 5c-3, Sessão 32)
- **Comando `capture_page`** (`src-tauri/src/capture.rs` + `lib.rs`): recebe `input: { url, local_app, width, height, full_page }` (`deny_unknown_fields`; `width`/`height` em `u64` para o serde não recusar número enorme em inglês), valida URL (`Target::public`/`Target::local_app` pelo booleano) e viewport **antes** de abrir o seletor nativo de salvar (`blocking_save_file`, título `Escolha onde salvar a captura de {host:porta}`, nome sugerido `captura.png`, filtro PNG). A webview nunca manda caminho; o `host:porta` vem de `Target::host_port` (sem caminho, query nem usuário).
- **Ordem:** trava (`CaptureGuard`, uma captura por vez no app) → URL → viewport (constantes de `herald-capture` nos textos) → seletor (cancelado = `cancelled`, sem capturar) → se o caminho já existe (`symlink_metadata`: arquivo, link, link quebrado ou pasta) recusa **antes** de capturar → `herald_capture::capture` → `write_png_new` (novo em `herald-capture`, o mesmo da CLI: temporário ao lado, `O_EXCL`/`hard_link`, `0600`; o `O_EXCL` continua valendo contra corrida) → `captured`/`refused` com `warnings` já escapados, na ordem `blocked` → `height_capped` → `leftover`; nas recusas pós-captura (destino que apareceu durante a captura ou falha de escrita) os avisos do print acompanham o `leftover` (Sessão 55, #706), enquanto nas recusas pré-captura a lista é vazia e no erro da captura só vem o `leftover` do relatório.
- **Resposta:** enum marcado em JSON `cancelled | captured { path, warnings } | refused { text, warnings }`; caminho, flag e caminho do aviso saem por `escape`. Os caminhos e a flag citados nas frases (`exists_text`, `write_failed_text`, `leftover_text` e `Policy`/`Flag` em `refusal_text`) vão entre FSI (U+2068) e PDI (U+2069), como um `<bdi>` — letras R/AL são letras e passam pelo `escape`; sem o isolado, reordenariam a frase; um controle bidi do próprio valor sai escapado (`\u{202e}`) e não fecha o isolado. A `Flag` entra porque `check_command_line` pode devolver um argumento com caminho (p. ex. `--user-data-dir=...`) ou extra. O `path` de `captured` não leva FSI/PDI (a tela o mostra em `<bdi>`); o `host:porta` de `title_for` também não leva (o `host_str` do `url` sai em punycode/IPv6 ASCII). As recusas da casca diferem das da CLI em 3 variantes; das 11 variantes de `CaptureError`, 8 são iguais às da CLI e 3 foram redigidas (`LocalAddress` manda marcar a caixa `É um app local`; `NotConnected` e `Browser` cobrem todas as causas). `URL inválida` (inclui usuário/senha), `viewport`, `esse caminho já existe` e `não consegui gravar` também têm redação própria em relação à CLI; `captura em andamento` é nova (a CLI não tem). Os textos da CLI (`crates/herald-cli/src/capture.rs`) também isolam o caminho e a flag entre FSI/PDI (Sessão 36, P-08); o caminho da captura gravada leva o isolado (saída em texto puro, sem `<bdi>`).
- **Tela (`app/src/CapturePanel.tsx`):** seção `Captura de tela` na página principal, depois do resultado da importação; campos `URL`, `Largura (px)` (1280), `Altura (px)` (800), caixas `É um app local (roda neste PC ou na minha rede)` e `Página inteira`, botão `Capturar`. Enquanto chama: `escolhendo o destino e capturando...`; sucesso: `Captura gravada em` + caminho em `<bdi>`; recusa e avisos em linhas próprias; cancelar não mostra mensagem. Resultado, recusa e avisos somem no próximo clique em `Capturar`. A tela não chama o Rust ao montar e não usa `<pre>`. O número é validado no front só como inteiro seguro ≥ 1 (`largura ou altura inválida: digite só um número inteiro`); a faixa fica no Rust.
- **Consentimento do app local:** a caixa é da webview; a exceção do proxy é ligada pelo `local_app` que a webview manda. O título do seletor mostra o `host:porta` do destino para a pessoa ver o que vai ser capturado antes de aceitar; o risco de webview comprometida continua (ADR 0005 T7 e P-20).
- **Decisão do dono (plano de 2026-12-29):** caminho já existe é recusado sempre (nunca sobrescreve, mesmo se o seletor do SO perguntou "substituir"); `local_app` com título do seletor mostrando `host:porta`; os textos acima aprovados.
- **Limites abertos:** P-20.

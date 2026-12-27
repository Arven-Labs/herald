# 0011: De onde vem o Chromium da captura: o do sistema

**Data:** 2026-12-27

## Contexto
A ADR 0004 decidiu que a captura fala com um Chromium por CDP e deixou aberta a origem dele (P-07): o do sistema, um baixado na primeira execução ou um empacotado. A fatia 5 (spike de captura, ADR 0006) depende disso. A ADR 0005 (T7) exige perfil descartável, sandbox ligado em produção e checagem de IP por um proxy local, mecanismo ainda pendente (P-08). O P-07 previa resolver junto do spike; a decisão veio antes dele, por isso esta ADR diz o que a reabre. Ainda não há código de captura.

## Decisão
**Chrome ou Chromium instalado no sistema.** O herald não baixa nem empacota navegador. Decisão do dono em 2026-12-27. Vale só para Linux; Windows e macOS seguem não analisados.

- **Integridade e atualização** são do gerenciador de pacotes do usuário. O herald não confere a versão: um navegador desatualizado continua sendo risco.
- **Sem navegador**, a captura falha com erro claro e o resto do app funciona. O texto deste erro, e o de cada recusa abaixo, é decisão do dono, na fatia 5.
- **A detecção é do Rust**, numa lista fixa de caminhos absolutos do sistema, com o pacote nativo antes do snap. Não consulta a variável `CHROME` nem o `PATH`, e o caminho é passado explicitamente ao `chromiumoxide` (a detecção dele não roda). A lista exata é fixada no spike.
- **O caminho do executável nunca vem da webview nem do repositório importado.** Quem escolhe o executável escolhe que programa o app roda. Não há campo de caminho na primeira versão.
- **Sandbox ligado**, sem `--no-sandbox` no produto.
- **Perfil temporário novo por execução**, em pasta `0700`, removido depois de o navegador morrer. O padrão do `chromiumoxide` 0.9.1 é uma pasta fixa (`temp_dir()/chromiumoxide-runner`), sem remoção no código lido, o que contraria o T7. Um `SIGKILL` no herald deixa resíduo, possivelmente com dado de app local (T13).
- **Feature `fetcher` do `chromiumoxide` desligada.**
- Tudo fica atrás da fronteira de captura que a ADR 0004 exige.

O que o navegador do sistema e os padrões do `chromiumoxide` exigem da fatia 5:

- **Certificado TLS validado.** O `chromiumoxide` 0.9.1 ignora erro de certificado por padrão; o herald chama `respect_https_errors()`, com teste de certificado inválido.
- **Proxy conferido a cada captura, antes de abrir a URL, na máquina do usuário.** Um teste no CI só prova o runner: a política mora em cada máquina e pode mudar com o navegador aberto. Se não der para confirmar que o tráfego passa pelo proxy, a captura é recusada. Mudança de política durante a captura não é detectada. O mecanismo é do spike (P-08).
- **Flags contra o desvio:** `--proxy-bypass-list=<-loopback>` e `--webrtc-ip-handling-policy=disable_non_proxied_udp`. ~~O efeito delas não foi medido.~~ Medido na fatia 5a: ver "Medido em 2026-12-27".
- **Linha de comando efetiva conferida antes de abrir a URL.** Em algumas distros o caminho é um lançador que acrescenta flags de arquivo (`chromium-flags.conf` no Arch, `chrome-flags.conf` no pacote `google-chrome` do AUR, `/etc/chromium.d/` no Debian), que podem desligar o sandbox ou anular o proxy. Se não der para garantir que nenhuma flag enfraquece sandbox, TLS ou proxy, a captura é recusada. **Decidido pelo dono em 2026-12-27: lista de flags aceitas**; flag fora da lista recusa a captura. A de proibidas foi descartada porque a flag esquecida passa. A lista é fixada na fatia 5c. O Chrome acrescenta flags próprias (visto na fatia 5a), então a recusa pode ser falsa numa máquina ou versão não medida. A fatia 5a mostrou que a linha por CDP traz o que um lançador acrescenta; ler por ali ou chamar o binário sem lançador segue em aberto.
- **Argumentos sem o `--` inicial** (`("proxy-server", valor)`): o `chromiumoxide` acrescenta o `--`, e um `----proxy-server` seria ignorado em silêncio.

## Alternativas descartadas
- **Baixar na primeira execução.** O JSON do Chrome for Testing traz só `platform` e `url`, sem hash, e o `fetcher` baixa e descompacta sem verificação no arquivo lido (`src/fetcher/mod.rs`). Teríamos de fixar o hash no repo e atualizá-lo a cada versão. No Ubuntu 23.10+, o perfil AppArmor cobre o Chrome de `/opt/google/chrome`; um build fora dele não abre com o sandbox sem ajuste no sistema (doc e código do Chromium).
- **Empacotar.** 414 MB (Chromium) ou 282 MB (headless shell), medidos com o Playwright, e a atualização de segurança do navegador passa a ser nossa.
- **Webview do próprio Tauri (WebKitGTK).** Põe a página hostil no motor do app e reabre a ADR 0004.
- **Sistema com "baixar" como reserva.** Soma os dois custos sem dor medida.
- **Adiar a fatia 5.** A fatia 6 depende de um provedor de imagem, que não existe.

## Consequências
- Instalar um navegador é pré-requisito da captura.
- **Quem cai sempre na recusa**, pelas regras acima: máquina com política de proxy; lançador ou navegador com flag fora da lista de aceitas; política que proíbe headless ou depuração remota; app local em `https` com certificado em que o sistema não confia (cenário "app local" da SPEC §5.3).
- **Reverter** é barato no código (um módulo, nada persistido). Passar depois para "baixar" custa hash, atualização, disco, AppArmor e texto de tela novo; o caminho inverso tiraria do usuário algo que ele já tem.
- A decisão pressupõe pacote nativo. Um herald em Flatpak ou Snap não executaria o Chrome do host sem furar o próprio sandbox (hipótese). Hoje `bundle.active` é `false`.

**Reabre se:** o spike não funcionar com o Chrome do runner, nem com `chromiumoxide` nem com `headless_chrome` (ADR 0004); ou ao escolher o formato do instalador.

## Fixado na fatia 5c-1
- **Caminhos:** `/usr/lib/chromium/chromium` e `/opt/google/chrome/chrome`, o binário direto (decisão do dono): `chromium-flags.conf` não é lido.
- **Políticas:** todo arquivo de `managed/` e `recommended/` da pasta do navegador; chave `Proxy*`, `WebRtcIP*` ou `Extension*`, arquivo que não se entende ou token em `enrollment/` recusam a captura.
- **Flags aceitas:** as nossas, as que o `chromiumoxide` sempre põe e as que o Chrome acrescenta, em `crates/herald-capture/src/browser.rs`. A conferência olha nome, valor, repetição e ausência. A lista vem do Chrome do CI: o Chromium do Arch pode acrescentar outra, e a captura recusa dizendo qual.

## Limites e não verificado
- **Perfil novo não isola a captura da máquina.** As políticas do sistema (`/etc/opt/chrome/policies`, `/etc/chromium/policies`, `/etc/chromium-browser/policies`) continuam valendo: podem forçar extensões, e `ProxySettings` ou `ProxyMode` fazem o Chrome ignorar o `--proxy-server` do T7. Uma extensão que controle o proxy também vence a flag, e `--disable-extensions` não barra a forçada por política. Políticas podem ainda proibir o headless ou a depuração remota, e aí a captura falha sempre naquela máquina.
- **O Chrome não manda ao proxy, por padrão,** `localhost`, `*.localhost`, `127.0.0.0/8`, `::1`, `169.254/16` (onde fica o endereço de metadados de nuvem), `fe80::/10` ~~e os endereços não especificados~~ (errado: `0.0.0.0` e `[::]` foram ao proxy, medido na Sessão 22). Sem `<-loopback>`, o proxy do T7 não vê esses destinos.
- **O WebRTC usa, por padrão, todas as interfaces de rede,** fora do proxy.
- **Contenção completa da rede** exigiria isolamento do sistema operacional, que não está decidido.
- A versão do navegador muda sem nós e o CDP acompanha; a última release do `chromiumoxide` é de 2026-02-25. ~~Compatibilidade não testada.~~ Testada em parte na fatia 5a, com o Chrome 158.
- A detecção não cobre Flatpak nem instalações fora dos caminhos da lista. O Chromium do Ubuntu é snap, e **hipótese** (de memória): o snap tem `/tmp` próprio, e o perfil pode falhar ou sobrar onde o herald não apaga.
- **CDP por TCP em `127.0.0.1`, sem autenticação** (`--remote-debugging-port=0`; o `chromiumoxide` 0.9.1 não tem pipe). Outro **usuário** da mesma máquina que ache a porta controla o navegador que roda como a vítima. A ADR 0004 pede canal não exposto a outros processos e dá "loopback efêmero" como exemplo; a porta efêmera é alcançável por outro usuário (na fatia 5a, o usuário `nobody` leu o endereço de controle). A ADR 0005 só deixa fora do modelo o malware do mesmo usuário. **Decidido pelo dono em 2026-12-27: usar a porta local e aceitar o risco**, porque o herald hoje é para o uso dele. **Rever antes de distribuir o app** ou de usá-lo em máquina com outros usuários. Exigir pipe foi descartado por agora: nem o `chromiumoxide` nem o `headless_chrome` 1.0.22 têm, e seria escrever o transporte CDP.
- **Os padrões do `chromiumoxide` são permissivos:** desliga o bloqueio de popup e não nega downloads, e o T7 manda negar os dois.
- `SIGKILL` no herald pode deixar também o navegador vivo, com a porta CDP aberta.
- O runner `ubuntu-24.04` traz Google Chrome e Chromium 158 (readme da imagem). ~~O sandbox nele não foi medido.~~ Medido: ver abaixo.

## Medido em 2026-12-27 (fatia 5a)
Chrome 158 num runner `ubuntu-24.04`, headless; relatório em `../medicoes/2026-12-27-captura/`. A decisão desta ADR não muda: o Chrome do sistema abre com sandbox, e nenhuma condição de reabertura ocorreu.

- **Confirmado:** `<-loopback>` leva ao proxy os destinos medidos; o `chromiumoxide` aceita certificado inválido por padrão e `respect_https_errors()` corrige; políticas de proxy e PAC vencem o `--proxy-server`; a linha por CDP mostra o que um lançador acrescenta; outro usuário alcança a porta CDP; `SIGKILL` deixa o navegador vivo.
- **A flag do WebRTC não basta:** a política `WebRtcIPHandling: default` a anula, e o teste positivo do proxy não enxerga isso.
- **Novo para o desenho:** o navegador obedece a `SSLKEYLOGFILE` (medido) e o `chromiumoxide` não limpa o ambiente herdado (lido); a 2ª captura `full_page` perde o viewport.
- **Não medido:** snap, extensão forçada, política pela nuvem, outras distros, o PC do dono.

**Fontes externas**, lidas em 2026-12-27 e não executadas: código do `chromiumoxide` 0.9.1 e do `chromiumoxide_fetcher` 0.9.1; `headless_chrome` 1.0.22 (`src/browser/process.rs`); fontes e políticas do Chromium na `main` (não na tag 158), entre elas `ProxySettings.yaml`, `ProxyMode.yaml` e `net/docs/proxy.md`; lançadores de Arch, AUR e Debian; README e JSON do [Chrome for Testing](https://github.com/GoogleChromeLabs/chrome-for-testing); [restrições AppArmor do Chromium](https://chromium.googlesource.com/chromium/src/+/main/docs/security/apparmor-userns-restrictions.md); [readme da imagem do runner](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md). Os tamanhos são a medição da ADR 0004.

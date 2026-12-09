# herald: Pendências

Decisões em aberto. Marque como resolvida citando o ADR.

## Em aberto

| ID | Pendência | Observação |
|---|---|---|
| P-02 | Nome definitivo | `herald` é nome de trabalho, escolhido pelo dono em 2026-12-08. **Não conferido:** marca (USPTO/TSDR, TMview, INPI, classes de Nice 9 e 42), pacotes (npm, PyPI, crates.io) e outros projetos com o mesmo nome. A VM só alcança resumo de agregador, então a consulta nos buscadores oficiais é do dono. |
| P-03 | Provedores de LLM e de imagem | Passo 0 de `padrao/dependencias-novas.md`: procurar pronto antes de criar (SDKs oficiais, camadas de provedor como LiteLLM, API compatível com OpenAI), com 3 alternativas, licença, atividade e encaixe. A abstração `LLMProvider`/`ImageProvider` do PRD só se justifica com 2 implementações reais. |
| P-05 | Corte do MVP em PRs | O PRD lista 13 funcionalidades e 5 fases. Propor a primeira fatia testável (importar pasta local + varredura com exclusões + perfil do produto) e o critério de pronto dela. **Pela ADR 0004, o primeiro item da fatia é o spike de captura** (`chromiumoxide`: URL local, viewport e `full_page`, no CI), porque a biblioteca de CDP é a peça menos validada da stack. **O spike só começa depois de o P-08 decidir o mecanismo da checagem de IP da captura (ADR 0005, T7) e de o `security-auditor` ler o plano dele.** A fatia precisa fixar a **lista exata de permissão** do que vai ao provedor e os **tetos numéricos** (arquivo, total, profundidade, nome), e trazer os contratos de teste da ADR 0005 (seção "Consequências"). |
| P-06 | Licença de dependências e de conteúdo gerado | MIT no repo. Conferir termos de uso dos provedores de imagem para uso comercial do material gerado antes de prometer isso na documentação. |
| P-07 | De onde vem o Chromium da captura | Aberta pela ADR 0004. Opções: o Chrome do sistema, um baixado na primeira execução ou um empacotado. Pesa no instalador (o Chromium do Playwright mediu 414 MB, o headless shell 282 MB) e no que acontece sem navegador instalado. Não medido com CDP. **Cada opção diz quem garante a integridade e como o app se atualiza:** Chrome do sistema = gerenciador de pacotes do usuário; baixado ou empacotado = hash fixado no repositório e recusa se divergir (o `chromiumoxide` tem a feature opcional `fetcher`; não li se ele verifica algo além de TLS). "Um binário só" deixa de valer se a escolha for empacotar. Resolve com ADR, junto do spike da P-05. |
| P-08 | Mecanismos e leituras que a ADR 0005 deixou pendentes | **Mecanismos a escolher (ADR 0005):** (1) checagem de IP da captura no IP resolvido, com proxy local (T7), **condição do spike**; (2) teto de tamanho do clone (T4); (3) entrega do token do GitHub por `GIT_ASKPASS` ou `GIT_CONFIG_*` com escopo de host (T4); (4) abertura de arquivo sem seguir link, `openat` ou `cap-std` (T5); (5) versão mínima do `git` e checagem de `git --version`; (6) persistência e export (T13). **Leituras e medições:** (a) erro exato do `keyring` 4.x sem Secret Service e se é distinguível de erro real, na fonte da versão do lock; (b) clone `https` real e redirecionamento com `GIT_ALLOW_PROTOCOL=https`; (c) `.lfsconfig` hostil com `git-lfs` real; (d) `chromiumoxide`: interceptação de rede, pipe de CDP, alvos novos e downloads; (e) CVEs de `git` de memória do auditor, a conferir nos avisos oficiais; (f) Windows e macOS. Cada um vira teste ou leitura na fatia que o usa. |

## Resolvidas

| ID | Resolução |
|---|---|
| P-01 | Stack: Tauri 2 com backend em Rust, React + TypeScript + Tailwind e SQLite. ADR 0004 (2026-12-08). Decisão do dono, contra a recomendação da IA (sidecar Python); a medição do sidecar está na ADR. |
| P-04 | **Modelo** de ameaças da importação e da captura. ADR 0005 (2026-12-09): treze ameaças com controle e contratos de teste; `git` por processo em ambiente isolado, lista de permissão para o que vai ao provedor, falhar fechado sem Secret Service, nenhum `git` em pasta local. **Os mecanismos ainda pendentes e as hipóteses estão no P-08**; este item resolve o modelo, não a implementação. |

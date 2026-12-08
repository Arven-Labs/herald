# herald: Pendências

Decisões em aberto. Marque como resolvida citando o ADR.

## Em aberto

| ID | Pendência | Observação |
|---|---|---|
| P-02 | Nome definitivo | `herald` é nome de trabalho, escolhido pelo dono em 2026-12-08. **Não conferido:** marca (USPTO/TSDR, TMview, INPI, classes de Nice 9 e 42), pacotes (npm, PyPI, crates.io) e outros projetos com o mesmo nome. A VM só alcança resumo de agregador, então a consulta nos buscadores oficiais é do dono. |
| P-03 | Provedores de LLM e de imagem | Passo 0 de `padrao/dependencias-novas.md`: procurar pronto antes de criar (SDKs oficiais, camadas de provedor como LiteLLM, API compatível com OpenAI), com 3 alternativas, licença, atividade e encaixe. A abstração `LLMProvider`/`ImageProvider` do PRD só se justifica com 2 implementações reais. |
| P-04 | Modelo de ameaças da importação | Repositório é entrada não confiável (injeção de prompt em README e código), exclusão de segredos (`.env`, chaves) antes de qualquer envio a provedor externo, clone de GitHub sem executar nada, chave de API no keyring e fora de prompt e de log. Toca AGENTS.md §4: `security-auditor` antes de qualquer código dessa área. |
| P-05 | Corte do MVP em PRs | O PRD lista 13 funcionalidades e 5 fases. Propor a primeira fatia testável (importar pasta local + varredura com exclusões + perfil do produto) e o critério de pronto dela. **Pela ADR 0004, o primeiro item da fatia é o spike de captura** (`chromiumoxide`: URL local, viewport e `full_page`, no CI), porque a biblioteca de CDP é a peça menos validada da stack. |
| P-06 | Licença de dependências e de conteúdo gerado | MIT no repo. Conferir termos de uso dos provedores de imagem para uso comercial do material gerado antes de prometer isso na documentação. |
| P-07 | De onde vem o Chromium da captura | Aberta pela ADR 0004. Opções: o Chrome do sistema, um baixado na primeira execução ou um empacotado. Pesa no instalador (o Chromium do Playwright mediu 414 MB, o headless shell 282 MB) e no que acontece sem navegador instalado. Não medido com CDP. Resolve com ADR, junto do spike da P-05. |

## Resolvidas

| ID | Resolução |
|---|---|
| P-01 | Stack: Tauri 2 com backend em Rust, React + TypeScript + Tailwind e SQLite. ADR 0004 (2026-12-08). Decisão do dono, contra a recomendação da IA (sidecar Python); a medição do sidecar está na ADR. |

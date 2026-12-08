# herald: Pendências

Decisões em aberto. Marque como resolvida citando o ADR.

## Em aberto

| ID | Pendência | Observação |
|---|---|---|
| P-01 | Stack do app desktop | O PRD (§7.1) recomenda Tauri + React + Python + SQLite + Playwright. **Opções a comparar:** (a) Tauri com sidecar Python; (b) Tauri com backend em Rust; (c) Electron com Node. **Critérios:** empacotamento (o sidecar Python vira executável congelado por plataforma e o Playwright precisa de navegador junto: custo não medido), IPC (comandos do Tauri ou HTTP local), chaves no keyring do sistema (PRD §8.2), peso, reuso futuro em SaaS (PRD §7.5). Nada decidido; resolve com ADR. |
| P-02 | Nome definitivo | `herald` é nome de trabalho, escolhido pelo dono em 2026-12-08. **Não conferido:** marca (USPTO/TSDR, TMview, INPI, classes de Nice 9 e 42), pacotes (npm, PyPI, crates.io) e outros projetos com o mesmo nome. A VM só alcança resumo de agregador, então a consulta nos buscadores oficiais é do dono. |
| P-03 | Provedores de LLM e de imagem | Passo 0 de `padrao/dependencias-novas.md`: procurar pronto antes de criar (SDKs oficiais, camadas de provedor como LiteLLM, API compatível com OpenAI), com 3 alternativas, licença, atividade e encaixe. A abstração `LLMProvider`/`ImageProvider` do PRD só se justifica com 2 implementações reais. |
| P-04 | Modelo de ameaças da importação | Repositório é entrada não confiável (injeção de prompt em README e código), exclusão de segredos (`.env`, chaves) antes de qualquer envio a provedor externo, clone de GitHub sem executar nada, chave de API no keyring e fora de prompt e de log. Toca AGENTS.md §4: `security-auditor` antes de qualquer código dessa área. |
| P-05 | Corte do MVP em PRs | O PRD lista 13 funcionalidades e 5 fases. Propor a primeira fatia testável (importar pasta local + varredura com exclusões + perfil do produto) e o critério de pronto dela. |
| P-06 | Licença de dependências e de conteúdo gerado | MIT no repo. Conferir termos de uso dos provedores de imagem para uso comercial do material gerado antes de prometer isso na documentação. |

## Resolvidas

Nenhuma.

# 0004: Stack do app desktop: Tauri com backend em Rust

**Data:** 2026-12-08

## Contexto
O PRD (`SPEC.md` §7.1) recomenda Tauri + React/TypeScript + Tailwind + Python + SQLite + Playwright e permite ajustes. A ADR 0003 deixou a stack em aberto (P-01) porque o custo de empacotar um sidecar Python com o Playwright não estava medido.

## Decisão
**Tauri 2 com backend em Rust.** Frontend React + TypeScript + Tailwind, como no PRD. Banco SQLite. A captura de tela (PRD §5.3) fala com um Chromium por CDP, sem Python no app.

Decisão do dono, em 2026-12-08, **contra a recomendação da IA** (a recomendada era a opção (a), Tauri + sidecar Python, confiança média). Os motivos do dono não foram ditados além da escolha; o que esta ADR registra são os fatos que cada lado tinha.

Regras que a decisão traz:
- A lógica de negócio (varredura, perfil, provedores, ativos, persistência) mora num crate separado do `src-tauri`, que só faz a ponte com a janela. É o que mantém o PRD §7.5 (reuso numa web futura) possível; não é promessa de que o reuso será barato.
- A captura de tela fica atrás de uma fronteira nossa (função ou trait pequena), porque a biblioteca de CDP é a peça menos validada da escolha.
- Chaves de API no keyring do sistema (PRD §8.2), com o crate `keyring` (anchor usa `^4`; ver "Dependências").

## Alternativas
- **(a) Tauri + sidecar Python (PRD).** Descartada pelo dono. Custo **medido** (VM Arch, 2026-12-08): sidecar PyInstaller `onefile` com Playwright sem navegador = 67.673.312 bytes (~65 MB), build 23,8 s, processo inteiro 1,02 a 1,09 s por execução (0,31 a 0,37 s é a captura; o resto é partida do `onefile`). Vantagens que ficam de fora: Playwright com API de primeira classe e núcleo Python reaproveitável como servidor web. Riscos vistos na busca, não medidos: sidecar não substituído na reinstalação com NSIS ([tauri#15134](https://github.com/tauri-apps/tauri/issues/15134)) e processo órfão.
- **(c) Electron + Node.** Descartada: sem experiência prévia no workspace e mais pesado; não medido.

## Critérios

| Critério | (b) Tauri + Rust | Como sei |
|---|---|---|
| Navegador para a captura | Mesmo custo de (a): Chromium de 414 MB, ou headless shell de 282 MB (o Playwright baixou os dois). O de (b) com `chromiumoxide` não foi medido. | Medido só com Playwright; para CDP é **hipótese** |
| Captura full-page, viewport, URL local | `chromiumoxide` expõe screenshot com `full_page` | Lido em resumo (docs.rs), **não rodado** |
| Empacotamento | Um binário, sem PyInstaller | Hipótese (nenhum build Tauri medido) |
| Segredos | `keyring` nativo | anchor usa `^4`; não li o código |
| Provedores de IA e imagem | HTTP com cliente próprio (APIs compatíveis com OpenAI); sem SDK oficial garantido | **Hipótese**, depende da P-03 |
| Reuso em web (PRD §7.5) | Crate separado do `src-tauri` | Regra de desenho, não medida |
| Experiência no workspace | anchor e truthid já usam Tauri 2 + `keyring` | `docs/pesquisa/dependencias/truthid.md` |

## Dependências (passo 0 de `padrao/dependencias-novas.md`)
Dados do crates.io e do GitHub lidos em 2026-12-08. Licença, atividade e uso da biblioteca de CDP:

| Crate | Versão | Última release | Licença | Donos | Observação |
|---|---|---|---|---|---|
| `chromiumoxide` | 0.9.1 | 2026-02-25 (~9 meses) | MIT OR Apache-2.0 | 2 | async, 6,6 M downloads (2,7 M recentes), repo ativo até 2026-04-03, 68 issues abertas |
| `headless_chrome` | 1.0.22 | 2026-06-11 | MIT | 3 | síncrono; alternativa se a primeira falhar |
| `keyring` | 4.2.0 | 2026-08-29 | MIT OR Apache-2.0 | 2 | já usado no anchor |

Veredito provisório para `chromiumoxide`: **adotar com ressalva** (confiança **baixa**). Release de 9 meses e nenhum teste nosso. `cargo audit` e `cargo tree` ainda não foram rodados. A adoção de fato só vale depois do spike abaixo e de aprovação própria (dependência nova, AGENTS.md §3 E).

## Consequências
- Não há sidecar nem PyInstaller; o app é um binário Tauri mais um Chromium.
- **De onde vem o Chromium é decisão aberta** (nova pendência): o do sistema (Chrome instalado), um baixado na primeira execução ou um empacotado. O Playwright não serve de referência aqui, porque ele gerencia o próprio navegador.
- A medição acima fica como o preço de voltar para (a). Não foi medido: instalador Tauri, Windows, macOS, `onedir`.
- O primeiro item da primeira fatia do MVP (P-05) é um **spike de captura** com `chromiumoxide`: URL local, viewport, `full_page`, em Linux, no CI. Critério de saída: captura funciona e o ADR vira definitivo; se não funcionar, tenta `headless_chrome`, e depois reabre esta decisão.
- Fora de escopo desta ADR: provedores (P-03), modelo de ameaças (P-04), corte do MVP (P-05), banco de dados e biblioteca SQLite.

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
- Chaves de API no keyring do sistema (PRD §8.2). A decisão original citava o crate `keyring` (anchor usa `^4`); a fatia 4b mudou para `keyring-core` + `zbus-secret-service-keyring-store` (ADR 0009, P-08(a)).

## Alternativas
- **(a) Tauri + sidecar Python (PRD).** Descartada pelo dono. Custo **medido** (VM Arch, 2026-12-08): sidecar PyInstaller `onefile` com Playwright sem navegador = 67.673.312 bytes (~65 MB), build 23,8 s, processo inteiro 1,02 a 1,09 s por execução, com a captura de uma página `data:` local em 0,31 a 0,37 s; a causa do resto (descompactar o `onefile`, subir o driver do Playwright, importar Python) **não foi medida**. Só Linux, uma máquina. Vantagens que ficam de fora: Playwright com API de primeira classe e núcleo Python reaproveitável como servidor web. Riscos vistos na busca, não medidos: sidecar não substituído na reinstalação com NSIS ([tauri#15134](https://github.com/tauri-apps/tauri/issues/15134)) e processo órfão.
- **(c) Electron + Node.** Descartada: sem experiência prévia no workspace e mais pesado; não medido.

## Critérios

| Critério | (b) Tauri + Rust | Como sei |
|---|---|---|
| Navegador para a captura | Mesmo custo de (a): Chromium de 414 MB, ou headless shell de 282 MB (o Playwright baixou os dois). O de (b) com `chromiumoxide` não foi medido. | Medido só com Playwright; para CDP é **hipótese** |
| Captura full-page, viewport, URL local | `chromiumoxide` expõe screenshot com `full_page` | Lido em resumo (docs.rs), **não rodado** |
| Empacotamento | Um binário, sem PyInstaller | Hipótese (nenhum build Tauri medido) |
| Segredos | Secret Service por D-Bus: `keyring-core` 1.1.0 + `zbus-secret-service-keyring-store` 2.0.0 (ADR 0009; a decisão original citava o crate `keyring` 4.2.0). **Sem daemon a abertura falha fechada**; a chave fica por sessão. Não isola por aplicativo: protege disco roubado, não malware local. | Manifesto do `keyring` 4.2.0 lido no crates.io em 2026-12-08; fontes do `keyring-core`/store lidas em 2026-12-24; sem D-Bus real no CI (P-16) |
| Provedores de IA e imagem | HTTP com cliente próprio (APIs compatíveis com OpenAI); sem SDK oficial garantido | **Hipótese**, depende da P-03 |
| Reuso em web (PRD §7.5) | Crate separado do `src-tauri` | Regra de desenho, não medida |
| Experiência no workspace | anchor e truthid (outros projetos da Arven Labs) já usam Tauri 2 + `keyring` | Pesquisa de dependências do workspace privado, 2026-12 |

## Dependências (passo 0 de `padrao/dependencias-novas.md`)
Dados do crates.io e do GitHub lidos em 2026-12-08. Licença, atividade e uso da biblioteca de CDP:

| Crate | Versão | Última release | Licença | Donos | Observação |
|---|---|---|---|---|---|
| `chromiumoxide` | 0.9.1 | 2026-02-25 (~9 meses) | MIT OR Apache-2.0 | 2 | async, 6,6 M downloads (2,7 M recentes), 3 releases entre 2025-11 e 2026-02 e nada depois, último push em 2026-04-03 (~8 meses), 68 issues abertas. Acompanha o protocolo CDP do Chrome, que muda a cada versão |
| `headless_chrome` | 1.0.22 | 2026-06-11 | MIT | 3 | síncrono; alternativa se a primeira falhar |
| `keyring` (original; substituído na fatia 4b por `keyring-core` + store, ADR 0009) | 4.2.0 | 2026-08-29 | MIT OR Apache-2.0 | 2 | já usado no anchor |

Veredito provisório para `chromiumoxide`: **adotar com ressalva** (confiança **baixa**). Release de 9 meses e nenhum teste nosso. `cargo audit` e `cargo tree` ainda não foram rodados. A adoção de fato só vale depois do spike abaixo e de aprovação própria (dependência nova, AGENTS.md §3 E).

**Adotado (fatia 5c-1, 2026-12-27):** `chromiumoxide` 0.9.1 sem a feature `fetcher`, com o spike feito na fatia 5a e a dependência aprovada no plano. Entraram 42 crates no lock, sem advisory no `cargo audit` e sem download de navegador.

## Consequências
- Não há sidecar nem PyInstaller; o app é um binário Tauri mais um Chromium. **Isso não reduz a superfície de segurança da captura:** continua havendo um Chromium em processo filho, além do webview do Tauri.
- **Riscos da captura por CDP, abertos** (a SPEC §5.3 manda navegar numa URL do usuário, e §8 trata o repositório como não confiável). Entram no P-04 e precisam de decisão **antes do spike**: lista de esquemas permitidos (só `http` e `https`; barrar `file:`, `chrome:`, `view-source:`, `javascript:`); política para IP privado, loopback e link-local, com exceção só quando o usuário configurar "app local" (§8.5); checagem de cada redirecionamento e subrequisição; perfil de navegador descartável, sem cookies nem credenciais; captura nunca enviada a provedor sem confirmação; sandbox do Chromium ligado em produção (o CI que precisar desligá-lo é exceção documentada, não herdada); canal de CDP não exposto a outros processos (pipe ou loopback efêmero). Não li o `chromiumoxide`, então o que ele faz por padrão é desconhecido. **(Canal de CDP decidido na ADR 0011, 2026-12-27: porta local em loopback, com o risco aceito.)**
- **Webview do Tauri:** CSP e capabilities mínimas, e nenhum comando devolve segredo ao frontend, porque README, nomes de arquivo e texto gerado por IA são conteúdo não confiável. Também entra no P-04.
- **De onde vem o Chromium é decisão aberta** (nova pendência): o do sistema (Chrome instalado), um baixado na primeira execução ou um empacotado. O Playwright não serve de referência aqui, porque ele gerencia o próprio navegador. **(Decidido na ADR 0011, 2026-12-27: o do sistema.)**
- A medição acima fica como o preço de voltar para (a). Não foi medido: instalador Tauri, Windows, macOS, `onedir`.
- **(Atualizado pela ADR 0006: o spike é a fatia 5, não a primeira.)** O primeiro item da primeira fatia do MVP (P-05) era um **spike de captura** com `chromiumoxide`: URL local, viewport, `full_page`, em Linux, no CI. **Só começa depois de o P-04 cobrir a captura e de o `security-auditor` ler o plano do spike** (AGENTS.md §4); código de spike encerra a "Fase 0 só docs" (ADR 0003), e quem decide isso é o dono. Critério de saída: captura funciona e o ADR vira definitivo; se não funcionar, tenta `headless_chrome`, e depois reabre esta decisão.
- Fora de escopo desta ADR: provedores (P-03), modelo de ameaças (P-04), corte do MVP (P-05), banco de dados e biblioteca SQLite.

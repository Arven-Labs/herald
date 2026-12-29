# herald: Visão geral

## O que é
Aplicativo desktop que transforma um repositório de software em um pacote de marketing: perfil do produto, textos, capturas de tela reais e criativos promocionais, gerados com provedores de IA intercambiáveis e revisados pelo usuário antes de exportar. Uso inicial pessoal; SaaS/PRO é só direção futura. Detalhes no `SPEC.md` (PRD em inglês, nome de trabalho "AI Marketing Studio").

## Princípios (do PRD, seção 1.3)
Simplicidade, funcional antes de ambicioso, aprovação humana, independência de provedor, local-first, extensível, custo transparente e autenticidade (nunca inventar capacidade, métrica, depoimento ou captura de tela).

## Stack
Tauri 2 com backend em Rust, React + TypeScript + Tailwind e SQLite (ADR 0004). Sem Python no app; a captura de tela fala com um Chromium por CDP, com `chromiumoxide`. A lógica de negócio fica num crate separado do `src-tauri`. O navegador é o Chrome ou Chromium instalado no sistema (ADR 0011).

## Status
Fase 0 acabou: a **fatia 1 está completa** (ADR 0006): o núcleo `herald-core` (varredura sem seguir link, lista de permissão, `.gitignore`, escape da saída, texto das listagens) e a CLI `herald scan <pasta>`, com CI Rust (`rust`: fmt, clippy, testes; `audit`) e o `guard`. A **fatia 2a** (Sessão 9) trouxe a casca Tauri em `src-tauri/` (fora do workspace, workflow `desktop`, CSP e capabilities, tela mínima sem npm) e a **2b** (Sessão 10, PR #77) migrou a tela para React, TS e Tailwind em `app/`, com vitest (ADR 0007, "Atualização da 2b"); a janela real e a CSP de produção seguem não verificadas. A **fatia 3** (Sessões 12 e 14, ADRs 0008) trouxe o registro em SQLite (`herald-store`) e a casca que importa, abre e remove projetos. A **fatia 4** foi quebrada em 4a (conteúdo revalidado e varredura de segredo por conteúdo, Sessão 15, PR #149), 4b (cliente OpenAI-compatível e chaveiro, Sessão 16, ADR 0009), **4c** (backend do perfil do produto, persistência e confirmação do 1º envio, Sessão 17, ADR 0010; `herald-analysis` + esquema v2 do store + comandos, sem tela) e 4d (tela do perfil): a **4d-1** (Sessão 18, PR #228) configura provedor e chave, mostra a prévia, envia com o destino conferido no Rust e exibe o perfil; a **4d-2** (Sessão 19, PR #256) edita e salva o perfil, recusando quando o salvo mudou; a **4d-3** (Sessão 20, PR #289) regenera uma seção como proposta a aceitar. Da captura (fatia 5) há a medição do navegador (5a, Sessão 22) e o proxy local que decide os destinos (5b, Sessão 23, crate `herald-capture`, ADR 0012) e o comando `herald capture <url> <saida.png> [--app-local]` (5c-1, Sessão 24), que grava um print 1280x800 pelo proxy; a 5c-2 (Sessão 25) trouxe tela, página inteira, permissões e janela nova. Da **fatia 6** há os textos de marketing no app, a partir do perfil (6a, Sessão 26, ADR 0013), sem guardar, e o export deles para uma pasta (6b, Sessão 27, ADR 0014), com o perfil do produto a pedido (Sessão 29, #485). A captura está no app desde a 5c-3 (Sessão 32, comando `capture_page` e tela; ADR 0012), sem preview nem `screenshots/` no pacote; faltam clone do GitHub, imagem e o resto do pacote do SPEC §5.7. O ruleset `protect-main` exige `guard`, `rust`, `audit`, `desktop`, `desktop-audit` e `desktop-window` (`rust` e `audit` desde 2026-12-12; `desktop` e `desktop-audit` também em 2026-12-12, depois do merge do #64; `desktop-window` desde 2026-12-13, Sessão 13; decisão do dono, §4).

## Estrutura do repo
```
herald/
├── LICENSE            MIT
├── README.md
├── .github/           template de PR, SECURITY.md, workflow do guard
└── project/           INDEX, OVERVIEW, SPEC, PENDING, SESSIONS e adr/
```

## Projetos relacionados
Nenhuma dependência de outros projetos da Arven Labs. O PRD não prevê integração com eles.

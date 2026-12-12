# herald: Visão geral

## O que é
Aplicativo desktop que transforma um repositório de software em um pacote de marketing: perfil do produto, textos, capturas de tela reais e criativos promocionais, gerados com provedores de IA intercambiáveis e revisados pelo usuário antes de exportar. Uso inicial pessoal; SaaS/PRO é só direção futura. Detalhes no `SPEC.md` (PRD em inglês, nome de trabalho "AI Marketing Studio").

## Princípios (do PRD, seção 1.3)
Simplicidade, funcional antes de ambicioso, aprovação humana, independência de provedor, local-first, extensível, custo transparente e autenticidade (nunca inventar capacidade, métrica, depoimento ou captura de tela).

## Stack
Tauri 2 com backend em Rust, React + TypeScript + Tailwind e SQLite (ADR 0004). Sem Python no app; a captura de tela fala com um Chromium por CDP, com `chromiumoxide` (adoção ainda provisória, depende do spike). A lógica de negócio fica num crate separado do `src-tauri`. De onde vem o Chromium é a P-07.

## Status
Fase 0 acabou: a **fatia 1 está completa** (ADR 0006): o núcleo `herald-core` (varredura sem seguir link, lista de permissão, `.gitignore`, escape da saída, texto das listagens) e a CLI `herald scan <pasta>`, com CI Rust (`rust`: fmt, clippy, testes; `audit`) e o `guard`. A **fatia 2a** (Sessão 9) trouxe a casca Tauri em `src-tauri/` (fora do workspace, workflow `desktop`, CSP e capabilities, tela mínima sem npm) e a **2b** (Sessão 10, PR #77) migrou a tela para React, TS e Tailwind em `app/`, com vitest (ADR 0007, "Atualização da 2b"); a janela real e a CSP de produção seguem não verificadas. Sem LLM, banco, rede nem `git` ainda. O ruleset `protect-main` exige `guard`, `rust`, `audit`, `desktop` e `desktop-audit` (`rust` e `audit` desde 2026-12-12; `desktop` e `desktop-audit` também em 2026-12-12, depois do merge do #64; decisão do dono, §4).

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

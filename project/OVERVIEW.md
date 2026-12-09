# herald: Visão geral

## O que é
Aplicativo desktop que transforma um repositório de software em um pacote de marketing: perfil do produto, textos, capturas de tela reais e criativos promocionais, gerados com provedores de IA intercambiáveis e revisados pelo usuário antes de exportar. Uso inicial pessoal; SaaS/PRO é só direção futura. Detalhes no `SPEC.md` (PRD em inglês, nome de trabalho "AI Marketing Studio").

## Princípios (do PRD, seção 1.3)
Simplicidade, funcional antes de ambicioso, aprovação humana, independência de provedor, local-first, extensível, custo transparente e autenticidade (nunca inventar capacidade, métrica, depoimento ou captura de tela).

## Stack
Tauri 2 com backend em Rust, React + TypeScript + Tailwind e SQLite (ADR 0004). Sem Python no app; a captura de tela fala com um Chromium por CDP, com `chromiumoxide` (adoção ainda provisória, depende do spike). A lógica de negócio fica num crate separado do `src-tauri`. De onde vem o Chromium é a P-07.

## Status
Fase 0, só documentos (ADR 0003). Sem código, sem CI de testes. Só o job `guard` (arquivos privados rastreados).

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

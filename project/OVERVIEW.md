# herald: Visão geral

## O que é
Aplicativo desktop que transforma um repositório de software em um pacote de marketing: perfil do produto, textos, capturas de tela reais e criativos promocionais, gerados com provedores de IA intercambiáveis e revisados pelo usuário antes de exportar. Uso inicial pessoal; SaaS/PRO é só direção futura. Detalhes no `SPEC.md` (PRD em inglês, nome de trabalho "AI Marketing Studio").

## Princípios (do PRD, seção 1.3)
Simplicidade, funcional antes de ambicioso, aprovação humana, independência de provedor, local-first, extensível, custo transparente e autenticidade (nunca inventar capacidade, métrica, depoimento ou captura de tela).

## Stack
**Não decidida.** O PRD recomenda Tauri + React + TypeScript + Tailwind + Python + SQLite + Playwright, mas permite ajustes. A escolha é a P-01 do `PENDING.md`, a ser decidida na Fase 0 com ADR.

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

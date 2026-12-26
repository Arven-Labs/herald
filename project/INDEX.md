# herald: Estado do Projeto

> Última atualização: 2026-12-26 (Sessão 18: fatia 4d-1, tela do perfil, com o destino do envio conferido no Rust; PR #228, ADR 0010; janela real medida depois, #254)

## Como usar este arquivo

| Para saber sobre | Leia |
|---|---|
| Requisitos do produto (PRD, em inglês) | `SPEC.md` |
| Visão geral, stack e status | `OVERVIEW.md` |
| Decisões em aberto | `PENDING.md` |
| Decisões tomadas e seus motivos | `adr/` |
| Log de sessões de trabalho (mais recente no topo) | `SESSIONS.md` |

**Ao começar uma sessão:** use `/projeto herald` na raiz do workspace.
**Ao terminar uma sessão:** adicione a entrada no topo de `SESSIONS.md` e atualize `PENDING.md`.
**Ao tomar uma decisão não óbvia:** registre um ADR em `adr/` (pergunte antes de criar).
**Fluxo:** branch por tarefa, PR por intenção, `guard` verde antes de mesclar. Regras gerais em `AGENTS.md` do workspace.

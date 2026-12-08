# herald: Log de sessões

Mais recente no topo.

### 2026-12-08 — Sessão 1, projeto criado (Fase 0 só docs)

- **Sessão individual, plan mode.** O dono trouxe o PRD "AI Marketing Studio", que virou este projeto.
- **Decisões do dono:** repo `Arven-Labs/herald`, público, MIT; nome `herald` (escolhido entre sugestões); stack decidida na Fase 0 com ADR; "Fase 1" = criar o projeto e as decisões, sem código.
- **Feito:** `SPEC.md` (PRD com títulos numerados em Markdown e o nome do projeto na linha de status; conteúdo igual), `OVERVIEW`, `INDEX`, `PENDING` (P-01 a P-06), ADRs 0001 a 0003, `LICENSE`, `README`, `SECURITY.md`, template de PR e job `guard`.
- **Auditoria:** `security-auditor` leu os 13 arquivos antes de publicar: nenhum achado crítico, alto ou médio. Aplicado: `permissions: contents: read` no workflow do guard.
- **Publicado:** `Arven-Labs/herald`, público, MIT, commit inicial `a9f3012` direto na `main`; `guard` verde na `main`. Depois: ruleset `protect-main` (`29048889`), secret scanning, push protection, alertas do Dependabot, `delete_branch_on_merge` e private vulnerability reporting, tudo lido de volta pela API.
- **Não verificado:** disponibilidade do nome (marca, pacotes; no GitHub só `Arven-Labs/herald`), push direto na `main` para ver o bloqueio, push protection com segredo de verdade.
- **Fica:** resolver as pendências da Fase 0 (P-01 a P-06).

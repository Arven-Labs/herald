# 0003: Fase 0 só de documentos e ADRs

**Data:** 2026-12-08

## Contexto
O PRD (`SPEC.md`, seção 7.1) recomenda uma stack (Tauri, React, Python, SQLite, Playwright) e permite ajustes. Parte do custo dela não foi medida: empacotar um sidecar Python e o navegador do Playwright dentro de um app Tauri.

## Decisão
A Fase 0 não tem código. Entrega:
- Registro do projeto (`INDEX`, `OVERVIEW`, `PENDING`, `SESSIONS`) e ADRs 0001 a 0003.
- ADR de stack (P-01), com as opções comparadas por critério.
- Modelo de ameaças da importação (P-04).
- Levantamento de provedores e bibliotecas (P-03), com o passo 0 de `padrao/dependencias-novas.md`.
- Corte da primeira fatia do MVP (P-05).

**Critério de saída:** P-01, P-04 e P-05 resolvidas por ADR aprovado, e a primeira fatia descrita de forma testável.

## Alternativas descartadas
- Aceitar a stack do PRD e já criar o esqueleto: fixaria arquitetura sem medir o empacotamento do sidecar.
- Spike de código agora: útil, mas a stack ainda é hipótese; fica como etapa 0 do ADR de stack, se preciso.

## Consequências
- Nenhum risco de código inseguro nesta fase.
- Atraso até o primeiro código; aceito para não fixar arquitetura sem validar.

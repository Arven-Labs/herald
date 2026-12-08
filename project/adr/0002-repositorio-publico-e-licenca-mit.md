# 0002: Repositório público na Arven-Labs, licença MIT

**Data:** 2026-12-08

## Contexto
É preciso escolher dono, visibilidade e licença antes do primeiro commit. O PRD prevê uso pessoal agora e um possível SaaS/PRO depois, e não fixa licença.

## Decisão
- Repositório `Arven-Labs/herald`, **público**.
- Licença **MIT**, titular igual aos demais repos. Decisão do dono em 2026-12-08.

## Alternativas descartadas
- AGPL-3.0: protegeria a opção PRO/SaaS contra fork comercial como serviço; o dono preferiu a adoção livre.
- Repo privado: sem código nem segredo agora; o PRD (`SPEC.md`) é o único conteúdo.
- Conta pessoal em vez da organização: sem motivo.

## Consequências
- Público e MIT são praticamente irreversíveis para o que já foi publicado.
- A MIT não impede fork fechado nem um concorrente comercial sobre o mesmo código; aceito.
- Qualquer código que trate segredos, chaves de API ou repositórios de terceiros (AGENTS.md §4) exige revisão de segurança antes de existir.

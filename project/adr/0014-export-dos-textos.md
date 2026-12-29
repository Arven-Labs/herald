# 0014: Como os textos de marketing saem para uma pasta

**Data:** 2026-12-28

## Contexto
Os textos gerados pela IA (ADR 0013) sumiam ao fechar o app. O SPEC §5.7 pede um pacote numa pasta escolhida, que não dependa do app. É a segunda parte da fatia 6 da ADR 0006; imagens e prints continuam fora. Os textos vieram da IA, e a pasta escolhida pode ser a do próprio repositório importado.

## Decisão
- `herald_analysis::export_campaign(destino, info, pack)` cria `marketing/campaign-NNN/` com `copies/<grupo>.md` (grupo vazio não gera arquivo) e `campaign-info.json`, gravado por último. Nomes fixos; nada é sobrescrito nem apagado.
- ~~**Só textos e campanha** (dono): o perfil não vai.~~ Revisto: o perfil vai a pedido ("Atualização: o perfil no pacote"). Um `.md` por grupo (dono).
- **Cada texto num bloco de código** (dono), com a cerca maior que qualquer sequência de crases dele: o Markdown não interpreta link, imagem remota nem HTML (ADR 0005, T3).
- **Gravação por descritores** (dono), com `rustix`: cada pasta é aberta sem seguir link, relativa à anterior; arquivos com `O_CREAT | O_EXCL`. Pastas `0755`, arquivos `0644` (o `umask` restringe): o pacote é feito para ser compartilhado, diferente dos arquivos do app (`0600`, T13).
- `campaign-info.json`: idioma, estilo, `ai_generated: true` e o nome do produto. **O nome é omitido** (dono) se passar de 200 bytes, tiver caractere recusado nos textos ou parecer segredo; a tela não avisa.
- `export_marketing(product_name, language, style, pack, profile)` não lê o banco. A tela manda o nome, o idioma e o estilo **da geração**. O pacote é relido com os limites da resposta da IA **antes** do seletor, e a webview nunca manda caminho. O seletor tem título próprio.
- Um seletor por vez: o segundo pedido recebe um aviso (dono).
- A falha cita a pasta que ficou incompleta (dono) e continua visível mesmo que os textos tenham mudado; pedir textos novos a tira (dono). O sucesso só aparece ao lado dos textos exportados.
- Ver os textos na tela antes de exportar atende à confirmação da T13.
- **Diferenças para o SPEC §5.7:** sem `screenshots` e `creatives`.
- **Emenda à ADR 0010:** `herald-analysis` passa a depender de `rustix` e a gravar em disco. Reavaliar uma crate própria quando entrarem imagens e prints.

## Alternativas descartadas
- **Markdown cru:** pronto para colar, mas uma imagem remota posta pelo modelo carregaria no visualizador.
- **Escapar Markdown e HTML:** quem copiasse do arquivo levaria as barras e as entidades.
- **Biblioteca padrão** (`create_new`): mais simples, sem cobrir a troca de uma pasta por link durante a gravação.

## Limites conhecidos
- ~~**Exportar para `docs/` do repositório** faz o texto da IA voltar na análise seguinte, e uma afirmação inventada pode virar "confirmado".~~ Fechado no P-19 (1): ver "Atualização" abaixo. O que continua: texto renomeado, movido ou **colado** num README ou outro doc volta à análise.
- Trocar a pasta recém-criada por **outra pasta real** durante a gravação não é detectado, e a mensagem de falha mandaria apagar essa outra.
- As pastas não são sincronizadas: numa queda de energia, uma exportação dada como feita pode perder arquivos. Sem `campaign-info.json` a pasta está incompleta; com ele, não há garantia.
- O link continua legível dentro do bloco, e copiá-lo para outro lugar o ativa de novo.
- **Seletor aberto:** trocar de projeto perde a mensagem, inclusive a da pasta incompleta, e o seletor antigo ainda grava os textos do primeiro projeto. Se o portal nunca responder, só reiniciar o app libera a exportação. O aviso de "já há uma exportação" não sai sozinho.
- Cancelar, o seletor não abrir e escolher um local sem caminho no disco dão o mesmo silêncio.
- Uma falha que chega entre "Gerar textos" e "Enviar" fica ao lado dos textos novos.
- A falha manda escolher outra pasta, o que não resolve disco cheio.
- ~~O caminho na falha não é isolado (`bdi`): letras da direita para a esquerda podem reordenar a frase.~~ **Resolvido (Sessão 31, #536):** o caminho vai entre FSI (U+2068) e PDI (U+2069), o equivalente a `<bdi>` no texto puro; o caminho continua escapado (`\u{202e}`), então um controle bidi do próprio caminho não fecha o isolado.
- **Webview comprometida:** pode abrir o seletor com textos dela; a pessoa ainda escolhe a pasta. O Rust confere o formato, não a origem dos textos.
- O seletor nativo não é exercitado no CI. Nenhum visualizador de Markdown foi testado.

## Atualização (2026-12-28, P-19 (1)): o scan ignora o export
- O `herald-core` lista `…/marketing/campaign-NNN/copies/<um dos 9 nomes>.md` como `ignorado: caminho de export do herald` e **não abre o arquivo** (decisão do dono: pelo caminho, com o rótulo citado). A comparação **ignora caixa** (dono): num disco que não a diferencia, o export cai numa `Marketing/` que já exista.
- Descartado: podar a `campaign-NNN` inteira (esconde notas da pessoa); decidir pelo `campaign-info.json` (não reconhece o export interrompido, pois ele é gravado por último).
- Os 9 nomes existem em `herald-core` e em `herald-analysis`; um teste une os dois. Nomes só se acrescentam: os exports antigos ficam nos repositórios.
- **Limites:** um arquivo escrito à mão nesse caminho também é ignorado (aparece na listagem); um repo de terceiro pode usar o caminho para tirar arquivos da análise (só reduz o envio); `campaign-` com mais de 3 dígitos não é reconhecido; perfis já salvos não são revisados; disco sem diferença de caixa não foi medido.
- **Mudança de comportamento:** um **arquivo** exportado sem permissão de leitura deixa de tornar a varredura incompleta (uma pasta sem permissão continua tornando); os exports deixam de contar nos tetos de arquivos permitidos e de bytes (continuam contando em entradas e no trabalho do `.gitignore`); e um repo cujos únicos arquivos permitidos são exports passa a não ter o que analisar.
- `campaign-000` também é reconhecido, embora o export comece em 001.

## Atualização (2026-12-28, PR #485): o perfil no pacote
- **A pedido** (dono): caixa desmarcada, `Incluir o perfil do produto (inclui suposições)`. Vai o perfil inteiro **da geração dos textos**, com o `basis` de cada afirmação, em `profile/product-profile.json`, gravado antes do `campaign-info.json`. Textos novos voltam com a caixa desmarcada.
- **Segredo no perfil: nada é gravado** (dono), com um texto fixo que manda desmarcar a caixa. `ShareableProfile` só existe depois da varredura de todas as strings, no texto cru e no texto sem invisíveis e controles (as quebras de linha e os tabs ficam). Essa recusa some quando os textos ou o perfil mudam, ou quando a caixa é desmarcada (Sessão 30, #531).
- Os controles, os caracteres da tabela `is_invisible`, U+2028, U+2029 e U+FFF9 a U+FFFB são gravados como escape JSON; o JSON relido é igual. Emojis compostos aparecem com `\u200d` e `\ufe0f` no arquivo.
- A webview manda o perfil (`null` = sem perfil; a chave ausente é erro), relido no Rust antes do seletor. Ler o perfil salvo pelo `id` foi descartado: uma webview comprometida já grava perfil com `save_profile`.
- O `.json` fica fora da lista de permissão do scan, então não volta à análise.
- **Limites:**
  - A pasta é para compartilhar (`0644`) e pode ir a um commit público; o perfil leva estratégia e suposições.
  - A varredura é heurística e olha uma string por vez: passam `glpat-`, `npm_`, senha curta (P-15) e um segredo dividido entre duas strings ou entre duas linhas.
  - Outros caracteres de formato (por exemplo U+070F) saem crus e escondem um token da varredura.
  - **Os `.md` não são varridos no export** (dono).
  - Com o seletor aberto, editar o perfil, desmarcar a caixa ou trocar de projeto ainda grava o que foi enviado no clique.
  - ~~Desmarcar a caixa não tira a recusa da tela; ela sai na próxima exportação, em "Gerar textos" ou quando os textos ou o perfil mudam.~~ **Resolvido (Sessão 30, #531):** desmarcar a caixa tira a recusa da tela; a recusa que chega depois de desmarcar com o seletor aberto também não aparece; a falha de gravação continua visível.
  - Webview comprometida pode mandar outro perfil; a pessoa ainda escolhe a pasta.
  - O repasse do perfil em `lib.rs` só é provado pela recusa: o seletor nativo e a caixa na janela real não são exercitados no CI.

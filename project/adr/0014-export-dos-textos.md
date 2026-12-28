# 0014: Como os textos de marketing saem para uma pasta

**Data:** 2026-12-28

## Contexto
Os textos gerados pela IA (ADR 0013) sumiam ao fechar o app. O SPEC §5.7 pede um pacote numa pasta escolhida, que não dependa do app. É a segunda parte da fatia 6 da ADR 0006; imagens e prints continuam fora. Os textos vieram da IA, e a pasta escolhida pode ser a do próprio repositório importado.

## Decisão
- `herald_analysis::export_campaign(destino, info, pack)` cria `marketing/campaign-NNN/` com `copies/<grupo>.md` (grupo vazio não gera arquivo) e `campaign-info.json`, gravado por último. Nomes fixos; nada é sobrescrito nem apagado.
- **Só textos e campanha** (dono): o perfil não vai. Um `.md` por grupo (dono).
- **Cada texto num bloco de código** (dono), com a cerca maior que qualquer sequência de crases dele: o Markdown não interpreta link, imagem remota nem HTML (ADR 0005, T3).
- **Gravação por descritores** (dono), com `rustix`: cada pasta é aberta sem seguir link, relativa à anterior; arquivos com `O_CREAT | O_EXCL`. Pastas `0755`, arquivos `0644` (o `umask` restringe): o pacote é feito para ser compartilhado, diferente dos arquivos do app (`0600`, T13).
- `campaign-info.json`: idioma, estilo, `ai_generated: true` e o nome do produto. **O nome é omitido** (dono) se passar de 200 bytes, tiver caractere recusado nos textos ou parecer segredo; a tela não avisa.
- `export_marketing(product_name, language, style, pack)` não lê o banco. A tela manda o nome, o idioma e o estilo **da geração**. O pacote é relido com os limites da resposta da IA **antes** do seletor, e a webview nunca manda caminho. O seletor tem título próprio.
- Um seletor por vez: o segundo pedido recebe um aviso (dono).
- A falha cita a pasta que ficou incompleta (dono) e continua visível mesmo que os textos tenham mudado; pedir textos novos a tira (dono). O sucesso só aparece ao lado dos textos exportados.
- Ver os textos na tela antes de exportar atende à confirmação da T13.
- **Diferenças para o SPEC §5.7:** sem `profile/`, `screenshots` e `creatives`.
- **Emenda à ADR 0010:** `herald-analysis` passa a depender de `rustix` e a gravar em disco. Reavaliar uma crate própria quando entrarem imagens e prints.

## Alternativas descartadas
- **Markdown cru:** pronto para colar, mas uma imagem remota posta pelo modelo carregaria no visualizador.
- **Escapar Markdown e HTML:** quem copiasse do arquivo levaria as barras e as entidades.
- **Biblioteca padrão** (`create_new`): mais simples, sem cobrir a troca de uma pasta por link durante a gravação.

## Limites conhecidos
- **Exportar para `docs/` do repositório** faz o texto da IA voltar na análise seguinte, e uma afirmação inventada pode virar "confirmado".
- Trocar a pasta recém-criada por **outra pasta real** durante a gravação não é detectado, e a mensagem de falha mandaria apagar essa outra.
- As pastas não são sincronizadas: numa queda de energia, uma exportação dada como feita pode perder arquivos. Sem `campaign-info.json` a pasta está incompleta; com ele, não há garantia.
- O link continua legível dentro do bloco, e copiá-lo para outro lugar o ativa de novo.
- **Seletor aberto:** trocar de projeto perde a mensagem, inclusive a da pasta incompleta, e o seletor antigo ainda grava os textos do primeiro projeto. Se o portal nunca responder, só reiniciar o app libera a exportação. O aviso de "já há uma exportação" não sai sozinho.
- Cancelar, o seletor não abrir e escolher um local sem caminho no disco dão o mesmo silêncio.
- Uma falha que chega entre "Gerar textos" e "Enviar" fica ao lado dos textos novos.
- A falha manda escolher outra pasta, o que não resolve disco cheio.
- O caminho na falha não é isolado (`bdi`): letras da direita para a esquerda podem reordenar a frase.
- **Webview comprometida:** pode abrir o seletor com textos dela; a pessoa ainda escolhe a pasta. O Rust confere o formato, não a origem dos textos.
- O seletor nativo não é exercitado no CI. Nenhum visualizador de Markdown foi testado.

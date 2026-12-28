# 0013: O que os textos de marketing mandam ao provedor

**Data:** 2026-12-28

## Contexto
O SPEC §5.5 pede textos de marketing a partir do perfil. É o terceiro comando que envia dados ao provedor (ADR 0010), e um texto publicado a partir de uma suposição vira propaganda falsa. É a primeira parte da fatia 6 da ADR 0006; imagem e export ficam fora.

## Decisão
- `herald_analysis::marketing` monta o pedido e valida a resposta; `generate_marketing(id, language, style, provider, profile)` só lê o perfil salvo, compara com o mostrado, confere o destino e resolve a chave. Não varre a pasta e não grava.
- **Só o confirmado é fato** (dono). O pedido é uma lista de permissão montada por desestruturação sem `..`: campo novo no perfil não compila até ser classificado.
  - `product_name`: vai sempre, com qualquer selo (dono).
  - `facts` (`{field, text}`): só as afirmações `confirmed` das descrições, categoria, problema, solução, casos de uso, funcionalidades, diferenciais, vantagens e `features_to_promote_first`.
  - `direction`: público, perfis de cliente, dores, posicionamento, ângulos, abordagens e temas, com qualquer selo. O prompt diz que orienta o tom e nunca sustenta uma afirmação.
- **Recusa antes de conectar:** sem nenhum fato confirmado, ou se algum texto que sairia casa na varredura de segredo.
- **Confirmar sempre,** com o destino (dono). A pergunta fecha se o provedor, o perfil, o idioma ou o estilo mudarem.
- **Um pacote fixo** de nove listas (dono). A resposta é recusada inteira com mais de 10 itens numa lista, item vazio ou acima de 4000 bytes, pacote todo vazio, controle além de `\n`, U+2028, U+2029 ou caractere invisível pela tabela `is_invisible` do `herald-core` (dono, depois da revisão). U+200D e U+FE0F passam, por causa dos emojis.
- **Sem guardar** (dono): os textos são estado da tela e somem ao fechar o app, trocar de projeto ou mudar o conteúdo do perfil.
- **Copiar:** `navigator.clipboard.writeText`, com `execCommand("copy")` de reserva. `enable_clipboard_access` continua desligado. Na janela do CI (WebKitGTK, clique do WebDriver) as duas formas, cada uma direto no próprio clique, colaram o texto (run 52219160058).

## Alternativas descartadas
- **Mandar o perfil inteiro e pedir no prompt que só use o confirmado:** instrução é pedido; o que não sai não pode ser anunciado a partir dele.
- **Um tipo de texto por clique, e guardar no banco:** ficam para depois de ver a qualidade com um provedor real.

## Limites conhecidos
- **O modelo pode inventar,** ou afirmar o que veio em `direction`. O aviso na tela é a defesa.
- **"Confirmado" é declarado pelo próprio modelo na análise** (P-17 (24)), a menos que a pessoa tenha trocado o selo; mudar só o texto mantém o selo.
- **Invisíveis que passam:** U+200D e U+FE0F, mesmo repetidos, podem esconder dados. A recusa também pega texto legítimo com hífen opcional (U+00AD) ou seletor de texto (U+FE0E), e as bandeiras de emoji feitas com etiquetas (Inglaterra, Escócia, País de Gales). U+FFF9 a U+FFFB, fora da tabela, também passam.
- **Webview comprometida:** pode chamar o comando sem a pergunta, e pode gravar texto próprio com `save_profile`, trocar o destino com `save_provider` e enviá-lo. "Confirmar sempre" é garantia só da tela. A chave guardada não vai a outra origem. A defesa nativa da ADR 0010 tem de cobrir este comando.
- **Varredura de segredo** é heurística (P-15) e olha um texto por vez; a recusa não diz o campo.
- **Entrada:** o perfil só recusa vazio e NUL, então pode levar caracteres invisíveis ao provedor.
- **Tamanho e prazo:** o perfil pode ter até 1 MiB, e a pergunta não mostra o tamanho. O prazo é de 120 s; um perfil com modelo local já levou 104 s (P-17 (23)).
- **Custo:** cada geração pode custar dinheiro, e um só caractere recusado descarta o pacote inteiro.
- **Cópia:** a reserva `execCommand` depois de um `writeText` recusado não foi medida na janela real; a cópia não foi vista fora do CI.
- **Pergunta:** se a leitura do provedor falhar e a seguinte der certo, ela reaparece, com o mesmo conteúdo, e ainda pede o clique.
- **Nunca exercitado contra um provedor real.**

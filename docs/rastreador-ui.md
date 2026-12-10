# Rastreador de UI (LARP_UI_TRACE)

Grava o que o próprio jogo faz quando os menus são usados com o **controle**: cada mensagem de UI,
a quem ela foi entregue, em que ordem, com que resultado, o foco, a rolagem e os eventos de script.
Serve para o mouse repetir o mesmo caminho em vez de deduzi-lo. Só lê: não muda nada no jogo.
Build 1.0.2.1. Código: `crates\larp-hle\src\uitrace.rs`.

## Ligar

`tools\jogar-larp-integrado.bat` já tem `set "LARP_UI_TRACE=1"`. Sem ele, o rastreador nem instala.

- **F11** (com a janela do jogo na frente) liga a gravação; **F11** de novo desliga.
- Cada liga/desliga vira um **trecho** no arquivo. Faça um trecho por caso.
- Arquivo: `%LOCALAPPDATA%\larp\data\ui-trace-AAAA-MM-DD.log` (a pasta de `LARP_DATA_DIR`; nunca a
  pasta do jogo). Vários jogos no mesmo dia vão para o mesmo arquivo, um depois do outro.
- No log normal (`play-integrado.log`): `ui trace: hooks placed`, `ui trace: recording on (F11)` e
  `ui trace: recording off (F11)` com a contagem de chamadas do trecho.

## Roteiro (só controle; não use mouse nem teclado durante o trecho)

Antes de cada caso, chegue na tela com o F11 desligado. Faça cada ação devagar, uma de cada vez.

1. **Esquema de controle → Prévia.** Abra Configurações → Esquema de controle. **F11.** Desça até a
   Prévia com o D-pad, troque a opção com o D-pad e confirme com **A**; troque mais uma vez para outra
   opção. **F11.**
2. **Menu de pausa → REGISTRO.** Abra a pausa, vá até REGISTRO. **F11.** Troque de categoria com o
   D-pad (duas ou três), entre num submenu com **A**, volte com **B**, entre em outro. **F11.**
3. **Mapa → barra lateral de ícones.** Abra o mapa. **F11.** Vá de um ícone para outro na barra
   lateral com o D-pad, expanda um com **seta para a direita**, volte, vá a outro ícone e expanda.
   **F11.**
4. **Rolagem.** Abra uma lista longa (ex.: REGISTRO com muitas entradas) e um painel de texto longo.
   **F11.** Role a lista com o **D-pad** e depois com o **analógico direito**; role o texto com o
   **analógico direito**. **F11.**

Feche o jogo normalmente no fim. O arquivo é gravado a cada segundo enquanto grava e por inteiro no F11
de desligar.

## Ler o resultado

```
python D:\dev\GTA6\RE\ui\scripts\uitrace-resumo.py                 (o arquivo mais novo)
python D:\dev\GTA6\RE\ui\scripts\uitrace-resumo.py ARQUIVO --seg 2  (só o trecho 2)
python D:\dev\GTA6\RE\ui\scripts\uitrace-resumo.py ARQUIVO --tudo   (também as recusas e quem chamou)
```

Sai algo como:

```
[q12345] D-pad/analógico baixo -> mensagem Msg.ItemNavigateVertical dx=0 dy=1
   tela SCRN_Pause (Canvas); camadas (topo primeiro): ...
   entregue a navigation [NavigationBehavior] no widget LIST_Items (StackPanel) -> resultado 2
     nav.step: nav ... índice 2->3 -> 2
       foco PERDIDO: ITEM_2 (ButtonControl)
       foco GANHO: ITEM_3 (ButtonControl)
   rolagem: SCROLL_Content (ScrollViewer) offset [0, 0] -> [0, 40]
   EVENTO DE SCRIPT radio_button_pressed
```

Resultado de uma entrega: 0 = o comportamento recusou, 1 = tratou sem consumir, 2 = consumiu.
Os nomes vêm do joaat dos XML de UI (`RE\ui\graficos-gta6-dados\ui-xml\xml`); o que não acha fica em hex.

## Formato do arquivo

Uma linha JSON por registro:

- `{"k":"rec","on":true|false,"seg":N,"f":quadro,"time":...}` início/fim de trecho;
- `{"k":"in","seq":N,"d":profundidade,"f":quadro,"t":thread,"fn":"dispatch","rva":"22beda0",...,"stack":[rvas]}`
  entrada de uma função (argumentos, objetos com classe, nome e widget, e até 8 endereços de retorno);
- `{"k":"out","seq":N,"fn":...,"r":resultado,...}` a volta da mesma chamada (resultado e o que mudou:
  índice da navegação, foco, aba, valor, offset de rolagem);
- `{"k":"scroll",...}` offset de um ScrollViewer que mudou entre dois quadros; `{"k":"viewer",...}` um
  ScrollViewer passou a ser vigiado.

## Limites

- Só o 1.0.2.1: cada ponto confere os bytes antes; um ponto que outro módulo já desviou (ex.: o tratador
  de hotkey `0x2331730` quando `LARP_KEYMAP_SCREEN=1`) fica de fora, com aviso no log. As entregas a ele
  continuam aparecendo pelo `deliver`.
- A pilha de chamadores é uma varredura da pilha (endereços logo depois de um `call`): pode trazer um
  endereço velho.
- Campos marcados [I] no código (nome do comportamento em `+0x38`, offset do ScrollViewer em `+0x3b0`)
  são leitura do binário ainda não medida; o próprio rastreio confirma ou desmente.
- Gravando, o jogo fica mais lento (cada chamada escreve uma linha). Desligado, custa só um teste por chamada.

[English](README.md) · **Português**

# LarpCity v1.3.1-rc.3 com teclado e mouse nativos

Não é build oficial da LarpCity ([oficial aqui](https://github.com/larpcity/larp/releases)). Teclado e mouse entram no sistema de controles do próprio jogo, como no RDR2 de PC, sem pad virtual. Build do jogo: 1.0.2.1.

**Feito com a ajuda de Tang** ([Tang000010](https://github.com/Tang000010), han987980@gmail.com): revisou o nosso código de teclas, achou bugs reais e nos deu a árvore de contextos de entrada que a regra do Esc e a checagem de conflitos usam. Obrigado, Tang!

## Instalar
1. Instale a [LarpCity v1.3.1-rc.3 oficial](https://github.com/larpcity/larp/releases/tag/v1.3.1-rc.3) (FULL) como o README dela manda.
2. Renomeie o `Larp\bin\larp.exe` oficial para `larp-official.exe` (para poder voltar).
3. Baixe o zip dos [Releases](https://github.com/nicolasferreiraxn/larp/releases) e extraia na pasta que **contém** a `Larp`.
4. Abra `series-x.cmd` / `series-s.cmd` como sempre. Não precisa de `.bat`.

## Usar
- Clique dentro do jogo para prender o mouse (Alt+Tab solta).
- Trocar teclas: Pausa → **Ajustes → Controles → "Mouse e teclado"**. Cada ação tem duas caixas (tecla 1 | tecla 2), como no RDR2 de PC: o mouse por cima ou ←/→ escolhe a caixa, Enter/clique troca, Delete/clique direito apaga, Backspace volta o padrão. A roda do mouse rola a lista.
- Roda de armas (segure Tab): cursor na tela; passe o mouse num item para escolher, clique num item da página de itens para usar, R troca a página, E/Q o item do espaço, G/H os remédios. Com o cursor fora dos itens, soltar o Tab mantém a arma.
- Pessoas (sem arma na mão): clique direito trava (ponha **Acessibilidade → "Interagir" = Apertar** para um clique só); depois R = positiva, F = negativa, E = roubar.
- **144 fps:** copie `nossa.example.ini` para `nossa.ini` e tire o `;` de `LARP_FRAME_RATE = 144`.
- Problema? Rode `Larp\bin\larp.exe zip-logs` e abra uma issue aqui com o zip.

## O que funciona
- Testado no jogo: teclado e mouse nativos sem configurar nada, página de teclas no estilo do RDR2 (duas caixas por ação, lista inteira, a roda rola sem mover o foco), roda de armas com cursor, R/F/E travado ou mirando numa pessoa, troca de personagem no carro (segure Alt e aperte Q), roda do mouse na mira, câmera pelo mouse, ponteiro nos menus, avisos com teclas de PC, 144 fps, mouse preso mesmo com um controle com drift ligado.
- Corrigido, a confirmar no jogo: mira com o mouse no fliperama de zumbis (segure o botão esquerdo), ícone WASD na ligação direta, Esc no chuveiro e com notificação, O para soltar o barco, C para focar no carro.
- Desempenho igual ao da v1.3.1-rc.3 oficial. A aba Gráficos vem desligada.

Sem arquivos do jogo: a linha da página de teclas e os textos em outros idiomas são lidos do seu jogo em tempo de execução. Licença GPL-3.0-or-later, como o upstream.

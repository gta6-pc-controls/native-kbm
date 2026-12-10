# Autoteste das teclas dentro do jogo

O larp aperta, uma por vez, cada tecla da tabela (`crates\larp-hle\src\keymap_default.tsv` com as trocas
do usuário em `%LOCALAPPDATA%\larp\data\keymappings.xml`) cujo contexto está ativo, e confere no registro
das ações do jogo se **a ação certa disparou, e só ela**. No fim grava um relatório TSV.

Código: `crates\larp-hle\src\keyautotest.rs`. Lançador: `tools\jogar-larp-autoteste.bat <grupo>`.
Resumo: `python D:\dev\GTA6\RE\ui\scripts\autoteste-relatorio.py`.

## O que ele prova e o que não prova

- **Prova** que a tecla chega à ação: a tecla entra pelo mesmo caminho de uma tecla real (o dispositivo de
  teclado nativo do motor, `0x43a1890`, dentro da atualização do dispositivo, com a rota do Esc), e o
  registro da ação (`+0x158`, valor em `+0xd0`) fica não-zero com o sinal planejado, ou a ligação da tecla
  conclui a sequência.
- **Prova** que nenhuma outra ação disparou junto: todas as ações do mapeador são lidas a cada atualização
  (uma cópia do vetor de registros); a que fica não-zero com a tecla e não tem essa tecla na tabela entra
  em `outras_acoes` (o caso da porta abrindo sozinha com W).
- **Não prova** a reação do jogo: entrar no carro, a porta abrir, o menu mudar de item, o tiro sair. Isso
  continua sendo o teste do usuário ("testado ok" no `docs\acoes-controles.md`), que vale antes do
  "autoteste ok".
- Ação cujo contexto não está ativo na posição do teste fica **de fora**, nunca "ok".

## Antes de começar

- Rode `tools\jogar-larp-autoteste.bat <grupo>` (ou sem argumento: ele pergunta). Grupos: `onfoot`,
  `vehicle`, `map`, `menu`, `warning`, `all`, `agora`, `avisos`. `-Todas` testa também as teclas perigosas (ver abaixo).
- O log diz `autotest: armed` quando o teclado nativo está pronto.
- Durante o teste **não toque no teclado nem no mouse**: tecla real apertada vira `interferencia` no
  relatório. Mexer o mouse pode fazer ações de câmera/cursor aparecerem em `outras_acoes`.
- **F12** começa. F12 durante o teste para (relatório parcial, o resto fica `interrompido`). Sem foco na
  janela, criar o arquivo `%LOCALAPPDATA%\larp\data\autoteste-iniciar` faz o mesmo que F12.

## Onde pôr o personagem, por grupo

| grupo | posição | o que entra no teste | tempo aproximado |
|---|---|---|---|
| `onfoot` | a pé, num lugar aberto, sem gente nem carro perto, arma guardada | ações com contexto `OnFoot` | 3 a 5 min |
| `vehicle` | sentado ao volante de um carro **parado**, motor ligado, rua vazia | ações com contexto `InVehicle` | 3 a 4 min |
| `map` | mapa aberto (M), cursor no meio | ações com contexto `map` | 1 a 2 min |
| `menu` | menu de pausa aberto (Esc), na primeira aba | `FrontendMenu`, `GameMenu`, `GameMenuMouse` | 2 a 3 min |
| `warning` | uma janela de confirmação aberta (ex.: "Salvar configurações?" em Configurações; nunca a de sair do jogo) | ações da tela de aviso `0xD60D9673` ("Sim" = Enter, "Não" = Esc/Backspace) | < 1 min |
| `all` | qualquer posição: testa tudo que estiver ativo ali | todas as ligações com tecla | o maior dos acima |
| `agora` | qualquer tela (ex.: a loja de armas aberta) | as ações próprias dos contextos ativos no F12 (regra R1 do `contextprobe`: topo de todos os slots, pedidos ainda na lista do título, pedidos dos últimos 250 ms; ações próprias de `keymap_context_actions.tsv`) | depende da tela |
| `avisos` | a tela com os avisos à vista (fique nela uns segundos antes do F12) | as teclas desenhadas nos avisos dos últimos 30 s (`crate::prompticons`), cada uma contra a ação do aviso: "Sair (Esc)" só passa se Esc disparar a ação do "Sair" | < 1 min |

O log de início (`autotest: started ... presses= about_s=`) diz quantas teclas e quantos segundos.

## Como ele aperta

- Uma tecla por vez: ~350 ms de base (o que já estava não-zero vira ruído e não conta), a tecla, ~700 ms
  depois de soltar (ações de toque disparam ao soltar).
- O tempo de segurar vem da sequência da ação no pad (lida na compilação dos controles): toque (80 ms),
  segurar N ms (N + 300 ms), toque duplo (apertar, soltar e apertar na mesma atualização do dispositivo,
  porque a janela do jogo é de 99 ms), 5 toques, toque e segurar. Ações da mesma tecla com a mesma forma de
  apertar são testadas juntas.
- As teclas que abrem ou fecham algo (Esc/P pausa, M mapa, Tab roda, L menu do jogador, E entrar/sair do
  carro, Enter/Esc nos menus...) vão por último.
- **Perigosas puladas**: se uma ação perigosa está viva na tecla (atirar, atacar do veículo, detonar,
  largar arma/munição, roubar, prender, sair do minijogo/atividade, apagar...), a tecla inteira fica
  `pulada`. Com `-Todas` (`LARP_KEY_AUTOTEST_ALL=1`) elas são testadas; no `onfoot` isso inclui o botão
  esquerdo do mouse (atirar), G (detonar), F9/F10 (largar arma/munição) e Esc/Backspace (`INPUT_QUIT`).
  Soco e agarrar (F, E) ficam no teste: num lugar vazio não fazem nada.
- **Contexto mudou**: se depois de uma tecla os contextos no topo dos slots não voltam em 2,5 s, o teste
  pausa e o log diz `autotest: PAUSED ... put the character back`. Feche o que abriu, volte o personagem
  ao lugar e aperte F12: ele segue da próxima tecla (os contextos desse momento viram a referência).

## Ler o resultado

- Fim no log: `autotest: finished ... counts=ok=.. falha=.. ` e `autotest: report written path=...`.
- Por tecla, uma linha `autotest: key tested key= press= held_ms= expected= failed= others= same_key=
  contexts=`; as linhas da sonda (`action probe: ...`) continuam valendo para os detalhes.
- Relatório: `%LOCALAPPDATA%\larp\data\autoteste-<grupo>-<AAAA-MM-DD_HHMMSS>.tsv` (fora da pasta do jogo).
  Primeira linha `# autoteste grupo= data= segundos= pausas= todas_as_teclas= contagem=`, depois uma linha
  por ligação e tecla:

| coluna | o que é |
|---|---|
| `tecla` | a tecla apertada (`KEY_*`/`MOUSE_*`) |
| `acao_esperada` | o id da tabela (`INPUT_JUMP`, `INPUT_MOVE_UD:UP`, `0x79767699`) |
| `disparou` | `s` / `n` / `-` (não testada) |
| `outras_acoes` | ações SEM essa tecla na tabela que ficaram não-zero junto (`nome=valor`); vazio = limpo |
| `contexto` | os contextos no topo dos slots antes da tecla |
| `observacao` | o porquê (valor lido, estado da ligação quando falhou, motivo de "de fora"/"pulada") |
| `resultado` | `ok`, `falha`, `duplo` (disparou, mas outra ação também), `de fora` (contexto não ativo), `pulada` (perigosa), `inconclusivo` (a ação já estava ativa antes), `interferencia` (tecla real apertada), `interrompido` |
| `acao_hash` | joaat do nome (o que o dado usa) |
| `grupo_tabela` | o grupo da linha na tabela |
| `mesma_tecla` | outras ações que TÊM essa tecla na tabela e dispararam junto (informativo) |
| `sequencia` | as sequências do pad da ação |
| `pressao` | como foi apertada |
| `segurou_ms` | quanto a tecla ficou apertada de fato |
| `valor` | o maior valor lido da ação |

## Resumo e documentação

```
python D:\dev\GTA6\RE\ui\scripts\autoteste-relatorio.py            (pasta padrão, rodada mais nova por grupo)
python D:\dev\GTA6\RE\ui\scripts\autoteste-relatorio.py --todas    (todas as rodadas)
python D:\dev\GTA6\RE\ui\scripts\autoteste-relatorio.py --doc      (+ coluna "situação" do acoes-controles.md)
```

O resumo (`autoteste-resumo.md`, ao lado dos TSV) tem, por grupo, quantas passaram, falharam, duplas,
de fora, puladas e inconclusivas; a lista das falhas; a lista dos disparos duplos; e as outras ações da
mesma tecla. Com `--doc`, grava `RE\ui\autoteste-situacao.tsv` e refaz `docs\acoes-controles.md` pelo
`gerar-keymap.py` (a tabela do larp não é tocada): a coluna "situação" passa a mostrar
`autoteste ok (grupo, data)` ou `autoteste falhou (...)`, distinto de `testado ok` (teste do usuário, que
continua tendo prioridade).

## Variáveis

| variável | efeito |
|---|---|
| `LARP_KEY_AUTOTEST=<grupo>` | liga o autoteste (precisa de `LARP_NATIVE_KBM=1`, `LARP_NATIVE_KEYMAP=1`, `LARP_ACTION_PROBE=1`) |
| `LARP_KEY_AUTOTEST_ALL=1` | testa também as teclas de ações perigosas |
| `LARP_DATA_DIR` | pasta do relatório e do arquivo-gatilho (padrão `%LOCALAPPDATA%\larp\data`) |

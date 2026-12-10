# Teclado na tela de Controles (K3b)

Na tela nativa **ESC → Configurações → Controles**, o jogo mostra o desenho do
controle de Xbox. A versão Xbox não tem nenhuma arte de teclado. Com o teclado+mouse
em uso, o larp desenha um **teclado e um mouse no estilo do pad** e põe esse desenho
**na própria textura do pad**, no caminho de upload. Não é tela própria nem overlay:
é o `UIImage` do jogo desenhando a textura dele, com outros bytes.

## A textura (identificada)

| campo | valor |
|---|---|
| quem desenha | prefab `settings_menu/controls/info_boxes/info_box_controller` (`ui_content.rpf` entrada 000773), `UIImage IMG_Gamepad`, `TiledTextureId CONTROLLER`, caixa 972×648 com `Stretch FILL` |
| onde está | `data\ttdb\ui\platform.ttpf`, textura 0 (o banco de UI **da plataforma**: só tem essa textura) |
| formato | BC7_UNORM (DXGI 98), 1024×512, 1 nível, ladrilho 64 KiB D, pedaço zlib |
| recorte | a textura inteira, UV 0,0–1,1 (não é atlas). Desenhada achatada em 2:1; a caixa 1,5:1 estica de volta |
| hash | blake3 do nível 0 em linhas de blocos: `0e83679f2818b18f5c29cb63c11fd4d25433be3496e1166819c18a8d8a9e78b2` |

O hash foi conferido offline. `D:\dev\GTA6\tmp\k3b\tools\ctrl_hash.py` destila o
pedaço zlib e decodifica os blocos BC7, e o resultado bate byte a byte com o PNG que o
OpenRAGE exporta. O elo `TiledTextureId → platform.ttpf` foi provado **por conteúdo**:
o pool tem uma textura só, e é o pad. O código do exe que resolve o id não foi seguido.

## Como funciona

- **Gancho nativo** (`crates\larp-gpu\src\texswap.rs`): toda textura do título chega ao
  host por `texture::detile_into` na memória de upload do larp. Isso vale para os três
  caminhos: entrada do registro (view colocada), objeto de textura e mip handle.
  Logo depois, `texswap::detiled` olha as texturas BC7 1024×512 de 1 nível e calcula o
  hash do nível 0. Se o hash for o do `CONTROLLER` e houver desenho, troca os blocos
  pelos nossos, no mesmo tamanho, formato e linhas, e guarda (fraco) a textura do host.
  A memória do título **nunca é escrita**: só a memória de upload, que é nossa.
- **Nada além do `CONTROLLER`**: os bytes só são escritos na memória de upload do larp,
  e só num upload cujo nível 0 tenha o hash do pad. Antes do hash são conferidos a
  descrição, o formato BC7 e as linhas. A textura do host só é guardada se for BC7
  1024×512, e isso é conferido de novo antes de cada reenvio. Se o destile do port
  nunca der esse hash, nada é trocado, guardado nem enviado: o pad fica, e a linha
  `not CONTROLLER (hash differs)` mostra o que foi visto no lugar.
- **Troca ao vivo**: `texswap::set_controller_art` codifica o RGBA em BC7 (modos 5/6,
  `texswap\bc7.rs`). Cada textura do host já vista recebe os bytes novos antes da
  próxima submissão. Uma textura de registro ou de mip vai pela fila dos mip handles
  (`mips::queue_upload`), que faz as transições de estado. Um objeto vai por
  `texevents::queue_object_upload`. Com `None`, volta o original, guardado na
  primeira vez que a textura foi vista.
- **Desenho** (`crates\larp-game\src\keyboard_art.rs`): vetorial → raster, com SDF e
  antisserrilhado. O desenho é feito no espaço 972×648 da caixa e reduzido por área
  para 1024×512. Mostra o teclado completo (linha F, bloco principal, Ins/Home/PgUp/Del/End/PgDn, setas e teclado
  numérico, usado por Aeronaves para arfagem e rolagem) e um mouse (botões,
  roda, laterais e setas de movimento). As cores são as do pad: face branca, contorno
  preto e sombra lavanda. As teclas das ações das 18 células `PRE_Button_*` ficam
  escuras com rótulo branco, como os botões A/B/X/Y.
- **Prévia → células → teclas**: a lista PRÉVIA da tela (A pé, Mira, Corpo a corpo,
  Natação, Paraquedas, Veículos terrestres/aquáticos, Aeronaves, Bicicletas) fica no
  modelo do controle do jogo, em `provedor + 0x1550 + 0x43c`. O enum (`.rdata
  0x61c2c70`) foi conferido pelos joaat: `ON_FOOT` 0, `MELEE` 1, `SWIMMING` 2,
  `PARACHUTE` 3, `CAR_BOAT_MOTORCYCLE` 4, `AIRCRAFT` 5, `BICYCLE` 6, `ON_FOOT_AIM` 7.
  O valor é gravado por `0x23903c0` quando o item da prévia ganha foco. Ele é **só
  lido**, depois de cada execução do update da aba Controles `0x23ace00(provedor)`.
  Essa função é um thunk (`add rcx,0x1550; jmp 0x23903f0`); o desvio só desloca o
  `add` de 7 bytes, com os 12 bytes conferidos. Um valor fora do enum é ignorado e
  contado. Para cada prévia, os rótulos das 18 células vêm de
  `uiSettingsGamepadControlsData`, layout STANDARD, toque e segurar (`CONTEXTS`). Cada
  rótulo é ligado às suas ações do keymap (`actions_of`). As teclas vêm da **API
  pública `larp_hle::keymap::bindings()`**: a tabela padrão mais o `keymappings.xml`
  do usuário, com o nome de cada tecla por `keymap::key_name`. O `run.rs` passa isso
  como closure. `LOOK` é o movimento do mouse. Trocar a prévia ou remapear muda o
  conjunto de teclas e **redesenha** (verificado a cada 100 ms).
- **Quando**: uma thread lê, a cada 100 ms, o "dispositivo em uso" do motor: o byte de
  dispositivo de `[0xab7b114]`, gravado por `0x2232ff0` em `0x223302d`
  (`89 0d e1 80 94 08`, bytes conferidos). Ele é comparado com os slots do mapeador
  (`0xab7a0c0 + i*0x30 + 0x28`; o slot 0 é o pad). Está em outro slot = teclado+mouse
  (o dispositivo que `nativekbm` anexa, com `LARP_NATIVE_KBM=1`).

## Variável

`LARP_KEYBOARD_ART=auto|on|off` (padrão `auto`): pelo dispositivo em uso, sempre o
teclado ou nunca.

## Linhas de log

```
keyboard art: watching the title's device in use ([0xab7b114] against the mapper's slots) and the Controls tab's preview (model +0x43c after 0x23ace00) mode=Auto preview_hook=true
keyboard art: keyboard picture drawn for the Controls screen (device in use: keyboard+mouse) redraw=... preview=ON_FOOT|CAR_BOAT_MOTORCYCLE|... preview_read=true lit=KEY_W,... not_drawn=... labels_without_key=... ms=...
keyboard art: the model's preview held a value outside the enum: not read (said once)
texswap: CONTROLLER's host texture is not BC7 1024x512: not remembered (...)
texswap: keyboard picture encoded to BC7 (modes 5/6) for CONTROLLER bytes=524288 ms=...
texswap: texture CONTROLLER identified (IMG_Gamepad of the Controls screen) hash=0e83679f... size=1024x512 format=98 uv="0,0-1,1 ..." pool=data/ttdb/ui/platform.ttpf #0 path=...
texswap: CONTROLLER upload swapped for the keyboard picture (the title's upload, same size and format) path=... swaps=N
texswap: CONTROLLER regenerated: its host textures get the new bytes ahead of the next submission revision=N keyboard=true|false host_textures=N reuploads=N
texswap: CONTROLLER not seen yet: the picture goes in at its first upload
keyboard art: device in use is the pad again: the title's pad picture comes back
texswap: a BC7 1024x512 one-level texture that is not CONTROLLER (hash differs; ...)   (diagnóstico, até 8)
```

## Pendente

- Rótulos sem ação de teclado no keymap (`REST`, pisca-pisca do veículo, `VEHICLE_ILO`,
  `QUICK_THROW`, trem de pouso) não acendem nada. Eles saem no log como
  `labels_without_key`. Quando o keymap (N3/N5) der tecla a essas ações, a arte já as
  pega pela API.
- Ainda não foi visto no jogo. A primeira rodada deve ter a linha `CONTROLLER
  identified`. Se aparecer `not CONTROLLER (hash differs)` com 1024×512, o hash do
  destile do port difere do offline: comparar os dois.

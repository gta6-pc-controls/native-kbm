# Port do trabalho para o upstream v1.2.0 (branch `juncao-v120`)

Base: tag `v1.2.0` = `05e5f00aa226cfe34a59321f898fce24e9fbbc67` (gamingwithhomie/larp,
main Windows NVIDIA). Fonte: o trabalho STAGED de
`D:\dev\GTA6\scarllet-larp-darne` (branch `juncao-pipelines`, HEAD `deb2a0d`,
108 arquivos), sem commit. Modelo do método: o port para v1.1.12
(`scarllet-larp-darne-v1112`, branch `juncao-v1112`).

## Método

1. O índice do principal foi copiado para um arquivo temporário e virou uma
   árvore (`git write-tree` com `GIT_INDEX_FILE` na cópia) e um commit solto
   `1297470` com pai `deb2a0d` (ref `refs/tmp/juncao-pipelines-snapshot`).
   O staging e o branch do principal não foram tocados (continuam 108
   arquivos staged, mesmo HEAD).
2. `git worktree add -b juncao-v120 ... v1.2.0` e `git cherry-pick -n 1297470`:
   merge de 3 vias com base `deb2a0d` (370 commits do upstream entre a nossa
   base e a v1.2.0; `deb2a0d` é ancestral da v1.2.0, o fork não tem commits
   próprios em cima).
3. 12 arquivos com conflito textual (44 trechos), resolvidos um a um (abaixo).
4. Os arquivos da GPU (pipelines/Darner) foram levados a partir da resolução
   já feita no port v1.1.12, e não da nossa base: os do principal são de
   05/12 e o port v1112 (06/12 15:09+) já os contém. Merge de 3 vias
   `v1112 staged` x `0890fd3` (base da v1112) x `v1.2.0`.
5. As adaptações que o port v1112 fez para recursos do upstream que a v1.2.0
   também tem (câmera direta ligada por padrão, Input mode Gamepad) foram
   reaplicadas sobre as versões mais novas do principal (a entrada do
   principal é mais nova que a da v1112).
6. Arquivos fora do git do principal: os `.tsv` e os prefabs (`.xml`/`.rbf0`)
   já estavam staged; o build confirmou que não falta nenhum. Os não
   rastreados do principal (`tools/controls.ini`, `jogar-larp-cursor.bat`,
   `jogar-larp-gravacao.bat`, `jogar-larp-original.bat`, `__pycache__`,
   `keymap_default.tsv.conflitos.txt`) não entram no build e ficaram de fora.
   O launcher continua lendo `D:\dev\GTA6\scarllet-larp-darne\tools\controls.ini`.

Resultado: 110 arquivos staged contra `v1.2.0` (77 novos, 33 alterados,
contando este relatório e o launcher novo). `README.md` sai da lista: a única
mudança nossa (linha do `LARP_DISPLAY_MODE`) o upstream já tem.
`crates/larp-hle/src/mousehook.rs` entra (adaptação da v1112).

## Conflitos e decisões

| Arquivo | Trechos | Decisão |
|---|---|---|
| `README.md` | 1 | Mantido o do upstream (reescrito na v1.2.0; já diz `fullscreen` como borderless). |
| `crates/larp-gpu/src/dlss.rs` | 1 | Mantido o nosso preset padrão K (issue #61: sob M as superfícies ao sol quebram). O upstream só trocou o comentário de M, não corrigiu nada ali; a v1112 fez o mesmo. `LARP_DLSS_PRESET` continua escolhendo. Mantido também o resto do upstream (`external_active`, `answers`, nomes de resultado do NGX). |
| `crates/larp-gpu/src/host.rs` | 2 | Versão da v1112 (identidade do adaptador do upstream + nossos carimbos legados) em merge limpo com as mudanças da v1.2.0 (#1329 swap chain, #1000 Commit, linha de frame com ocupação da placa, Reflex). |
| `crates/larp-gpu/src/pipeline/blobs.rs` | 1 | Versão da v1112: a pasta com escopo do upstream `blobs-windows-v1-<adaptador>-<driver>-plain\` substitui o nosso `blobs-w<carimbo>` (renomeado uma vez quando o carimbo é deste adaptador e driver). O upstream não mexeu neste arquivo depois da v1.1.12. |
| `crates/larp-gpu/src/pipeline/created.rs` | 8 | Versão da v1112: `drawn-pipelines.txt` do upstream no lugar do nosso `used-pipelines.txt`; os usados entram primeiro na fila do hold. Sem mudança do upstream depois da v1.1.12. |
| `crates/larp-gpu/src/pipeline/make.rs` | 8 (2 depois da base v1112) | Upstream v1.2.0 trouxe a regra dele (#1277, `budgeted_wait`/`SkipQuadVariant`, só com `LARP_PIPELINE_WAIT_MS`). Preservada; a nossa (`quad_blocks`, a variante quad com base não segura o draw, com ou sem orçamento) roda antes dela. `LARP_QUAD_WAIT=1` desliga a nossa e deixa a variante para os caminhos do upstream. Testes dos dois lados mantidos. |
| `crates/larp-hle/src/modules/gameinput/mouse.rs` | 8 | Ver "#1458" abaixo. Os demais: imports unidos; `clip_cursor_to_client_center` do upstream (#1063) mantido junto com o nosso `request_sync`/`sync_menu_capture`/troca de thread do `set_capture`; clique esquerdo: as guardas do upstream (menu F10 aberto, rebind) e a nossa (`menucursor::wants_clicks`); teclas: F10 como `WM_SYSKEYDOWN` (nosso conserto, o do upstream nunca dispara porque F10 é tecla de sistema) e as teclas F5/F6/F8/`[`/`]` do upstream só em `WM_KEYDOWN`; `WM_INPUT`: `nativekbm::add_motion` junto com `mousehook::add_motion` sob a guarda `RIGHT_STICK_MOUSE_ACTIVE` do upstream. |
| `crates/larp-hle/src/modules/lifecycle.rs` | 1 | Texto do upstream ("constraining then suspending") + a nossa chamada `nativekbm::exiting()` antes. |
| `crates/larp-hle/src/settings.rs` | 1 | Exporta `input_with_keys` (upstream) e `is_open_now` (nosso). |
| `crates/larp-hle/src/settings/menu.rs` | 2 | O upstream já guarda "menu aberto" num atômico sem trava (`MENU_OPEN`). O nosso `OPEN` saiu; `is_open_now()` continua (os nossos módulos chamam) e lê o atômico do upstream. |
| `crates/larp-hle/src/vehicle.rs` | 7 | União: modos de auto-center do upstream (auto/off/on, F8, 1,5 s), câmera cinematográfica, leitura da arma (#1207) e teclas de voo (#1458) + o nosso mouse de voo (`update_flight_mouse`, `flight_mouse_active`), tipo do veículo no log e todas as leituras do assento pelo `memcheck` (`rd`). `ecs_slot_ptr_with_size`/`ped_comp_with_size` do upstream reescritos com `rd`; a leitura da arma do upstream (`equipped_weapon_hash_in`) também passou a ler pelo `memcheck`. As leituras da câmera cinematográfica ficaram como o upstream escreveu. O nosso módulo de testes virou `memcheck_tests` (o upstream tem `tests`). `install` liga com qualquer um dos recursos (direção por teclado, auto-center, arma, teclas de voo, mouse de voo). |
| `docs/environment-variables.md` | 4 | Linhas de DualSense do upstream (as nossas antigas saíram), as nossas de prompts e do menu de gráficos acrescentadas, `LARP_DISPLAY_MODE` do upstream, e as de pipeline como na v1112 (`LARP_QUAD_WAIT`, `LARP_QUARANTINE`; `LARP_KEEP_USED_MAX`/`LARP_KEEP_ALL` fora). `LARP_CONTROLS` e `LARP_NATIVE_MOUSE_LOOK` com o texto da v1112; `LARP_FLIGHT_MOUSE` descreve os dois sentidos. |

### Adaptações da v1112 reaplicadas (sem conflito textual)

- `mousehook.rs`: com `LARP_NATIVE_MOUSE_LOOK=1` e `LARP_MOUSE_CAMERA` sem
  valor, a câmera direta (padrão do upstream desde v1.1.10) fica desligada e
  o mouse vai para o mouse look nativo; com valor explícito, o valor decide.
- `input_gates.rs`: `mouse_camera_direct` vem de
  `mousehook::direct_camera_asked`; Input mode Gamepad (`LARP_CONTROLS=pad`,
  `pad_only`) desliga o caminho nativo inteiro com um aviso por chave pedida.
  Mantido o nosso `flight_mouse` (mais novo que a v1112).
- `pad_only` também em `lastinput`, `menucursor`, `menupointer`,
  `keymapscreen`, `prompticons`; comentário do `mouselook`.
- `pipeline.rs` exporta `set_legacy_stamp` (renomeação única do
  `blobs-w<carimbo>`).

### Colisão de nome: `LARP_FLIGHT_MOUSE`

O upstream (#1458) usa `LARP_FLIGHT_MOUSE` / `flight_mouse` do
`controls.ini` para o mouse de voo dele (no stick esquerdo do pad virtual,
precisa de teclas de voo ligadas). O nosso usa a mesma variável para o mouse
de voo nativo (`MOUSE_X/Y` pelo mapper, precisa do mouse look nativo).
Decisão: com o mouse look nativo a variável é nossa e o do upstream fica
desligado (`PadPaths::mouse_on_stick`); sem o mouse look ela é do upstream e
o nosso fica desligado **sem aviso** (antes avisava "needs
LARP_NATIVE_MOUSE_LOOK"). Teste `the_flight_mouse_follows_the_mouse_look`
ajustado para isso.

## #1458 (teclas de voo e arrasto analógico pelo pad virtual)

O `mnk_pad` do upstream agora lê o teclado em vários caminhos próprios
(`eval_buttons`, `eval_flight_buttons`, `apply_flight_overrides`,
`apply_driving_overrides`, andar, buzina/rádio/faróis, arrasto, I/J/K/L), não
só pelo fechamento `on` que a nossa guarda N5 zerava. Sem cuidado, com o
nosso modo ligado as teclas de voo apertariam o pad virtual **e** chegariam
ao mapper por ação (dobro).

Garantia (`crates/larp-hle/src/modules/gameinput/mouse.rs`, `pad_paths` e
`mnk_pad`):

- `native_keys = keymap::pad_keys_off()` (o mesmo critério de
  `LARP_LEGACY_PAD_KEYS=0`: tabela ligada, mapeamentos injetados, dispositivo
  no mapper). Com ele, `mnk_pad` troca `keys` por uma lista vazia **antes** de
  qualquer caminho: nenhuma tecla aperta nada no pad virtual, por nenhum
  caminho, presente ou futuro do upstream. Os botões e a roda do mouse seguem
  a regra de antes (`native_mouse`: zerados quando o dispositivo nativo os
  envia).
- `flying` exige `paths.flight` (= sem teclas nativas): no assento do piloto
  ficam os controles de aeronave do próprio título.
- O arrasto (`left_stick_drag`/`right_stick_drag`) e o mouse de voo do
  upstream exigem `paths.mouse_on_stick` (= sem mouse look nativo): com o
  mouse look o mouse já vira a câmera pelo mapper e voa pelo nosso mouse de
  voo; não vai também para um stick.
- `rx/ry`: com `mouselook::active()` o mouse nunca vai ao stick direito
  (como antes).

Prova: teste `native_modes_keep_upstream_1458_pad_paths_off` (perfil Classic
PC do upstream, com W/Q/Space/Num+/G/Num8 seguradas: sem modo nativo
voam como no upstream; com modo nativo `fly`, `eval_buttons` (a pé e na
direção) e as teclas de arrasto dão zero), mais leitura de código acima.

Mesmo princípio para as teclas de janela do upstream (F5 a pé forçado, F6
captura, `[`/`]` sensibilidade): com as teclas nativas, F6 (modo foto) e
`[`/`]` (zoom da luneta) são teclas do título na nossa tabela, e F5 só mexe na
direção por teclado do pad virtual. Essas ficam com o título
(`upstream_hotkey_on`, no mesmo teste). F8 (ciclo do auto-center, sem tecla
na tabela) continua.

## O que ficou de fora e por quê

- `used-pipelines.txt`, `LARP_KEEP_USED_MAX`, `LARP_KEEP_ALL` e o carimbo
  `blobs-w<carimbo>`: substituídos pelos equivalentes do upstream desde a
  v1.1.12 (`drawn-pipelines.txt`, pasta com escopo). Detalhes em
  `docs/pipelines-100.md` (seção v1.2.0 nova + v1.1.12).
- O nosso `OPEN` do menu F10: o upstream já tem o atômico.
- `mouse::vehicle_auto_center()` (bool) não é mais usado pelo `vehicle.rs`
  (o upstream passou a modos); a função continua no `mouse.rs` do upstream.

## Cargo (target próprio `target-v120`)

- `cargo test --workspace`: passa (larp 40, larp-core 18, larp-formats 36,
  larp-game 68, larp-gpu 194, larp-hle 272, larp-loader 5, larp-shader 48;
  0 falhas). Observação: `host::meter_tests::reflex_sleeps_follow_the_frame_line_at_info_while_there_are_any`
  é instável no próprio upstream: medido na v1.2.0 pura, 7 falhas em 60
  rodadas do binário de testes da larp-gpu; no port, 4 em 60. Falha quando
  esse teste é o primeiro a criar o dispositivo D3D12 do processo (as linhas
  `host device:` caem no meio do relatório). Não é nosso; nada mudado nele.
- `cargo check --workspace --features diagnostics`: passa.
- `cargo build --release -p larp`: passa
  (`target-v120\release\larp.exe`). Único aviso: `host_name.rs` do upstream
  (campo `renamed` nunca lido), arquivo que o port não alterou.

## Launcher

`tools\jogar-larp-linha-v120.bat` (CRLF): cópia de
`scarllet-larp-darne\tools\jogar-larp-linha.bat` com `LARP_EXE` no
`target-v120` e `LARP_CACHE_DIR=%LOCALAPPDATA%\larp\cache-v120` (o cache de
shader da v1.2.0 é FULL; a primeira partida compila tudo de novo, sem mexer
no cache atual). Saves (`LARP_DATA_DIR`) continuam os mesmos. Não foi
executado.

## Precisa de teste no jogo

1. Primeira partida: hold de compilação completo no `cache-v120`; depois,
   `pipelines: after the hold` como em `docs/pipelines-100.md`.
2. Teclado nativo: nenhuma ação em dobro (a pé, direção, menus); log
   `keymap: the virtual pad's keyboard binds are off`.
3. Avião/helicóptero no assento do piloto com o perfil Classic PC do F10:
   só os controles nativos agem (nada do pad virtual), mouse de voo nosso
   (`LARP_FLIGHT_MOUSE=1` do launcher) voando, câmera seguindo.
4. Minijogos de arrasto (Mouse4/Mouse5 no Classic): com o mouse look nativo
   o arrasto do upstream fica desligado; conferir se o título responde ao
   mouse nativo nesses minijogos.
5. F6 abre o modo foto sem soltar o mouse; `[`/`]` dão zoom na luneta sem
   mudar a sensibilidade; F8 cicla o auto-center (log
   `camera auto-center cycled`).
6. F10: soltar/retomar o mouse, Controls (Input mode, perfis) e o novo
   export/import (#1563) com o nosso menu de gráficos e a página de teclas.
7. DLSS preset K (o launcher já fixa `LARP_DLSS_PRESET=K`).
8. DualSense: os ganchos novos do upstream (`LARP_DS_TRIGGERS=1` no launcher)
   junto com os ícones de prompt nativos.

## Depois da partida 1 (ícones do Xbox com teclado)

Causa: não é do upstream. Havia um pad XInput conectado e parado no início (`host_pad=true`, estilo `Xbox`),
e o `lastinput` deixava o início no pad. A tela inicial desenha os prompts uma vez só, quando é montada,
e não pede de novo quando o dispositivo em uso muda: o teclado virou o dispositivo às 02:23:15, mas
`prompticons_calls=0` dali em diante. O principal tem o mesmo caso (partida 21: pad conectado,
ícones de pad até a tela seguinte). Correção (`lastinput.rs`, `start_keeps_pad`): o início só fica
no pad se um pad do host tiver apertado algo nos últimos 0,3 s; só conectado, começa no teclado e mouse.
Aperto real de pad troca para o pad como antes. Teste `a_connected_idle_host_pad_starts_on_the_keyboard`.

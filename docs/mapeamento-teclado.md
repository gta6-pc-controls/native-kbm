# Keyboard in the title's settings (steps K3 and K4, build 1.0.2.1)

Study: `RE\ui\mapeamento-teclas.md` §1, §7 K3/K4. Module: `crates/larp-hle/src/keymapscreen.rs`. Everything on screen is
the title's own UI: its Controls tab, its tab list, its sections and rows (made by the title's functions); only the
texts are ours. Off by default; every function and call used is compared with build 1.0.2.1's bytes first (another
build: a `warn` line and no hook). GPL-3.0 like the other input modules.

| Switch | Default | What |
|---|---|---|
| `LARP_KEYMAP_SCREEN` | off | `log`: the hooks only log (K3 says what each cell would show; no tab). `1`: K3 and K4. |
| `LARP_KEYMAP_CELLS` | on with `1` | `0`: the Controls tab's cells stay the title's (K4 only). K3 also needs keyboard+mouse (`LARP_CONTROLS` not `pad`). |
| `LARP_KEYMAP_ROWS` | on with `1` | `0`: no button and no page (K3 only). |
| `LARP_KEYMAP_TAB` | off | `1`: the old separate tab too. |
| `LARP_KEYMAP_BUTTON` | `kbm` | `sempre`: the button also with the pad (RDR2 shows it only with keyboard/mouse). |
| `LARP_KEYMAP_COLS` | `linhas` | the name, then the two keys' icons on the next line (`~n~`). `b2`: one line with `TEXTFORMAT TABSTOPS` (ignored by the text field in partida 9: each tab became a line break); `b1`: `b2` with the keys' names. |
| `LARP_KEYMAP_TABSTOPS` | `560,800` | the two tab stops of the row's label. |
| `LARP_KEYMAP_CELL_SPLIT` | `0.75` | where a click across a row goes to key 2. |
| `LARP_KEYMAP_SCREEN_REFRESH` | `rebuild` | After a change the tab is rebuilt by the title (`0x239d1b0`); `live`: only our texts change (measures whether the text objects read them live). |
| `LARP_KEYMAP_SCREEN_ALL` | `0` | `1`: also the bindings without a name and the group `Outros`. |

The table the page edits is `crate::keymap` (steps N3/N5, `LARP_NATIVE_KEYMAP=1` with `LARP_NATIVE_KBM=1`): its
`bindings`, `set_key`, `reset_all`, `conflicts`, `apply`, `save`. Without the native keymap on, the page still edits
the table and `keymappings.xml`, but the game's input does not change (logged once).

`tools\jogar-larp-mapateclas.bat` runs `target-mapateclas\release\larp.exe` with the switches of
`jogar-larp-nativo.bat` plus `LARP_NATIVE_KEYMAP=1` and the ones above; log `logs\play-mapateclas.log`.

## What the title has (read in 1.0.2.1)

- Controls tab: `0x2390070(model, context entry, PAD_*, &cell)` fills one of the 18 cells from
  `uiSettingsGamepadControlsData` (label -> text hash by `0x2390250`) into a list `{5, count, {u32 text, u8 hold} x5}`
  that `0x238faa0(cell, &list)` copies and publishes (`CurrentAction` `+0x30`, `IsHoldInput` `+0x39`). Both fills
  call it: the model's rebuild `0x238fd00` and the focused preview row `0x23accd0` (event `0xC1008322`).
- Tabs: `0x23a5490` calls `0x23a5590(provider)` once (`0x23a551c`), which registers each tab with `0x23a5790`.
- Rows made in code: `0x239d470(list = provider + 0x1008, &tab)` only makes them for Controls (the 8 preview
  rows) and Account: section `0x239e120(list, &{text, order})`, row `0x239e1f0(section, text, context, selected)`
  from the rows' pool `[0x75277b8]` (`int3` when its free head is `0x1fffe`), `0x239c710(section)` counts the
  visible rows; then `0x230f020(list, rows - 1)` (`0x239dc4f`) and `0x5a0eca0(list + 0x228, rows made in code, 0)`
  (`0x239dc63`). `0x239fb60(row, label, description)` builds a `GeneralInfo` row (`0x19dc391b`, vtable `0x61c5fb0`;
  the title builds this class in code itself, `0x239f930`).
- Focus: `provider + 0x1b70` is the focused row's index, `0x239c580(list, index, &row, ..)` the row. The screen's
  update `0x2350ff0(screen)` runs every frame while the settings are open.
- Texts: `0x37580d0` is the databases' lookup; its callers `0xc3f5fb` and `0x375d28c`.
- The pad picture `IMG_Gamepad` is `TiledTextureId CONTROLLER` (prefab `info_box_controller`, `ui_content.rpf`
  `000773`): texture #0 of `data\ttdb\ui\platform.ttpf` (BC7 1024x512; found by the K3b agent). The Xbox build has no keyboard picture: no keyboard `TiledTextureId`
  in the 1,166 prefabs, no keyboard movie (`input_icons.gfx` = 38 pad pictures), `KEYBOARD`/`MOUSE` only as input
  source types. Showing a keyboard there needs a texture replacement (`larp-gpu`), step K3b, not done here.

## What the layer does

- K3 (the Controls tab's preview with the keyboard), as RDR2 PC's prompts show a key: the key's own icon beside the
  title's text of the action, no key name in the text.
  - Which key: one per entry, the main key of the action the title labels there (the entry's
    `SETTINGS_CONTROLS_*` text -> `INPUT_*`, table `CELL_LABELS`; an axis takes its "up"/"left" direction, looking
    around is `MOUSE_X`), not every action of that pad button. A label without an action of that name takes the first
    binding of the preview context's group on that pad button (a named one first). Without the native keymap live:
    the first key `controls.ini` binds to the pad button.
  - The icon: the cells' tokens are fixed pad icons (`~INPUT_30~`...; the prefab's conversion). The icon draw
    `0x2a52d80` (one caller, `0x1be3da0`; list of `i32` icons at `+0`, count `+0x18`) is detoured: while the Controls
    tab is shown and the keyboard or mouse was used last (`[0xab7b114]`), a one-icon list whose icon is a cell's pad
    icon (39, 38, 35, 37, 34, 36, 4, 5, 6, 7, 33, 30, 32, 31, 17, 16, 26, 25, in the model's order) goes to the title as
    a copy with the key icon of that cell's current entry (`cell + 0x34`): `Main_Button_<0x100 + VK>` /
    `<0x200 + mouse>` of `larp_game::prompts`' native icons (`LARP_PROMPT_ICONS=native`, `crate::prompticons` on);
    the title's list is not written.
  - The text: the title's own (`0x2390070` leaves it) when the key has an icon. Without one (native icons off, or a
    key without an icon) the entry's text is "<short key name> — <the title's text>" (`0x238faa0` with our text key),
    and the cell's pad icon is not drawn.
  - Key names: short (Shift, Ctrl, Alt, Espaço, Botão esq./dir., Roda cima/baixo), and the other keys by the keyboard
    layout's own name (`GetKeyNameTextW`: on ABNT2 `KEY_OEM_4` is the key of that place, not "OEM_4").
  - "RESTAURAR TODAS (Shift)" grey with a round frame: the title's own state. Its hotkey `restoreDefaultsHotkey` is
    held (`uiInputContextHoldAction`: the ring is the hold style) and its `Enabled` is bound to
    `settings_menu.DataProvider.RestoreAllDefaultsEnabled`; text and icon both grey = off on the Controls tab.
- K4, the page (06/12, partida 8's request: a button and a page of its own, as RDR2 PC). Measured in the data and
  the binary (study in `RE\ui\mapeamento-teclas.md` §12 and the report of 06/12):
  - RDR2 PC: its Controls list (`data/ui/settings/controls.ymt`) has the item `keyMapping`,
    `kSettingDisplay_Button`, `MO_KEY_MAPPING` "Mapeamento do teclado", `transition` `to_input_mappings`,
    shown only while editing keyboard/mouse; the link opens `input_mappings_flow` (scene
    `settings/screens/input_mappings`). Its rows: `input_mapping_item`, a grid AUTO|STAR|AUTO (conflict icon,
    the action's name `KMS_<action>`, two 200-px cells with `~INPUT_x|MappingIndex=n,Device=d~` icons).
  - GTA VI has the same kind of row: `Button` (`0xb45c2d5a`) -> prefab `settings_list_item_value_link`, whose
    `selectableFlowControl.FlowOp.Link` is the row's `Transition`. The title makes one in code: `0x239fa00`
    (vtable `0x61c5da0`, `+0x48` = `joaat("rsg_account_link")`, a key of `settings_flow`'s link map). An
    activation's `FlowOp` sends its link by `0x4043390(ctx, link)` at `0x230bbba` (the partida 8 trace:
    `to_settings`, `back`, `exit_to_game` from there).
  - What the layer does: at `0x239d6f7` (before "PRÉVIA") a row of the pool (`0x239e1f0`) is built again by the
    title's `0x239fa00` at the end of the tab's tree section ("ESQUEMA DE CONTROLE"): label the title's own
    "Mouse e teclado" (`Settings` database `0x88c15863`, every language; partida 9's "Mapeamento do teclado"
    took two lines), description "Personalize o mapeamento do teclado e do mouse." (RDR2 PC's `MO_KEY_MAPPING_DESC`),
    no info box (`+0x24` = 0, the constructor's own: `info_box_info_callout` drew an empty black box in partida
    9; the page's rows too), the lock checks `+0x40..+0x43` = 0 as the `GeneralInfo`/preview rows
    (`0x239e760`): `0x239fa00` gives the Account row's user checks (`0x1f`, 1, `0x22`, 1), which `0x239ee60`
    turned into `+0x38` = 1 = locked (lock icon, grey "Selecionar"; the trace: the select activations of
    `selectableFlowControl` returned 0), `Transition` = `joaat("larp_to_keymapping")`. As RDR2: only
    while the keyboard or mouse is in use (`LARP_KEYMAP_BUTTON=sempre`: with the pad too); a change of device
    held half a second rebuilds the tab.
  - Enter, A or a click on it: the title's own selectable sends our link at `0x230bbba`; `link_site` takes it
    (the title's `0x4043390` never sees it) and the screen's next update rebuilds the tab by `0x239d1b0`, whose
    list build (call `0x239d3de`) gets our id while the page is open. The tab keeps the title's `CONTROLS`
    layout. `back` (Esc, B, the title's `back` hotkey) on the page: the link `back` is taken at the same place
    and the Controls tab comes back with the button; the settings stay open. Another tab (LB/RB) or the screen
    opening again closes the page.
  - The page: sections as RDR2 PC's 13 `MappingScreensSections` (`settings.meta`), made for GTA VI: Geral,
    Câmera, A pé, Veículos terrestres/aquáticos, Aeronaves, Bicicletas, Nadar, Paraquedas, Combate, Menus do
    jogo, HUD, Inventário, Minijogos, Modo foto, Câmera do celular, Gestos, Outros; the subheaders are the
    title's own texts where it has them (its preview contexts `0x5d43e54a` "A pé", `0xab92a525`, `0xbfc95cfe`,
    `0xc3b73890`, `0x1df68bdf`, `0xdf221095`, its Camera tab `0x41e83561`), else ours; then "Teclas padrão" with
    the restore row (the title's own "Restaurar todas", `MO_RDF`).
  - Names (`crates\larp-hle\src\pagina_teclas.tsv`, made by `RE\ui\scripts\gerar-pagina-teclas.py`):
    1) the title's `SETTINGS_CONTROLS_*` (looked up: the game's language; `brazilian_final.rpf/Settings`);
    2) RDR2 PC's `KMS_<action>` (`update_3.rpf/x64/data/lang/brazilian_rel.rpf` `global.yldb`), without the
    parts about the horse and RDR2-only things; 3) ours in pt-BR (column `origem` = `nosso`).
  - Partida 9 (06/12): the text field ignores `TEXTFORMAT TABSTOPS` and turns each tab into a line break, and the list is the left column (about 320 of 1280 px; the preview stays on the right, the tab's `CONTROLS` layout). The default is now `linhas`: the name, `~n~` (the converter's token `n`, a line break), then `E   ·   —`. With the page open the preview's cells keep the keys' icons (`CONTROLS_SHOWN` also on the page; partida 9 showed LB, D-pad and B there).
  - Columns (`LARP_KEYMAP_COLS`): `b2` the label (the prefab's `TXT_Label`,
    `IsRichText`) is `<TEXTFORMAT TABSTOPS="[560,800]">Ação\t<key 1>\t<key 2></TEXTFORMAT>`: the title's rich
    text converter `0x1561fb0` writes Flash HTML itself (`<TEXTFORMAT ...><P ALIGN ...><FONT ...>`) and does not
    escape `<`, and the text field's HTML parser has `TABSTOPS`; the keys are their icons. `b1` the same columns
    with the keys' names. (The study's B1, the "value" row `0x239f460`, is measured to be the info panel's
    paragraphs row: its argument is a list of text hashes, `{4, 4, ptr}`, used by the Account tab's "Aviso de
    saúde"; it is not a value column.) `LARP_KEYMAP_TABSTOPS=a,b` moves the stops (text field units);
    `LARP_KEYMAP_CELL_SPLIT` (default 0.75) is where a click across the row goes to key 2 (`slot_at`).
  - Better than RDR2's, inside the title's UI: a conflict paints the action's name red with "(!)" and the
    description names the other action ("(!) Mesma tecla de: ..."); the chosen cell is in the screen's
    selection pink `[ ... ]`; the description (right panel) has both keys, the default, the section and the
    keys to use.
- K4, the keys as icons (as RDR2 PC's cells: the key's picture, no name):
  - Read in 1.0.2.1: the UI text's token processor `0x5b6c900` takes `~INPUT_<action>|MappingIndex=n,Device=d,...~`
    (RDR2's token; the parameters are compared as 8-byte constants, so no "MappingIndex" string) and hands them
    to the input icons' `vt[0]` = `0x1d87150` (vtable at `0x62f3370`). That function takes only the token, the
    list, the style and a flag: MappingIndex and Device are parsed and dropped. A token that names no action is an
    icon number: `strtol(token + 6)`, accepted by `0x27f6c70` (`n - 4 < 0x24`: the pad's icons only), drawn as
    `Main_Button_<n>` by `0x2a52d80` (the cells' `~INPUT_30~` take that way).
  - So the row shows each key as `~INPUT_<0x100 + VK>~` / `~INPUT_<0x200 + mouse>~` (the wheel up is 520), the native
    key icons `larp_game::prompts` adds to the icon movie, and `0x27f6c70` (its one caller `0x1d87266`) is
    detoured to accept those numbers when the movie has them. Without native icons, the key's short name.
  - The selected slot: `~COLOR_PINK~[` key `~COLOR_PINK~]` (`COLOR_PINK` `0x561646e4`, the screen's selection pink),
    then back to the line's colour (red in a conflict).
- K4, clearing and conflicts:
  - The slot the keys act on: the arrows (`INPUT_FRONTEND_LEFT`/`_RIGHT`) choose key 1 or key 2 of the focused
    row (shown as `[Shift]`); Enter changes it, Delete (`INPUT_FRONTEND_DELETE`, or the title's
    `DeleteInputMapping`) clears it; Shift+Enter / Shift+Delete act on key 2. The mouse: a click on a half
    changes that key (`click`), a right click on a half clears it (`clear_click`, `clear_click_focused`), for
    `crate::menupointer` to wire. Both keys cleared shows "Foco   —  |  —"; `crate::keymap::save` writes the
    action with both slots `<Item />` (RDR2's empty slot), and its reader takes that as no key: it stays
    cleared in the next session.
  - Conflicts already in the table (defaults, remaps, PC-only actions): the rows of every binding in
    `crate::keymap::conflicts` (same key, same group, the context on, different pad buttons) are red and name the
    other action(s): "~COLOR_RED~Foco   Botão meio  |  —   (Olhar livre)~s~". The red is the title's own text
    colour token, read in its formatter `0x1b71426`: `~HC_0x<hash>~` or `~COLOR_<name>~` (a name of
    `data/ui/loose/main_colortable`: `COLOR_RED` = `0x333fc632`, `0xff3a30d8`), `~s~` back to the style's colour
    (the title's own string `~HC_0x%08x~%s:~s~ %s` uses it). Path (a) of the three asked; whether the settings
    rows' text goes through that formatter is to be seen in the game (`LARP_KEYMAP_CONFLICT_RED=0` falls back to
    "(! other)"). Conflicts are computed again at each build and after each change.
- K4, the separate tab (`LARP_KEYMAP_TAB=1`, off by default): the tab "Keyboard mapping" ("Mapeamento do teclado", in the title's language: read from its own text of the
  Display tab, `0xc399a717`, "Tela" = pt-BR) is registered by the title's `0x23a5790` after its own tabs (call site
  `0x23a551c`), then moved right after `inputs` ("CONTROLE"): a rotation of the provider's tab vector (capacity
  `+0xef0`, count `+0xef4`, pointers `+0xef8`; count within capacity, every tab readable and ours last, the vector
  writable, the current tab `+0x1b6c` before the place), on the UI thread inside the screen's opening. Order:
  GRÁFICOS, ESQUEMA DE CONTROLE, CONTROLE, MAPEAMENTO DO TECLADO, JOGABILIDADE... (Graphics first is
  `crate::graphicsmenu`'s, before the title's first registration; untouched). Its list
  (call sites `0x239dc4f`/`0x239dc63`): one section per group of `crate::keymap` (on foot, vehicle, interaction,
  parachute, menus, game menus, map, inspect, documents, fishing), one `GeneralInfo` row per named binding (a
  preview row from `0x239e1f0`, built again in place by `0x239fb60`, its vtable `+0x38`/`+0x40` called, our kind
  `0x4b4d0001` at `+0x48`), and a "restore defaults" row. The row's label: the action (the title's
  `SETTINGS_CONTROLS_*` text where it has one, else ours, else the action's name) and its two keys; its
  description: both keys, the defaults, the group, the id, the keys to use.
- The keys (each GameInput poll, `modules\gameinput.rs` -> `keymapscreen::poll`), with the tab shown and a row of
  ours focused. The keys are those of the title's own actions in the native table (`crate::keymap`), and the
  title's own messages of the `SETTINGS` input context do the same:
  - "Press a key": a key of `INPUT_FRONTEND_ACCEPT` (Enter), or the title's `uiInputMessageCustomizeInputs`
    (`INPUT_FRONTEND_RS`); with Shift, key 2. From then on the title gets no input (keys, GameInput mouse buttons)
    until every key is let go; the next key, mouse button (left, right, middle, 4, 5) or wheel notch is the new key,
    as on RDR2. A key of `INPUT_FRONTEND_KEYMAPPING_CANCEL` (Esc), or `uiInputMessageCancelInputMapping`, cancels.
  - Clear: a key of `INPUT_FRONTEND_DELETE` (Delete), or `uiInputMessageDeleteInputMapping` (Shift: key 2). The data
    binds `CustomizeInputs` and `DeleteInputMapping` to the same action (`INPUT_FRONTEND_RS`): one press makes both,
    and the page takes it as customize. Separate keys as on RDR2 (Enter = `INPUT_FRONTEND_ACCEPT` changes,
    Delete = `INPUT_FRONTEND_DELETE` clears) are built by us on the actions' keys; the context's data object is not
    edited.
  - The messages: the hotkey behaviours' handler `0x2331730` (vtable `0x61bea00` slot 21) gets every message of the
    screen; a detour notes the three messages by their vtables (`0x6199220`, `0x61992c0`, `0x6199310`, whose slot 0
    is each class's IsA, checked at install) while the tab is shown, then the title's handler runs.
  - Conflict (`crate::keymap::conflicts`: same group, context on, another pad button): the title's warning screen
    asks, the one of its restore flow (`settings_restore_default_flow`, `StateGenericWarningScreen`), opened as the
    screen's `restoreDefaultsHotkey` opens it: its own activation `0x2329e60(behaviour, [[behaviour+0x30]+0x10], 8)`
    after the same checks its handler makes (behaviour on, `+0x3c`; screen on, `+0x153`), on the UI thread (the
    screen's update). While it asks, its title and body keys (`TITLE_RESTORE_DEFAULT_SETTINGS`,
    `BODY_RESTORE_DEFAULT_SETTINGS`) say ours ("Key already in use", "R is already used by Reload. Use it for
    Greet? It will be taken from the other action."); its buttons stay the title's (`IB_YES`/`IB_NO`). Yes: the
    flow's `StateRestoreDefaultSettings` enter (`0x27db550`, vtable checked) sets the key and takes it from the other
    binding, then takes the flow's link (`0x864100`); no (a key of `INPUT_FRONTEND_CANCEL`): nothing changes. If the
    screen cannot be opened (the behaviour not seen yet, or off on this tab), the question goes on the row.
  - Restore defaults: the title's own hotkey (`restoreDefaultsHotkey`, hold the key of `INPUT_FRONTEND_Y`) or Enter
    on the last row opens the same warning screen with the title's own texts; yes restores every binding
    (`reset_all`) in place of the settings' restore event `0x72417e17`.
  - After each change: `crate::keymap::apply` (the mapper compiles at its next update), the tab rebuilt by the title,
    and 1.5 s after the last change `crate::keymap::save` (`keymappings.xml`, RDR2's `KeyMappings` layout, only the
    differences).
  - `keymapscreen::capturing()`: true while the page takes the keys (for `crate::menupointer`: no clicks then).
- The rows' pool: `0x5b03840` makes the settings rows' pool `[0x75277b8]` (elements of 0x90 bytes) at start with the
  size the game config gives (`0x50cef40`, pool `0xb74ae5dd`: 80, 96 or 128 in `gameconfig`). With the keyboard tab
  on, the size asked at `0x5b03878` is at least 640, so every named binding (about 350) gets its row in the one tab.
- Every read of the title's memory goes through `crate::memcheck` (cells, rows, sections, list, provider, pool, behaviours, messages, states,
  text entries) is checked first (`VirtualQuery`: committed, readable, not a guard page, inside one region), and
  every write is to an object whose class was checked, on its owner thread.

## Lines to look for

- `keymap screen: hooks placed (K3 cells of the Controls tab, K4 keyboard tab; build 1.0.2.1)` (`cells`, `tab`,
  `refresh`, `keyboard_and_mouse`, `keymap`). A `warn` `not build 1.0.2.1's code` names the function that differs.
- `keymap screen: the title's text entry class learnt`.
- K3: `keymap screen: K3 cell of the Controls tab: Espaço — PULAR | ...` (`pad`, `context`, `group`, `keys_from`,
  `rewritten`), the first 54 fills.
- K4: `keymap screen: K4 tab "keyboard mapping" registered last by the title's 0x23a5790`; `K4 the title's
  SETTINGS_CONTROLS_* labels ... looked up` (`found`); `K4 list of the keyboard tab built` (`sections`, `rows`,
  `visible`, `count`, `pool_used`); `K4 the keyboard tab is shown/left`; `K4 focused row` (`index`, `row`);
  `K4 press a key`; `K4 conflict ...`; `K4 key set` / `K4 key cleared` (`id`, `slot`, `key`, `keys`,
  `taken_from`); `K4 capture cancelled`; `K4 the settings rows' pool ... is made with room for every binding`
  (`config`, `size`); `K4 every binding back to its default keys by the title's restore flow`; `K4 the screen's restoreDefaultsHotkey
  seen`; `K4 the title's message for the keyboard tab` (`message`); `K4 the title's warning screen opened by
  restoreDefaultsHotkey's own activation` (`conflict`) or `... could not be opened` (`why`); `K4 conflict answered
  yes on the title's warning screen` / `... answered no`; `K4 crate::keymap::apply ...`; `K4 the tab was rebuilt by the title's
  0x239d1b0` (`focused_before`, `focused_after`: focus kept if equal); `K4 keymappings.xml written by
  crate::keymap`. `warn` `K4 the rows' pool is full` = the page stopped there (`made`, `used`).

- The page (06/12): `K4 button put in the Controls tab above PRÉVIA ... lock checks 0 (unlocked)` (`row`, `label`,
  `state` (not 1), `enabled` (1), `link`);
  `K4 the button's link (FlowOp at 0x230bbba): the page opens`; `K4 page opened by the title's 0x239d1b0`
  (`list_tab` = `0x36595ad0` our id, `rows`); `K4 list of the keyboard page built` (`sections`, `rows`);
  `K4 row label built (rich text: TEXTFORMAT TABSTOPS, a tab before each cell): "<TEXTFORMAT ...>Correr\t~INPUT_..."`
  (the first 4 rows, `cols`, `tabstops`: what the label says, to compare with the screen); `K4 the page's names`
  (`title_names`, `table`); `K4 back on the page (FlowOp link back at 0x230bbba)`; `K4 page closed`;
  `K4 page left: the screen shows another tab`. A `warn` `0x239fa00 did not make a Button row` or `the button's
  row is not the preview row` = no button.

## Open

- K3b (another agent): the keyboard picture in place of `CONTROLLER` (`platform.ttpf` #0).
- Whether the text field honours `TEXTFORMAT TABSTOPS` inside the title's own paragraph (B2), and the stops' units: the label log line and the screen decide; `b1` and `LARP_KEYMAP_TABSTOPS` without a rebuild.
- The page has no title of its own (RDR2's `PM_SCR_KEY_MAPPING`): the tab bar still says ESQUEMA DE CONTROLE.
- RDR2's cells (two boxed icon cells, `input_mapping_item`) need a prefab GTA VI does not have (none of the 1,166 has two icon cells in a settings row): a new prefab and list type, not built.
- The value column (both keys right-aligned, as RDR2): left in the label, measured reason below.
  - RDR2 (`RE\rdr2\RDR2_dump.exe`, string at file offset `0x3317b04`, next to `KMS_%s` and `cat_%u`): each slot of a
    mapping row is an input icon token `~%s|MappingIndex=%u,Device=%u~` (the live session saw
    `~INPUT_..._QUICKSELECT_THROWN|MappingIndex=0,Device=0~` in the screen's text, and per row a
    `uiInputMappingEventData` with `hasValidMapping`, `hasConflicts`, `Input_Icon`). The key is drawn by the icon
    system from the action's n-th mapping; it is neither a conversion nor a string `Value`.
  - GTA VI 1.0.2.1: no `MappingIndex` string in the executable (the token parameter is gone), the reader of the
    `~INPUT_...~` tokens is not located (G3), and key caps exist only through `crate::prompticons` (another agent's
    module, `LARP_PROMPT_ICONS=native`). No prefab of `ui_content.rpf` has a mapping row (`Input_Icon`,
    `MappingIndex`).
  - So RDR2's path needs the token parameter put back in the title's token reader and a slot choice in
    `0x1b4e4a0` (the prompts' source walk, `crate::prompticons`' ground); the two GTA VI paths read here (a
    conversion per row: the loaded collection and its insert are not found; a row class with a string `Value`: a
    parser structure of ours) are not RDR2's. Nothing is written into the title's conversions or classes.
- During a capture a click also goes through the menu cursor path (`crate::menucursor`/`crate::nativekbm`):
  `capturing()` is there for `crate::menupointer` to hold it.
- Whether the title turns `restoreDefaultsHotkey` on for this tab (`RestoreAllDefaultsEnabled`, computed by the
  provider): if not, the questions go on the row.
- Whether the rebuild keeps the focused row (`focused_before`/`focused_after`).

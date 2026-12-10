# Native keyboard and mouse (steps N1 and N2, build 1.0.2.1)

Architecture: `RE\ui\controles-nativos.md` (the keyboard and the mouse go into the title's own control system, as on
RDR2 PC; no keyboard-to-pad translation in the end). Study of the prompts: `RE\ui\mapeamento-teclas.md` §4, §7 K0.
Decompilations used: `RE\exe\dec-n2-nativo\`, `RE\exe\dec-e3-mapeamentos\`. Both switches are off by default, and
every hook compares build 1.0.2.1's code bytes first (another build: a `warn` line and no hook). GPL-3.0, like the
other input modules (mouse handling ported from Darner, TrustNo1).

| Switch | Module | What it does |
|---|---|---|
| `LARP_PROMPT_PROBE=1` | `crates/larp-hle/src/promptprobe.rs` | N1, log only: the action, contexts, strings and icons of each prompt the title builds. |
| `LARP_NATIVE_KBM=1` | `crates/larp-hle/src/nativekbm.rs` | N2: the engine's keyboard+mouse device attached to the input mapper beside the pad. |
| `LARP_NATIVE_KBM_MOUSE=1` | same | N2, with the above: the device sends the real mouse (cursor, deltas, buttons, wheel). |
| `LARP_NATIVE_KBM_AS_PAD=1` | same | N2, with the above: the device's events carry the pad's device index (device in use stays the pad). |
| `LARP_NATIVE_MOUSE_LOOK=1` | `crates/larp-hle/src/mouselook.rs` (+ `menumappings.rs`, `nativekbm.rs`) | The camera's mouse branch put back (RDR2 PC's formula), see the last section. |

`tools\jogar-larp-nativo.bat` runs `target-nativo\release\larp.exe` with the cursor switches of
`jogar-larp-cursor.bat` plus `LARP_PROMPT_PROBE=1` and `LARP_NATIVE_KBM=1`; log `logs\play-nativo.log`.
`tools\jogar-larp-mouselook.bat` runs `target-mouselook\release\larp.exe` with the same switches plus
`LARP_NATIVE_KBM_MOUSE=1` and `LARP_NATIVE_MOUSE_LOOK=1`; log `logs\play-mouselook.log`.
`tools\jogar-larp-mousesens.bat` is the same with `target-mousesens3\release\larp.exe` (sensitivity from the
game's own settings, no `LARP_MOUSE_LOOK_SENS`); log `logs\play-mousesens.log`.

## N1: what the prompt probe captures

Read in the binary [B]:

- A prompt keeps **actions**, as pairs `{u16 id, u8 user}` (`prompt + 0x6c`, count `+0x84`). The text builders
  `0xbb75b0` (prompts: menu footers, interaction options, world prompts) and `0xb1ea80` call `0xbb77e0` for each pair,
  which returns the u32 at `+0x128` of the 0x160-byte record `[0xab77bd8] + id * 0x160`; the builder writes it into
  the text as a token (`"%s%s0x%08x"`, `INPUT`, `HC_`). Other callers of `0xbb77e0`: `0x47e480`, `0x2261000`,
  `0x4517c10`.
- At draw time the pair's compiled sources are walked (`0x1b4e450` -> `0x1b4e4a0`) and each parameter becomes an
  icon number (`0x1b4e7c0`, table `0x619d170`; only `PAD_*` give one). `0x1b4e3d0(id, user, list, 1)` does the whole
  lookup for one pair.

What is logged:

- `prompt probe: the title builds a prompt with this action`: `action` (the `INPUT_*` name by `hash`, both joaat
  forms; else by `id` as an index of the action enum, marked so), `hash`, `id`, `id_as_index`, `user`, `builder`
  (`prompt text (0xbb75b0)`, `prompt text 2 (0xb1ea80)`, or the caller's address), `callers`, `contexts` (the
  context on top of each of the title's context slots, e.g. `InteractionLockOn(0xbf0250a2)`,
  `FrontendMenu(0x4418df2d)`), `switched` (the last `0x1baf210` context, e.g. `OnFoot`), the prompt's three strings
  `text_a`/`text_b`/`text_c` and `style` (only from `0xbb75b0`). The first 3 lines per (action, builder).
- `prompt probe: the icons the title picks for the action (0x1b4e3d0)`: the icon numbers, with the pad button each
  stands for (`30=A (PAD_RDOWN)`, `31=B (PAD_RRIGHT)`, `32=X`, `33=Y`...), looked up on the next mapper update.
- Every ~5 s: `prompt probe: prompt actions built in the last ~5 s` (`calls`, `actions`, `top` = `INPUT_*=count`).

Open [I], the run says: whether `hash` is the action's hash (then `action` is a name without "by id") or `id` is the
action index; where the interaction options come from (no `INPUT_*` in `interactionpersistencemappings`,
`PedTargetScoringData`, `prompts.xml`: the scripts register them as prompts, so they should show up here with
`InteractionLockOn` on top).

## N2: how the device is attached

Read in the binary [B]:

- The device `0x9ab1bc0` (vtable `0x65f2100`) is updated every frame by `0xa1c260` (under the input lock
  `0x7451410`): the GameInput keyboards are read into a 256-byte key table (`0x43a1c30`, halves at `0x9ab17e8`), then
  the update `0x5457890` sends `0x43a1890(device, key, down)` for every changed key (`{key << 8 | device index, 7 or
  11, 0, 1.0 or 0}`) to the listeners of the device. Its mouse part is constants (`CURSOR_X/Y` = 0 times the scale,
  `MOUSE_X/Y` 0, wheel 0), sent only when they change: never after the first. No mouse button is sent. The update
  does not call `0x5239a60` (`LARP_MENU_CURSOR`'s routine), which only answers the value function `0x52399b0`.
- `0x41c9310(device index)` is the title's attach (used by `0x2232bb0` for the user's pad): if the device is in none
  of the mapper's 8 slots (`0xab7a0c0 + i * 0x30`), it takes the first free one, sets the listener `0x41c94d0` with
  the mapper `0xab77b90` as context, and `0x5bd9c70` links the node into the device and sends one snapshot (the keys
  down at that moment, through `0x52399b0`). It detaches nothing; the mapper evaluates actions against every attached
  device (`0x74a3b0` copies the 8 slot bytes). So a 2nd device beside the pad is the engine's own layout.

What the layer does:

- A detour on the mapper update `0x41cb8e0` (only caller `0x2232ff0`, under the input lock, as the title's attach):
  once the pad is in slot 0, `0x41c9310` with the device's index (`0x54579f0`); the node gets a counting function of
  ours that forwards each event to `0x41c94d0` unchanged. The pad's node gets one too (counting only).
- A detour on `0x5457890`: counts the device updates; with `LARP_NATIVE_KBM_MOUSE=1` it does the update itself (same
  key loop, then the real mouse through the title's senders `0x43a1890`/`0xa75a50`), and `LARP_MENU_MAPPINGS` stops
  queueing its own mouse events. Without it `LARP_MENU_MAPPINGS` keeps its mouse (the device sends none).
- The virtual pad's key binds stay (step N5): a key bound in `controls.ini` reaches the mapper twice (`KEY_*` from
  the device, `PAD_*` from the virtual pad); the log counts it.

Note for the cursor probe: `LARP_CURSOR_PROBE` (`0x52399b0`) only sees the attach snapshot (keys held at that
moment), not the per-frame events, which do not go through `0x52399b0`. The per-frame proof is `key_events` in the
summary below.

### Lines to look for

- At start: `native kbm: tick placed in the input mapper's update`, `native kbm: hooks placed (LARP_NATIVE_KBM=1)`,
  `prompt probe: hooks placed (LARP_PROMPT_PROBE=1)`. A `warn` `not build 1.0.2.1's code` = nothing hooked.
- `native kbm: not attached yet` (`reason`: device not made yet, not in the list, pad not in slot 0), then
  `native kbm: keyboard+mouse device attached to the input mapper beside the pad` with `slot` (expected 1),
  `device`, `pad_device`, `slots`, `device_listeners`, `keyboards` (GameInput keyboards the title has: must be 1 or
  more, else no key table). A `warn` `... is not attached (gave up)` says why.
- `native kbm: the pad's events are counted too (slot 0 ...)`.
- `native kbm: KEY_* event from the keyboard+mouse device to the mapper` (first 12: `key`, `flags` 0x7 pressed /
  0xb released, `virtual_pad_bind`).
- `native kbm: the same key reached the mapper by both paths` (`key`, `pad`, `apart_ms`).
- `native kbm: the title's device in use changed` (`kind` = `keyboard+mouse` / `pad (mapper slot 0)`): the title
  follows this byte for its icons (`0x85ea30`); with keyboard+mouse the prompts may lose their pad icons (the console
  build has no key icons). `LARP_NATIVE_KBM_AS_PAD=1` keeps the pad.
- `native kbm: the mapper dropped an event ...` (`warn`): the mapper's per-frame source-type filter.
- Every ~5 s `native kbm: the last ~5 s`: `device_updates` (about one per frame), `key_events`, `key_presses`,
  `mouse_events`, `cursor_events`, `dropped`, `pad_events`, `both_paths`, `keys_seen`, `keys_also_virtual_pad`,
  `keys_down_now`, `keyboards`, `in_use`, `last_input`, `update_ours`, `mouse_sent`.
- With `LARP_NATIVE_KBM_MOUSE=1`: `native kbm: the device's update is ours ...` and `menu mappings: the
  keyboard+mouse device delivers the mouse ...`.

## Mouse look: the camera's mouse branch (`LARP_NATIVE_MOUSE_LOOK=1`)

Studies: `RE\ui\mouse-camera-nativa.md` (GTA VI, what is left) and `RE\ui\mouse-camera-rdr2.md` (RDR2 PC, the
template). Needs `LARP_MENU_MAPPINGS=1`, `LARP_NATIVE_KBM=1` and `LARP_NATIVE_KBM_MOUSE=1`; refused with
`LARP_MOUSE_CAMERA=direct`.

What RDR2 PC has and the console build lost [B]:

- The device sends `MOUSE_X/Y` = the frame's Raw Input counts times 1/127 (`0x263b7b8`), only when the value changes.
- The look-around helper `0x3f87a4` picks a branch every frame by the class of the source key of `INPUT_LOOK_LR`
  or `INPUT_LOOK_UD` (`0x4162b0`: `key & 0x0ff00000` = 0 keyboard, 0x100000 mouse, 0x200000 cursor -> mouse).
- The mouse branch `0x395e18` reads the actions uncut and does, per axis,
  `delta_rad = -value * (speed_min + (speed_max - speed_min) * t) * 0.0174533 * (1/60)`, heading speeds
  250..1080.6 deg/s, pitch 190..820 deg/s, `t = slider * 0.05` (slider 0..20). The 1/60 is a constant, not the frame
  time: one count is one fixed angle at any fps. No dead zone, curve, acceleration or damping.
- Inversion is data: `inverted.meta` / `noninverted.meta` flip the `MOUSE_Y` mapping.

In GTA VI 1.0.2.1 only the stick branch is left: `0xa050a0` (the look node of both look cameras; damping
`0xa055f0`, curve/acceleration with the frame time `0xa05220`), and `0x501bc80` cuts the action to [-1, 1].

What the layer puts back:

1. `menumappings.rs`: after each compile, `INPUT_LOOK_LR` <- `MOUSE_X`, `INPUT_LOOK_UD` <- `MOUSE_Y` (sequence
   `NONZERO`), each with the flags of the stick axis the layout has active for that action (`PAD_RX/RY`, else the
   southpaw `PAD_LX/LY`; read in the root's source and named-source maps): 2 = whole axis, 3 = whole axis inverted.
   So the game's invert option applies as on RDR2.
2. `nativekbm.rs`: in the mapper's tick, the counts since the last update, summed, go out once as `MOUSE_X/Y` (times
   1/127) by the device's own sender `0xa75a50` (sends only on change: one 0 at the first update without motion).
   The device update no longer sends `MOUSE_X/Y` itself.
3. `mouselook.rs`: a detour on `0xa050a0`. The node reads both look actions by their handles (`0xab7a338`,
   `0xab7a33c`) with the title's uncut reader `0x4db8640` (the context's disabling applies, the [-1, 1] cut does not)
   and the source key of entry 0. If one of the two keys is of the keyboard/mouse/cursor class, the node's output
   `[node + 0x40]` gets RDR2's formula, the node's stick state (`+0x50`, `+0x80..+0x8c`) is zeroed and the title's
   code is skipped; each node takes one mapper update's value once. Else the title's code runs. The title's
   multipliers after the node (`[block + 0x20]`, zoom `[block + 0x30]`) stay.
4. `gameinput\mouse.rs`: the mouse no longer moves the virtual pad's right stick (I/J/K/L still do).

Sensitivity: the title's own settings (next section). `LARP_MOUSE_LOOK_SENS` (slider 0..20) and
`LARP_MOUSE_LOOK_SENS_Y` (vertical only) only override them for debugging; `LARP_MOUSE_LOOK_INVERT_X/Y` flip on
top of the game's invert option.

Open [I]: RDR2 blends to `mouseAimSensitivity` with a spring; here the aim pair is taken while `INPUT_AIM` is past
half (the zoom `[block + 0x30]` still scales); RDR2's camera files may override the speeds per camera; whether GTA VI's normal
layout is flags 2 for `PAD_RY` (if the vertical comes out inverted with the option off, the sign of the pad device
differs: `LARP_MOUSE_LOOK_INVERT_Y=1`); `INPUT_VEH_GUN_*`, the weapon wheel (`INPUT_RADIAL_MENU_NAV_*`, which now
gets no mouse) and other cameras that do not go through `0xa050a0`.

### Lines to look for

- `mouse look: hook placed on the look node` (`unit`, `sens_override`, `invert_x/y`, `aim_action`, `view_state`); a `warn`
  `needs the native mouse path` or `not build 1.0.2.1's code` = nothing placed, the mouse stays on the stick.
- `mouse look: invert from the title's set` per look action (`flags` 2 or 3, `from` = `PAD_RX`/`PAD_RY`), then
  `menu mappings: mapping added` for `INPUT_LOOK_LR`/`UD` with `source=INVALID_SOURCE -> MOUSE_X`/`MOUSE_Y`.
- `mouse look: first look input from the mouse` (node, block, `lr_source`/`ud_source` and keys, values, the node's
  own input `channel_x/y`, `heading`, `pitch`).
- Every ~5 s `mouse look: the last ~5 s`: `counts_x/y` sent, `updates`, `events`, `zeros`, `max_value`,
  `angle_x/y_rad` and `_deg` given by the node, `mouse_calls`, `pad_calls`, `mixed_calls`, `repeat_calls` (node
  called twice in one mapper update), `nodes`, current `lr_source`/`ud_source` and values, `channel_gap` (largest
  difference between the node's input and the cut action value: 0 = the look channels are these actions),
  `zoom_x/y`, `mult_x/y`.
- `warn` `mouse look: mouse counts were sent but INPUT_LOOK_LR/UD never had MOUSE_X/Y as their source`.
- Check: `-angle_x_rad / counts_x` = `rad_per_count_x` (of the `sensitivity applied` line; 1.524e-3 at t 0.5) whatever the mouse speed.

## Mouse sensitivity: the title's own settings (`crates/larp-hle/src/mousesens.rs`)

Placed by `mouselook.rs` with `LARP_NATIVE_MOUSE_LOOK=1`. GPL-3.0, like the other input modules. Read in build
1.0.2.1 [B], every code and data byte compared first:

- The console build kept RDR2's mouse settings, split per axis. The settings block (0x6F8 bytes, parser structure
  `0x35087c61`) has `profile` at +0x10, `profile.controls` at +0x140 (block +0x150), and in it `thirdPerson`
  (+0x28, block +0x178, structure `0x9179352e`) and `firstPerson` (+0x68, block +0x1b8, structure `0x4c66f07b`),
  each with 11 u32 members (offsets in the headers `0x6c33b48`/`0x6c338a8`):

| member | 3rd person | 1st person | range, default |
|---|---|---|---|
| `look{Horizontal,Vertical}Sensitivity`, `aim{Horizontal,Vertical}Sensitivity`, `lookAcceleration`, `aimAcceleration` (pad) | +0x188..+0x19c | +0x1c8..+0x1dc | 0..14, 7 |
| `mouseHorizontalLookSensitivity` | **+0x1a0** | **+0x1e0** | 0..20, 5 |
| `mouseVerticalLookSensitivity` | **+0x1a4** | **+0x1e4** | 0..20, 5 |
| `mouseAimHorizontalSensitivity` | **+0x1a8** | **+0x1e8** | 0..20, 5 |
| `mouseAimVerticalSensitivity` | **+0x1ac** | **+0x1ec** | 0..20, 5 |
| `0xe08766ba` (name not found) | +0x1b0 | +0x1f0 | 0..3 (enum) |

- Each mouse member has its settings row item (label/description keys `0x1ceb2258`/`0x40756049`,
  `0xa3e80da6`/`0x0a181927`, `0x28d06033`/`0xcd5e3071`, `0x7ce2d397`/`0x156cb7a1`, integer range 0..20, items
  `0x6c33918..0x6c33930` and `0x6c33678..0x6c33690`), in the "Controls" tab (category `0x85556c49`, sections third
  and first person, next to the pad rows).
- **What hides them** [B]: the item component `0x98cbba0`, `{u8 id1, u8 want1, u8 id2, u8 want2}`. The row state
  `0x23a36d0` (row vtable slot 8) asks the settings manager's conditions (`vt+0xf8` = `0x2243190(manager, id,
  block)`): `row + 0x38` = 2 (hidden) when condition `id2` is not `want2`, 1 (disabled) when `id1` is not `want1`,
  else 0; `0x23a3870` publishes `Enabled` (`row + 0x39`, joaat `"Enabled"`) = state != 1 and `CanRestoreDefault`
  (`row + 0x3a`) = not disabled-marked and not at the default (row structure `0xd34f57db`: `Name` +0x1c,
  `Description` +0x20, `Enabled` +0x39, `CanRestoreDefault` +0x3a). The values:

| rows | `0x98cbba0` | shown when |
|---|---|---|
| 3rd person pad rows (`0x6c338e8..0x6c33910`, `0x6c33938`) | `00 00 05 00` | condition 5 = 0 |
| 3rd person mouse rows (`0x6c33918..0x6c33930`) | `00 00 05 01` | condition 5 = 1 |
| every 1st person row (`0x6c33648..0x6c33698`) | `00 00 1d 01` | condition 0x1d = 1 |

  So condition 5 swaps the pad rows for the mouse rows: it is "keyboard+mouse in use" [I, from the two
  complementary sets]. In the console build the table of `0x2243190` (`0x674c4bc`) sends both 5 and 0x1d straight
  to its "false" end (`0x22433b7`): the mouse rows and the whole first-person section are hidden; every other
  condition reads the block or the title's state.
- The component `0x98d5440` (`0xc8185479`, written to `row + 0x28`) is not a hiding mark: `0x239b600` (focus change,
  `0x239b480`) publishes it as the screen's `TipText` (provider `+0x1b78`, joaat `"TipText"`) when the focused row
  is disabled (state 1). The mouse rows are never disabled (`id1` = 0, which `0x2243190` answers 0 = `want1`).
- The profile is written and read whole by the parser: `0x2243850` (from the manager's update, object
  `manager + 0xc98`) -> `0x2243c20` -> `0x2243e90` -> `0x407c6a0`, and `0x22451f0` -> `0x40795f0`, both with the
  profile's structure (`0x2244090`, global `0x6c38df8`, `0x8c1c3948`); `0x22437a0` walks the whole block's structure
  (`0x6c38ee8`, `0x35087c61`). The mouse members' records have the same type (6) and flags (`0x0001`) as the pad
  ones, so they are saved like them.
- The default 5 is the parser's (`record + 0x24`); RDR2's sliders read 5 in the live session too (both 0..20).
- The camera's settings listener `0x5936670(target, old, new block)` (on the camera control object `0xa945078`)
  copies the pad members and `1 / max` of each (`0x1c477b0` = the item's range maximum); the camera uses
  `t = value * (1 / max)`, cut to [0, 1] (`0x9f10b0`). The mouse members are not copied any more.
- Look or aim is chosen by the camera, not by the player's state: `0x9f10b0(helper)` (each step of a camera control
  helper, `0x9f1060`) walks the helper's metadata entries (`[helper + 0x48]`, list `+0x18`, count `+0x20`, type
  `+8`, jump table `0x67653bc`): type 0 applies the look pair (`0x9f125d`), type 2 the aim pair (`0x9f139d`), each
  through `0x9f1890` into the helper's speeds (`+0x80`, `+0x110`, `+0x130`).

What the layer does (no screen of its own; the rows, the values and their saving are the title's):

1. A detour on the listener `0x5936670`: before the title's code, the eight mouse members of the block being applied
   are read, each with its maximum from the title's `0x1c477b0`.
2. A detour on the conditions `0x2243190`: condition 5 answers whether the engine's keyboard+mouse device attached by
   `nativekbm.rs` is the title's device in use (`[0xab7b114]` device byte, what `0x85ea30` follows for the icons);
   condition 0x1d whether the title's first-person view is reachable (`firstperson.rs`, the layer's option, [I]: the
   name of 0x1d is not in the binary). Every other condition is the title's. The title's own rows then show: third
   person mouse rows while the keyboard+mouse is in use (pad rows when the pad is), first-person section with the
   option on. (With `LARP_NATIVE_KBM_AS_PAD=1` the device in use stays the pad: no mouse rows.)
3. A detour on the camera step `0x9f10b0`: the pair the helper's metadata applies last (type 0 look, 2 aim) and the
   frame are kept; the mouse branch takes the aim pair when the camera stepped in the last 2 frames applies it, as
   the pad path does (`INPUT_AIM` past 0.5 only when no camera step was seen).
4. `mouselook.rs`: `t = value / max` (the title's pad formula; with max 20 it is RDR2's `slider * 0.05`) for the
   horizontal and the vertical separately, into RDR2's speeds (250..1080.6 and 190..820 deg/s); in the first-person
   view (the title's view mode 2, accessor `0x5073c20`, the one `firstperson.rs` uses) the `firstPerson` members.
5. A detour on the row state `0x23a36d0` logs each mouse row's state (shown / disabled / hidden).
6. `mousesens::own_text(key)` / `TEXT_KEYS`: the rows' texts (RDR2's names, per axis, English/Portuguese) for the
   title's text lookup when no database of the console build has them. Not wired: the lookup `0x37580d0` is
   detoured by `graphicsmenu.rs`, which has to call it.

Invert: GTA VI has no `invertMouseLook` member. The game's own invert option reaches the mouse through the
mapping flags (as RDR2, where the invert setting picks the mapping file); a separate mouse invert would need a new
member and stays the debug variable `LARP_MOUSE_LOOK_INVERT_X/Y`.

### Lines to look for

- `mouse sens: hooks:` with `listener`, `conditions`, `rows_log`, `camera_pair` (each true when placed) and the eight
  members' block offsets. Each hook is checked on its own, on constant bytes only: the code after the prologue, the
  prologue (a `jmp` there = `already detoured by another hook`, that hook left out), the jump table entries resolved
  to their targets (`table + i32`), the .data records without the fields the title fills at start. A `warn` names
  the one left out; the others still go in.
- `mouse sens: values read from the title's settings block (camera listener 0x5936670)`: `name=value/max (t ..)`
  for the eight; later `values changed in` after a change in the menu. Nothing changes after moving a mouse row:
  the menu did not commit it (or the row is not the title's).
- `mouse sens: the settings condition 5 (keyboard+mouse in use) is true` (and `false` when the pad is used again);
  `... 0x1d (first-person section) is ...`.
- `mouse sens: the title's native row ...` (`label`, `desc`, `texts_of_item`, `tip`, `state` = shown / hidden,
  `value`, `rows`): one line per row, state and value. With the keyboard+mouse in use the four third-person mouse
  rows must say `shown`.
- `mouse sens: the camera the title stepped uses its aim|look sensitivity pair (0x9f10b0 metadata entry type 2|0)`.
- `mouse look: sensitivity applied to the camera` (`aiming`, `aim_from`, `first_person`, `setting`, `value_x/y`,
  `t_x/y`, `rad_per_count_x/y`, `source`): on every change of state or value.
- The 5 s summary `mouse look: the last ~5 s` has `sens=` (person, look/aim, values, t, source).

## N6: prompts show the key of their action (`LARP_PROMPT_ICONS=native`)

Study: `RE\ui\mapeamento-teclas.md` §4 and §7 K2. Modules: `crates/larp-hle/src/prompticons.rs` (the title picks
the icon) and `crates/larp-game/src/prompts/native.rs` + `prompts.rs` (the icons in the movie). Launcher:
`tools\jogar-larp-avisos.bat` (`target-avisos\release\larp.exe`, the switches of `jogar-larp-nativo.bat` plus
`LARP_NATIVE_KEYMAP=1` and the three below; log `logs\play-avisos.log`).

| Switch | Values | What it does |
|---|---|---|
| `LARP_PROMPT_ICONS` | `native` / off | Icons of their own for every `KEY_*`/`MOUSE_*` source in the icon movie, and the hooks below. The pad icons keep the pad's pictures (Xbox; PlayStation when `LARP_PROMPTS` picks it): no key caps on pad buttons. |
| `LARP_PROMPT_DEVICE` | `auto` (default), `kbm`, `pad` | Which device the prompts follow. `auto` = the title's device in use. |
| `LARP_PROMPT_KEYS_FALLBACK` | `virtual` (default), `pad` | An action with no key source, with the keyboard in use: the key the keyboard's stand-in pad binds to that button (only while it binds keys: not after N5, `keymap::pad_keys_off`), or the pad's button. |

Read in the binary [B]:

- `0x1b4e3d0(id, user, list, flag)` gives an action's icons: its compiled sources are walked by `0x1b4e4a0(sources,
  list, flag)` (also reached from `0x22d97d0`/`0x22d98a0` by action index and from `0x22d9ce0`). Sources: count at
  `+4`, items at `[+8]`, 12 bytes `{param, param2 (0xf000 = none), flags (4 = no icon)}`. Each item's parameter goes
  through `0x1b4e7c0` (a 0x67-byte leaf): only `PAD_*` get an icon (`0x619d170`); `KEY_*`/`MOUSE_*` get -1. The list
  has room for 6 icons (`+0x18` = count) and no bound check.
- `0x2a52d80` makes each icon by the class name `platform_xbsx.input_icons.Main_Button_%d`, without a range check.
- The icon movie (`scaleform_platform_xbsx.rpf/input_icons.gfx`, AS3) has 38 icons: per icon a sprite, an
  `ExportAssets` and a `SymbolClass` entry, and a `DoABC` class `Main_Button_<n> extends mx.core.SpriteAsset` with
  empty bodies and its own script and protected namespace.
- The device in use: `[0xab7b114]` = `{param << 8 | device}` of the last input; `param & 0xf000` = 0 (key), 0x1000
  (mouse), 0x2000 (cursor), 0x3000 (pad).

What is built:

- The movie: when the icon movie is handed over, after the style, one icon per key/mouse source with a label
  (`prompts::native_label`): `Main_Button_<0x100 + VK>` (keys, 0x00..0xff; `KEY_ESC_GAME` 0xe8 = Esc) and
  `Main_Button_<0x200 + n>` (`MOUSE_LEFT` + n; `MOUSE_X/Y` = the mouse moved): a white cap and a black label (the key
  caps' drawing; mouse pictures from `prompts/mouse.rs`), a sprite placing them as icon 30's sprite does, both
  table entries, and a class copied from `Main_Button_30` (instance, class, script, three bodies; names, class index
  and protected namespace changed). On the 1.0.2.1 movie: 113 icons, 28 KB -> 88 KB.
- `0x1b4e3d0` (detour) notes the action for the thread; `0x1b4e4a0` (detour) decides the device and, with the
  keyboard, picks the action's key source (an item whose `param` is a `KEY_*`/`MOUSE_*` the movie has; the first slot
  of `crate::keymap`'s table for the action first, read once at install); `0x1b4e7c0` (detour) gives that source its
  icon and -1 to the action's `PAD_*` items. With the pad, the title's answer is returned untouched. Never more icons
  than the list's room, never one icon twice.

### Lines to look for

- `prompts: native key and mouse icons added to the icon movie (LARP_PROMPT_ICONS=native; ...)` (`icons`, `bytes`)
  and `prompts: the title loads the icon movie with its pad pictures`. A `warn` `native key icons not added` = the
  movie was not the expected one (the `why` says what): the prompts keep the pad's icons.
- `prompt icons: hooks placed (LARP_PROMPT_ICONS=native)` (`device`, `host_pad`, `actions_with_key_order`,
  `fallback`).
- `prompt icons: the device the prompts follow changed ([0xab7b114], the title's device in use)` (`device`, `why`,
  `last_input`, `source`): pressing a key -> `keyboard+mouse`; a button of a real pad -> `pad`.
- `prompt icons: action -> source -> icon drawn`, once per (action, device, icons): `action` (by hash, else by id as
  an enum index), `device`, `source` (`KEY_ESCAPE (the action's key source)`, or `PAD_RRIGHT (no key source: the
  stand-in pad's key KEY_R)`), `drawn` (`KEY_ESCAPE -> 0x11b (key cap Esc, Main_Button_283)`, `PAD_RRIGHT -> none
  (pad icon dropped)`, `PAD_RRIGHT -> 31 (title's pad icon)`), `sources`, `callers`. With `LARP_PROMPT_PROBE=1` the
  probe's lines give the prompt (text, context) -> action half of the chain.
- Every ~5 s: `prompt icons: the last ~5 s` (`walks`, `keyboard_walks`, `native_key_icons`, `pad_icons_dropped`,
  `stand_in_pad_keys`, `device`).

Expected: pause footer `VOLTAR (ESC)` (`INPUT_FRONTEND_CANCEL` -> `KEY_ESCAPE`, icon 0x11b), photo mode `(F6)` when
the keymap gives F6 (`KEY_F6` -> 0x175), locked on a person `CUMPRIMENTAR (R)` / `ZOMBAR (F)` (`INPUT_INTERACT_LOCKON_*`
-> `KEY_R` 0x152 / `KEY_F` 0x146); a pad button pressed -> the same prompts with the pad's buttons.

Combined icons (keys of one axis in one cap, as the pad's D-pad pair icons 10/11 of `0x22d9860`):
`Main_Button_<0x300 + n>` for the arrows (cross, left-right, up-down), WASD (cross, A D, W S), the mouse moved
(`MOUSE_X` + `MOUSE_Y`, one picture) and every axis of `crate::keymap`'s table (its slots' keys in the order up,
left, down, right; `prompts::use_native_combos`). [B] `0x22d6f00` gives a combined class only to `PAD_LUP` ..
`PAD_LLEFT`, so an item of two keys goes to the icon function for both parameters; `0x22d9860` (only caller
`0x1b4e590`) is detoured: with the keyboard and a key (or the stand-in pad's keys) to show it returns -1, and the
pad pair goes through `0x1b4e7c0` (dropped). When two or more of an action's key sources form a drawn combined icon,
that icon is shown once and the other keys none. On the 1.0.2.1 movie: 121 icons, 93 KB.

The device in use (`crates/larp-hle/src/lastinput.rs`, with `LARP_NATIVE_KBM=1` unless `LARP_LAST_INPUT=0`):
[B] the console build writes the input system's last input `[0x9ab14c0]` once (`0x439e080`: `0xf000ff`) and never
per event; `0x2232ff0` copies it to `[0xab7b114]` each frame and `0x4a90f0` keeps the previous one when it is not
valid; `0x2232bb0` -> `0x5935350` sets `{PAD_LUP << 8 | pad}` on attaching the pad. So the device in use was the pad
for good. The PC update is put back: a detour on the mapper's listener `0x41c94d0` writes each real input's
`{param << 8 | device}` (key/button pressed, mouse moved/turned, stick/trigger past half) to `[0x9ab14c0]`; keys and
the mouse carry the keyboard+mouse device's byte (as `nativekbm::keyboard_mouse_in_use` and `keyboard_art` read
it). A pad input counts only from a real pad: a host pad pressed in the last 0.3 s (`gameinput::host_pad_recent`),
or the stand-in pad can no longer echo the keyboard/mouse (N5 `keymap::pad_keys_off`, the device's mouse, the
camera's mouse branch). Without a host pad at start, `[0x9ab14c0]` is set to the keyboard+mouse device once it is
attached. Line: `last input: the title's device in use follows real input ([0x9ab14c0] -> [0xab7b114] next update)`
(`source`, `device`, `why`, `echoes_ignored`); then `native kbm: the title's device in use changed` and `prompt
icons: the device the prompts follow changed`.

Open [I], only the run says: whether Scaleform makes the new classes (the line `prompt icons: action -> source ->
icon drawn` says `on_screen=the key cap must show; an empty space there = Scaleform did not make the class`).

## N3 + N5: keyboard and mouse by action in the title's mapper (`LARP_NATIVE_KEYMAP=1`)

Module `crates/larp-hle/src/keymap.rs` (table, user file, conflicts, API), injection in `menumappings.rs`, Esc and logs
in `nativekbm.rs`, the virtual pad in `modules/gameinput/mouse.rs`. Needs `LARP_NATIVE_KBM=1` (the keys reach the
mapper by the engine's own keyboard device); `LARP_MENU_MAPPINGS` is not needed (the compile hook is placed for the
keys alone). With `LARP_NATIVE_KEYMAP=1`, `LARP_NATIVE_KBM_MOUSE` is on by default (`=0` turns it off): the mouse
buttons and the wheel are sources of the actions too. `tools\jogar-larp-teclado.bat` runs
`target-teclado2\release\larp.exe` with the switches of `jogar-larp-nativo.bat` plus `LARP_NATIVE_KEYMAP=1`,
`LARP_NATIVE_KBM_MOUSE=1` and `LARP_NATIVE_MOUSE_LOOK=1` (the camera's mouse branch, `mouselook.rs`); log
`logs\play-teclado.log`.

### The table (`crates/larp-hle/src/keymap_default.tsv`)

Made by `RE\ui\scripts\gerar-keymap.py` (reads the title's control data `gta6-control-mapeamentos.res.xml` and contexts
`gta6-control-contextos.res.xml`, the lower-case action hashes of the exe's table at `.rdata 0x6191240` for the actions
without a name, and the RDR2 PC QWERTY keys by action; the table is ours, not a copy). 913 bindings (every action of
the enum but `INPUT_CURSOR_*` and `INPUT_LOOK_LR/UD`, the mouse's; axis actions one binding per stick direction),
671 with keys. Columns: group, id, key 1, key 2, origin, pad source, groups, note, `rdr2` (1 = the key follows RDR2
PC), own contexts (hashes of the title's contexts that have the action as their own).

- id: `INPUT_JUMP`; `INPUT_MOVE_UD:UP` = the key pushes the left stick up; `0x1234ABCD` = a GTA VI action without a
  known name (its lower-case hash, what the data uses).
- origin: `rdr2` (278: the RDR2 PC key of the action of the same name: E enters/leaves vehicles, F melee, R
  pick up/positive prompts, Q cover, Ctrl crouch, mouse left/right attack/aim, wheel weapons), `gta6` (83: our
  choice, the reason in the note: Space jumps and Shift sprints as asked, Esc/Backspace back in menus, Esc pause in
  the game, W/S accelerate/brake, GTA V PC keys for aircraft, bicycle, submarine, parachute, radio, phone, weapon
  slots 1..9, sniper zoom, special ability), `stick` (77: actions on the left stick without RDR2 key: WASD by
  direction), `papel` (233: actions without RDR2 key, most without a name: the key of the pad button they are on in
  that group; in the game groups a fixed role table of the GTA VI EXPERIMENTAL layout: A Space, X Shift (runs,
  measured), B Ctrl, Y E, RB Q, LB Tab, RT left button, LT right button, R3 C, L3 Shift, D-pad up arrow up, View M,
  Start Esc; in a vehicle A Space, Y E, RT W, LT S, R3 C, View M, Start Esc), `-` (242: none, below).
- Sticks: the engine's sticks are +1 to the right and DOWN. Static evidence (the data, sets of the layouts, no
  invert option): `INPUT_FRONTEND_NAV_DOWN` and `INPUT_GAME_MENU_STICK_DOWN` are the positive half of `PAD_LY`
  (flags 0), `INPUT_FRONTEND_NAV_UP`/`GAME_MENU_STICK_UP` the negative half (flags 1), `INPUT_SCRIPT_LEFT_AXIS_Y` is
  `PAD_LY` whole (2: up = -1 as GTA V's scripts read it), `INPUT_MOVE_LR` `PAD_LX` whole (2), and `INPUT_MOVE_UD` has
  option sets with `PAD_LY` flags 2 and 3. A direction's flags are computed at each injection from the action's active
  pad mapping (`0xee9030`: bit 0 inverts, then without bit 1 `max(0, v)`; a key gives 1: flags 0 for +1, 3 for -1).
  With the title's flags 2 on `MOVE_UD`, W gives -1 = what the stick pushed up gives.
- Sequences: each mapping takes the sequence(s) of the title's own mappings of the action (hold, double press...),
  `NONZERO` when it has none.
- Esc: the bindings of Esc on the pause (`INPUT_FRONTEND_PAUSE` and `INPUT_FRONTEND_PAUSE_ALTERNATE`: which one the
  GTA VI opens the pause with is not known, so both; and every action on the pad's Start) go in as the unassigned key
  `0xE8`; `nativekbm` sends Esc as `0xE8` when pressed with no menu context on, as `KEY_ESCAPE` otherwise
  (`INPUT_FRONTEND_CANCEL`/`INPUT_GAME_MENU_CANCEL`: back one screen; at the root the menu's cancel closes it). The
  release goes where the press went.
- Mouse keys go in only with the device's mouse (`LARP_NATIVE_KBM_MOUSE`, on by default here); without it their slots
  are `INVALID_SOURCE` and the virtual pad keeps the mouse buttons.

### Conflicts: real and apparent

A pair is a REAL conflict when the two bindings share a key (as it reaches the mapper), are on different pad buttons,
and a context of the title has both actions as its own (they are on together). It is apparent (the file
`RE\ui\controles-rdr2-dados\keymap-conflitos.txt` lists every pair with the reason) when: no context has both
(5,263 pairs), RDR2 PC has both on the key (the prompt keys E/R/F...; 144), other vehicle kinds (car/boat/aircraft/
bicycle/submarine actions, the game reads the current vehicle's; 7), a script or minigame action (26), the walking
stick and a trigger (W walks and accelerates, as GTA V PC; 12), both unnamed by pad role (4), Esc of the game and of a
menu (4). The 28 real ones of the first table were solved by the RDR2 PC rule (what was asked > RDR2's key > our GTA
choice > stick > pad role; the one that loses the key takes the next of its list or none, the note says why): the
horn went from E (leave the vehicle in RDR2) to N/K, the bike lean to Numpad 8/5 (Shift/Ctrl sprint/crouch), the
parachute brakes to Z/G, 7 role keys of unnamed actions dropped. Real conflicts of the default table: 0
(`keymap::conflicts` applies the same rules to the user's keys: the remapping screen asks again on a real one).

### The actions without a key (242)

No key on purpose, documented in the note: actions that are not the player's (`SCRIPT`, `REPLAY`, `DEBUG`, `MP`,
`MULTIPLAYER`, `CREATOR`, `TOUCH`, `SPECTATE`, `CHEAT`, `MINIGAME`, `HORSE`, `CAMP`, `BENCHMARK`, `LEADERBOARD`,
`SOCIAL_CLUB`, `PUSH_TO_TALK`, `TEXT_CHAT`, `ENDSCREEN`, `CELLPHONE_CAMERA`); right-stick actions (the mouse:
`LOOK_*_ONLY`, `CINEMATIC_CAM_*`, `RADIAL_MENU_NAV_*`, `VEH_GUN_*`, slow motion, stunt, `FRONTEND_MAP_ZOOM`);
`*_MOUSE_CONTROL_OVERRIDE`, `VEH_DRIVE_LOOK*`; 117 unnamed actions outside the table's groups or without a pad source
in the EXPERIMENTAL layout (their purpose is not known). Given a key in this pass (GTA V / RDR2 PC): parachute
brakes/detach/smoke/precision landing, weapon slots 1..9, sniper zoom (wheel, numeric + and -), special ability
(Caps Lock), the vehicle's previous weapon, the submarine, the menus' right stick (`[` `]`), `PAUSE_ALTERNATE`.

### How it goes in

After each compile of the control data (`0x1c82440`, the hook of the `INPUT_CURSOR_*`), for each binding with a key
(or that had one): two named sources of ours `larp_kn_<id>_<0|1>` -> `{key, INVALID_SOURCE}`, compiled by the
title's `0x41c8330` as `larp_ks_<id>_<slot>` with the direction's flags, and a mapping `{action, sequence,
larp_ks_...}` in our set `larp_keys` (`0x41c7c00`). Only the title's own insert functions write the title's maps; our
maps are copies of ours that the title reads during the call. Each mapping and source is checked afterwards
(`missing`). A change of key: `keymap::apply()` makes the mapper's next update compile again (our hook puts the new
keys in).

### User file (`keymappings.xml`)

`LARP_KEYMAP_FILE`, else `Larp\keymappings.xml`. RDR2's `KeyMappings` layout, only the bindings that differ, two slots
each (an empty slot = no key):

```xml
<?xml version="1.0" encoding="UTF-8"?>

<CustomMappings>
  <Actions>
    <Item key="INPUT_SPRINT">
      <Item>
        <Item>KEY_RSHIFT</Item>
      </Item>
      <Item />
    </Item>
  </Actions>
</CustomMappings>
```

API for the remapping screen (`keymapscreen.rs`): `bindings()`, `bindable_keys()`, `set_key(id, slot, key)`,
`reset(id)`, `reset_all()`, `conflicts()` (real only), `save()`, `apply()`, `key_name`/`parse_key`.

### N5: the virtual pad without keyboard and mouse binds

Once the device is attached and our mappings are in (`keymap::live`), `mnk_pad` presses nothing for any key (no
buttons, triggers, left stick, I/J/K/L, keyboard driving), and nothing for the mouse buttons or the wheel while the
device sends them (`LARP_NATIVE_KBM_MOUSE`, on by default here). Before that (start screens, user engagement) the old
binds work. The virtual pad stays for the player's identity and the physical pad. `LARP_LEGACY_PAD_KEYS=1` keeps the
old binds (emergency switch, off by default). The mouse's motion is the camera's (`LARP_NATIVE_MOUSE_LOOK=1`,
`mouselook.rs`); without it it still goes to the virtual right stick.

The arrows: the host keyboard (`gameinput::host::extended_scan`) gives the arrows, Insert/Delete, Home/End, Page
Up/Down, right Ctrl/Alt, Windows keys, Apps and Numpad / the `0xE0` prefix that `MapVirtualKeyW` leaves out; without
it the title's keyboard (`0x43a1f60` -> `0x43a20a0`) made them `KEY_NUMPAD8/2/4/6...`.

### Lines to look for

- `keymap: default table (keymap_default.tsv ...)` (`bindings=913`, `with_keys=671`, `origins`), then
  `keymap: user key mappings read` (`differences`) or `no user key mappings file`.
- `keymap: REAL conflicts` (`real_conflicts=0` with the table; the user's keys can make some).
- After each compile: `keymap: KEY_* mappings added (by action, native sources of ours) ...` (`slots`,
  `slots_with_key`, `mappings`, `missing` must be 0, `stick_flags_from_title`, `esc_in_game_only`), per group
  `keymap: KEY_* mappings added in group` (`keys`, `sample`), and `keymap: stick sign check` (`check`:
  `INPUT_MOVE_UD:UP=KEY_W: pad flags 2 (the title's active mapping) -> key flags 3 -> -1`, the same for S, D,
  `MOVE_UP_ONLY`, `FRONTEND_NAV_DOWN`).
- `keymap: the virtual pad's keyboard binds are off from now on` (`mouse_buttons_native=true`).
- `keymap: Esc pressed: ...` (`menu_context_on`, `sent_as` `KEY_ESCAPE` or `KEY_ESC_GAME(0xe8)`, `actions`).
- `keymap: key with no action in the table` (`key`), first 12.
- `native kbm: left stick event of the pad` (first 4): with a real pad, stick up must give `PAD_LY` -1.
- Every ~5 s: `keymap: the last ~5 s` (`keymap_live`, `pad_keys_off=true`, `esc_to_menu`, `esc_to_game`,
  `keys_without_action`) and `native kbm: the last ~5 s` with `both_paths=0` and `mouse_sent` > 0 when clicking (the
  line `the same key reached the mapper by both paths` must not appear).

Expected in the game: WASD walk, Space jumps, Shift runs, E enters/leaves a car, left button shoots, right button
aims, wheel changes weapon, W/S/A/D/Space drive, Esc opens the pause and goes back one screen inside it, Enter/arrows/
Backspace in the menus, R/F/E locked on a person. Open [I], the run says: whether `PAD_LY` up is -1 on the real pad
(the stick check line and the pad line); which pause action the game takes (both are bound); keys whose action needs a
context the title only enters on a pad button (`keys_without_action`, the per-group counts).

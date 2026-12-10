# Mouse cursor in menus (experimental, build 1.0.2.1)

Two switches, both off by default (`crates/larp-hle/src/menucursor.rs`; study
`RE\ui\cursor-rdr2.md` §2.1, §3.0 M1, §3.1 path A). Set them in `launch.ps1` or
`tools\jogar-larp.bat` (see `environment-variables.md`).

| Switch | What it does |
|---|---|
| `LARP_CURSOR_PROBE=1` | Log only. Counts every read the title's input mapper makes of a keyboard/mouse source (`0x52399b0`) and logs the first reads of each source and a summary every ~5 s. Nothing changes in the game. |
| `LARP_MENU_CURSOR=1` | The routine that answers the mouse/cursor sources (`0x5239a60`; constants on the console build) is replaced. With the mouse let go: `CURSOR_X/Y` = the Windows cursor over the window's client area (0..1), `CURSOR_ACCEPT` and `MOUSE_LEFT` = left button, `MOUSE_RIGHT` = right button (what `INPUT_CURSOR_CANCEL` can read), `CURSOR_VALID` = 1; the Windows arrow is shown. Mouse captured for the camera, world map open (the map keeps `LARP_MAP_MOUSE`) or `F10` menu open: the title's own constants. |

Why 0..1: the title multiplies the cursor source by `[0x14a9e8890]` / `[0x14a9e8894]`, which
`0x1f77f70` sets to `1 / width` and `1 / height` (pixels). The value it reads is therefore a share
of the screen; the probe logs the scale and the size it implies (`size_w`, `size_h`) to confirm it.

Another build: no hook, and a `cursor: not build 1.0.2.1's ...` or `menu cursor: ... not replaced`
line in the log.

## How to test

1. Start with `LARP_CURSOR_PROBE=1` and `LARP_MENU_CURSOR=1` (the probe alone first, if you only
   want to measure).
2. In game, open the pause menu (Esc / `P`) or the JOGADOR screen.
3. Let the mouse go: open the pause menu (with `LARP_MENU_MAPPINGS=1` the mouse is let go by itself), or
   `F10` (larp's menu; the mouse is taken back when it closes), or Alt+Tab and back. The Windows arrow
   appears (and the layer's own arrow, `LARP_MENU_CURSOR_DRAW`).
4. Move the mouse over the menu items, left click one, right click to go back. Also open the world
   map once: it must still work as before (`LARP_MAP_MOUSE`).
5. Close the game and read the log.

## What to look for in the log

- At start: `cursor probe: counting the input mapper's source reads` and
  `menu cursor: mouse/cursor sources replaced`. A `warn` instead means the bytes of that build
  differ: nothing was hooked.
- `cursor probe: source read` with `name="CURSOR_X"`, `"CURSOR_Y"`, `"CURSOR_ACCEPT"` or
  `"MOUSE_LEFT"`: the title's control data maps `INPUT_CURSOR_*` to mouse sources (path A can
  work). Only `name="key"`: the mapper reads keys only and path A lights nothing by itself.
- `cursor probe: reads in the last ~5 s`: `mouse_cursor_reads` (per source, e.g.
  `CURSOR_X=300 CURSOR_Y=300`) with the menu open versus in game; `scale_x`/`scale_y` and
  `size_w`/`size_h` (the window or render size in pixels: confirms 0..1); `mouse_captured`,
  `map_open`, `windows_cursor_x/y`.
- `menu cursor: first mouse value given to the title` (`x`, `y`, `value`), then
  `menu cursor: cursor reads in the last ~5 s` with `reads_ours` (our values given), `reads_kept`
  and `kept_why` (`Captured`, `MapOpen`, `F10Menu`, `NoFocus`, `NoPosition`).
- `menu cursor: the title reads the cursor: a left click goes to it, not to capturing the mouse`.
  If the summary shows `CURSOR_X` read all the time in game too, a let-go mouse is not taken back
  by a left click while this switch is on: turn it off.
- With both switches on, the probe's `source read` lines for `CURSOR_*` show the values we gave
  (`value`).

## `LARP_MENU_MAPPINGS=1`: mouse mappings for the cursor actions (E3, cursor only)

Next steps (N1 prompt probe, N2 the engine's keyboard+mouse device attached to the mapper, `LARP_PROMPT_PROBE`,
`LARP_NATIVE_KBM`): `docs/controles-nativos.md`. With `LARP_NATIVE_KBM_MOUSE=1` the device sends the mouse and this
switch stops queueing its own mouse events (the mappings stay).

`crates/larp-hle/src/menumappings.rs` (study `RE\ui\controles-rdr2.md` section 4.1 E3). Off by default.
GPL-3.0, like `menucursor.rs` (mouse handling ported from Darner, TrustNo1).

What the 05/12 measurements and the binary show (build 1.0.2.1):

- The pause menu and the start screen ask for the context `FrontendMenu` (`0x4418df2d`, `0x19cfa60`, `edx` = 2),
  which allows `INPUT_CURSOR_X/Y`, `_ACCEPT`, `_CANCEL`, `_SCROLL_*`, `_FORWARD/BACKWARD_*`. But the control data
  (`common.rpf`, entry `000002_3557263f88ce0394.#mt`) has no mapping at all for any `INPUT_CURSOR_*` action: none of
  the 1,154 mappings names one. There is no empty slot to fill; the mappings themselves are missing.
- Why `LARP_CURSOR_PROBE` saw zero reads: the mapper does not poll the devices. Devices push events
  (`{param << 8 | device, flags, 0, value}`) to their listeners, and the mapper (`0xab77b90`, listener `0x41c94d0`)
  listens to one device only: `0x2232bb0` attaches the user's gamepad (`0x41c9310`, 8 slots at `0xab7a0c0`). The
  keyboard+mouse device (`0x9ab1bc0`) is registered in the device list (`0x9ab14c8`) but never attached, so its
  update (`0x5457890`) has no listener and its value function `0x52399b0` is only called when a device is attached.
  `LARP_MENU_CURSOR` alone therefore never reaches the mapper.

What the switch does:

1. After each compile of the control data (`0x1c82440`, which also runs when the user overrides change), it adds a
   set of ours through the title's own functions (`0x41c7c00` for the mappings, `0x41c8330` for the sources, then
   `0x5895ff0` so the listeners rebuild), pointing the resolver at a copy of the parsed data for the moment of the
   calls. Mappings (the RDR2 PC ones):

   | actions | source |
   |---|---|
   | `INPUT_CURSOR_X`, `INPUT_CURSOR_Y` | `CURSOR_X`, `CURSOR_Y` (position, 0..1) |
   | `INPUT_CURSOR_ACCEPT`, `_HOLD`, `_DOUBLE_CLICK` | `MOUSE_LEFT` (+ `CURSOR_ACCEPT`) |
   | `INPUT_CURSOR_CANCEL`, `_HOLD`, `_DOUBLE_CLICK` | `MOUSE_RIGHT` |
   | `INPUT_CURSOR_SCROLL_UP`, `_DOWN` | `MOUSE_WHEEL_UP`, `MOUSE_WHEEL_DOWN` |
   | `INPUT_CURSOR_SCROLL_CLICK`, `_HOLD`, `_DOUBLE_CLICK` | `MOUSE_MIDDLE` |
   | `INPUT_CURSOR_FORWARD_*` / `INPUT_CURSOR_BACKWARD_*` | `MOUSE_EXTRABTN1` / `MOUSE_EXTRABTN2` |

   Sequences from the game's data: `NONZERO` (`0x96d04da8`, the one 918 mappings use, `*_HOLD` included) and, for the
   `*_DOUBLE_CLICK` actions, `PRESSED, PRESSED` (`0xfbe1582a`).
2. Each mapper update (`0x41cb9e0`), the mouse is queued as a device would: `CURSOR_X/Y` when they change (share of
   the client area: the keyboard+mouse update sends the cursor as pixels times `1 / width`), buttons on press and let
   go, the wheel as one press and let go per notch. The events carry the gamepad's device index, so the game keeps
   showing pad icons. Only while the mouse is let go, the window has the focus and the map and the `F10` menu are
   closed; otherwise the buttons are let go once and nothing more is sent.
3. The `0x19cfa60` detour (no lines unless `LARP_CONTEXT_PROBE=1`) notes when a context with the cursor actions was
   asked for in the last second; then a left click on the let-go mouse goes to the menu instead of capturing the mouse.

Not confirmed yet (needs a run): that the mapper's listeners take the added mappings into the actions (`[I]`), that
the menus react to `INPUT_CURSOR_*` (the UI behaviours for cursor exist in the binary, which screens use them is
unknown), and how often `FrontendMenu` is asked for (if only once, the click falls back to capturing the mouse).
`FORWARD`/`BACKWARD` follow RDR2's names (Mouse_Button_1/2 = `EXTRABTN1/2`): on most mice `EXTRABTN1` is the "back"
side button.

### How to test

1. Start with `LARP_MENU_MAPPINGS=1` (`LARP_CONTEXT_PROBE=1` too, to see the contexts).
2. Open the pause menu; let the mouse go (`F10` twice); move over items, left click, right click, wheel.
3. Close the game and read the log.

### What to look for in the log

- At start: `menu mappings: hook placed on the control data compile` and `menu mappings: hook placed on the mapper's
  event queue`. A `warn` `menu mappings: not build 1.0.2.1's code` means nothing was hooked.
- When the data loads: 19 lines `menu mappings: mapping added` (`action`, `mappings_before` = 0, `mappings_after`,
  `source` = `INVALID_SOURCE -> CURSOR_X`..., `sequence`, `compiled_params`), then `menu mappings: INPUT_CURSOR_*
  mappings added after the title compiled its control data; listeners told` (`missing` must be 0). Warnings:
  `the resolver has no control data or no layout yet`, `the title already has a source with our key`, `a mapping of
  ours is not in the resolver after adding it`.
- `menu mappings: first mouse event queued to the input mapper`, then every ~5 s `menu mappings: mouse events queued
  to the input mapper in the last ~5 s` (`events`, `presses`, `updates_ours`, `updates_kept`, `kept_why`, `device`,
  `x`, `y`, `cursor_context`).
- `context probe: first request of a context with the cursor actions (19cfa60)` and `menu mappings: the title asks
  for a cursor context: a left click goes to it, not to capturing the mouse`.

## Run of 05/12 (`play-cursor.log`) and what changed after it

Measured with `LARP_CURSOR_PROBE`, `LARP_MENU_CURSOR`, `LARP_CONTEXT_PROBE` and `LARP_MENU_MAPPINGS` on: the 19
mappings went in (`missing=0`, 4 injections) and mouse events reached the mapper (up to 70 per 5 s), but no arrow
was seen (pause menu, `F10` menu), no item reacted, `presses=0`, `kept_why=Captured` most of the time and
`cursor_context` almost always false (`FrontendMenu` asked for at frames 259 and 2829 / 3211 only).

Why no arrow (read in the code): every `ShowCursor`/`SetCursor`/`ClipCursor` call already ran on the window's
thread (`gameinput::mouse::handle_window_message` is only called from the title window's procedure,
`modules\lifecycle.rs`), so the thread was not the cause. The mouse simply stayed captured (hidden and clipped):

1. `F10` never let it go: `F10` is a system key and comes as `WM_SYSKEYDOWN`; the release only looked at
   `WM_KEYDOWN`. With larp's menu open the summary says `Captured`, never `F10Menu`.
2. Every left click in a menu captured it again: a click only went to the menu while `FrontendMenu` had been
   asked for in the last second, and the title asks for it once per opening (`0x19cfa60` pushes the context; it
   is not asked again each frame). The only let-go stretch of the run (00:33:20, after an Alt+Tab) ended with a
   click (`Captured` again at 00:33:30).

Changes:

- `F10` (`WM_SYSKEYDOWN` too) lets the mouse go; with the mapper hook in, it is taken back when larp's menu closes
  if it was captured before. A left click while larp's menu is open never captures.
- The menu is told by the title's own list of active contexts (`crate::contextprobe`; `0x41ca020` pushes each
  request on a per-slot stack `0x14ab778d0 + 0xf48 + slot * 0x60`, `0x41cb0b0` is the title's own "still on"
  test, `0x41cb7a0` reads the top of a slot). The result of each cursor context request (`{user, slot,
  generation}`) is looked for there in each mapper update. While one is on: the mouse is let go by itself (on the
  window's thread, through a message of ours, `WM_APP + 0x5c`), left clicks are the menu's, and the mouse is
  taken back when it goes away. Back from the map to the pause menu, the mouse stays let go.
- `LARP_MENU_CURSOR_DRAW` (on with `LARP_MENU_CURSOR=1`): the layer draws an arrow (the Windows arrow's shape,
  scaled to the monitor's DPI) over the picture where the cursor is, over menus and larp's menu.
- `LARP_UI_CURSOR_PROBE=1` (log only): which UI behaviour classes with cursor, hover, click or focus run on each
  screen (see below).

Not confirmed yet ([I], the next run says): that the title takes a menu's entry out of the list when it closes
(if not, the mouse would stay let go in the game: `LARP_MENU_MAPPINGS=0` puts back the old behaviour); that the
Windows arrow now shows over the client area; that the menus react to `INPUT_CURSOR_*` at all.

### What to look for in the log

- `menu context: a cursor context is in the title's list of active contexts` (`context`, `result`, `slot`,
  `mode`) when the pause menu opens, `menu context: the title has a context with the cursor actions` (`on=true`),
  then `... no longer in the title's list` and `on=false` when it closes. A `warn` `menu context: the title's
  list of active contexts is not as build 1.0.2.1's` means the old 1 s rule is used and the mouse is not let go
  by itself.
- `mouse: let go for a menu (menu (cursor context))` / `(F10 menu)` and `mouse: taken back for a menu (the menu
  closed)`, with `cursor_showing`, `show_count` (the window thread's count: 0 or more shows the arrow) and
  `cursor` (the handle; 0 = no shape).
- `menu cursor: the layer draws its arrow where the mouse is` and `overlay: the mouse pointer is drawn by the
  layer over this output` (`scale`, `arrow_width`, `arrow_height`). A `warn` `overlay: no blend pass for this
  output` means it cannot be drawn on that output format.
- `menu mappings: mouse events queued ...` now has `cursor_context` (from the list) and `cursor_context_from`;
  with the pause menu open `kept_why` must be `None` and `presses` non-zero after clicks.
- `mouse: capture asked off the window's thread: posted to it` must not appear (no caller does it today).

## `LARP_UI_CURSOR_PROBE=1`: which UI behaviours run (log only)

`crates/larp-hle/src/uicursorprobe.rs` (study `RE\ui\cursor-rdr2.md` §2.2, §3.0 M2). Each slot of the vtables of 16
classes (`uiCursorInteractionBehaviorBase`, `uiPromptCursorInteractionBehavior`,
`uiInputIconCursorInteractionBehavior`, `uiInputCursorInteractionProxyBehavior`, `uiHoverableBehavior`,
`uiInputNormalizedAreaBehavior`, `uiScreenFocuslessIndexClickableBehavior`,
`uiScreenFocuslessInputMessageClickableBehavior`, `uiInputMessageClickableBehaviorBase`,
`uiScreenSelectableBehavior`, `uiScreenFocusableBehavior`, `uiScreenNavigationBehavior`,
`uiScreenInputBehaviorBase`, `uiScreenHotkeyBehavior`, `uiScreenScrollButtonBehavior`,
`uiSetFocusOnNavigableBehavior`) points at a small thunk that notes the object and the slot and jumps to the
title's function (argument registers, `xmm0..5` and stack kept). The title's code is not changed; the vtable
pointers are, before the title runs, and only when slots 0..2 are build 1.0.2.1's. The map's class is left to
`LARP_MAP_MOUSE`.

Lines: `ui cursor probe: vtable slots to watch` (per class), `ui cursor probe: first call of the class`, and every
~5 s `ui cursor probe: UI behaviours called in the last ~5 s (class=objects/calls[slots])` with `menu_context`.
Vtables lie one after the other in `.rdata`, so the last slots counted for a class may be the next class's: the
slot list tells.

How to read it: with the pause menu open, `uiHoverableBehavior` / `ui...CursorInteraction...` /
`ui...Clickable...` with objects means the menus have the engine's cursor behaviours (keep the engine's way:
`INPUT_CURSOR_*`); only `uiScreenFocusable/Selectable/Navigation...` means list menus with focus only (path C: the
layer hit-tests the focusable items and presses A, like `crate::mapmouse`).

### Run of 05/12 with this probe

In the pause menu only focus classes ran: `uiScreenSelectableBehavior` (13..32+ objects),
`uiScreenFocusableBehavior` (12..28), `uiScreenNavigationBehavior` (5..7), `uiScreenHotkeyBehavior`,
`uiPromptCursorInteractionBehavior` (the button prompts), never `uiHoverableBehavior` nor the focusless clickable ones.
The menus are list menus with focus: path C (`LARP_MENU_POINTER`, below).

The function that hands an action's value to the UI was not found (the action ids `0x235`/`0x239`/`0x23a` as
immediates lead to `0x453c660` -> `0x4535320`, which index a table of shorts, not the mapper), so the title's
reads of `INPUT_CURSOR_X/Y/ACCEPT` are not counted.

## `LARP_MENU_POINTER`: hover and click on the menus' items (path C)

`crates/larp-hle/src/menupointer.rs` (study `RE\ui\cursor-rdr2.md` §3.3). `1` by default with `LARP_MENU_CURSOR=1`;
`log` = lines only; `0` = off. Needs `LARP_MENU_MAPPINGS=1` (the list of active contexts says when a menu is on and
lets the mouse go). GPL-3.0 (pad pulses as `crate::mapmouse`, ported from Darner, TrustNo1).

How the title focuses (read in build 1.0.2.1; decompilations in `RE\exe\dec-e3-mapeamentos\ptr*`):

- `uiScreenNavigationBehavior` (vtable `0x1461b9f10`, 0x1b8 bytes) builds a tree: each nav registers in the nearest
  nav above its widget (`0x232fc80`: child list `+0x60`, count `+0x68`, parent `+0x70`). A nav without child navs (or
  with `+0x159` bit 4) has the widget's focusable children as items (`0x2a295e0` = widget `vt+0x330`, walked with a
  functor; focusable = `0x0c80b90`).
- `0x232ed00(nav, &point)`: the item (or child nav, recursing) whose widget's centre is nearest the point, by the
  widgets' rects (`0x108abf0`: `{x, y, w, h}` with the parents' offsets); in a leaf it sets the focus (`0x230b6e0` on
  `+0x78`), the indices (`+0x19c`/`+0x1a0`), "has focus" (`+0x1b1`) and tells the parents (`0x232e720`). It is the call
  the D-pad uses to step into a list (`0x2330070`). In a leaf it acts only while `+0x1a8 != 0`.
- `0x232f110(nav)`: the focused item (leaf widget) under a nav.

What the switch does:

1. The nav vtable's slots 0 (destructor: forget), 8 (`0x18601e0`, its event handler) and 10, 13, 15 (empty functions
   the UI calls) point at a thunk that notes the nav and looks at that nav's own screen (its root through `+0x70`), on
   whatever thread the title runs the call (05/12: the event handler runs on many threads, the UI runs as jobs), one
   look at a time (`try_lock`; busy = skipped), at most every ~8 ms per screen; then the title's function runs. With
   `LARP_UI_CURSOR_PROBE` its thunks stay underneath.
2. The screen: its root active (`+0x3c`), without a parent, widget visible; its items with rects as `0x232ed00` sees
   them. Only a root with "has focus" (`+0x1b1`) acts (hover, click). The mouse goes into the UI's coordinates as a
   share of the top widget's rect (the widget above the root through `+0x70`) [I].
3. No input is simulated (no pad pulses, user's rule since 05/12 ~23:00). The window's thread only notes where the
   mouse is and what it asked; everything else is done with the title's functions.
4. Per-frame point (05/12 ~23:40, study `RE\ui\rdr2-ui-arquitetura.md` §1.3): the UI's per-frame update `0x31f560`
   (game skeleton, hash `0x2a907de0`) takes the UI owner `[0x149e24e10]` for its thread, locks the UI data store
   `[0x149e24da8]` and drains the UI message queue (`call 0x31f670` at `0x31f5f2`). The call is redirected so that our
   cursor update runs right after the drain returns (owner thread, store locked): it looks at every screen whose
   navigation the title made (roots of the live navs) each frame. While it runs, the navigation's slot-8 thunk only
   notes the nav and counts whether it runs on the same thread (`nav_events_on_frame_thread` /
   `nav_events_on_other_threads`). Without it (another build), the looks stay on the navigation's events.
5. Hover (rebuilt: the GTA VI keeps `Widget::SetHovered` `0x2a2fb80` → `0x1a3eee0` → `Focusable::SetHovered` `0x230afe0`
   `+0x41`, publishes `Hovered`, but the cursor manager that started it, RDR2 `4df57c`, was removed): the item under the
   mouse gets `0x2a2fb80(item, 1)`, the one it left `0x2a2fb80(item, 0)`; on no item none is hovered
   (`menu pointer: hover moved`, with `+0x1c0`/`+0x41` of both).
6. Focus follows the hover on a real move (3 px): same nav `0x232ed00(nav, centre)`; another panel first `0x232e8a0` on
   the branch that had the focus under the common parent (what the D-pad's move between panels does, `0x2330070`).
   Wheel and keys suspend this until the mouse really moves.
7. Mouse on no item: no item hovered (`0x2a2fb80(item, 0)`) and the focused item gets "lost the focus"
   (`0x230b540(item, 0)`, the nav's index stays); "got the focus" (`0x230b790`) when the mouse is back. Now from the
   owner thread.
8. Wheel: the item above/below the focused one, natively (`0x232ed00`).
9. Left click (2nd batch, 05/12 ~23:50), done at the next frame look: on a tab (tab selectables `0x1461ba540` noted by
   their event handler, hit-tested by their widget rects) or on an item: the item is focused (as the hover) and accepted
   with the title's activation `0x232cc00(selectable, 0x200)` (what the selectable's message handler, slot 21
   `0x232c680`, does for a cursor click, code 1), and `8` (the pad's accept) if that did nothing; the tab's selectable
   ends in the same `0x2329e60`. A second click on the same item within 500 ms (RDR2 measured 440 ms) is a double
   click: the item's handler takes code 2 like the pad's accept, so the activation gets `8`. On an item with a ranged
   value behaviour (`0x1461b89a0`), the row is focused and: the right 15 % (the arrows; RDR2 05/12 23:51: a click at
   0.83 of the window = +1) = one step, left half of it -1, right half +1 (`0x2336470`); from the middle of the row
   to the arrows = the bar, set by position (`0x2336600(t)`) [I: zones of the row; the dumps log each value row's
   children with their rects, value, step, min and max, to replace the zones]. Outside: nothing.
   Lines: `click on an item: accepted natively` (`double`), `click on a tab`, `click on a value: changed natively`
   (`how`, `before`, `after`), `value item (ranged behaviour) and its children`.
10. No item with a rect: explicit fallback, the mouse's Y picks the index of the focused list
   (`(y - top) / spacing`, `LARP_MENU_POINTER_LIST=top,spacing`, default `0.30,0.055`).

Run nativo7 (06/12 ~23:58): the per-frame point works (`frame_updates` = frames, on job threads that change
between frames, the UI owner taken by each) and the drawing shows the native `Hovered` (an item lit by our
`0x2a2fb80`). Two highlights stayed: the focused item ("Jogo") and the hovered one ("Ajuda") with the mouse off the
list, and tabs did not react (8 clicks at y 0.08-0.09 "outside"). Causes read in the code: the screen was dropped
from our cache once its focused item read 0 (after its focus visual went off), which stopped every change; the focus
followed the hover through a goal set by the window's thread from that cache; the tabs were only known from their
event handler. Since nativo8:

- the screen is kept while its root has the focus and items (a focused item that reads 0 keeps the last one);
- every frame (owner thread) the cursor manager decides from that frame's items: on a real move onto another item
  the focus goes there (`0x232ed00`, `0x232e8a0` between panels) and the hover with it; on no item, no hover and the
  focused item's focus visual off (`0x230b540`, index kept); keys / pad / wheel suspend the hover and give the focus
  visual back; one line per change: `menu pointer: cursor (item index under the mouse / focused / hovered / focus
  visual off)`, with `+0x1c0`/`+0x41` of the hovered item and the focused item's state;
- tabs: every ~0.25 s the screen's widget tree (children `+0x16c`/`+0x170`, as `0x2a2c660` walks them) is walked
  from the top widget and each widget is asked for a tab selectable (`0x0c80c30` by the tab's type id):
  `menu pointer: tabs on screen: N` with their rects; a click on one = its activation (`0x232cc00` → `0x2329e60`).

Run nativo8 (06/12 00:08): our state was right (`under_mouse=N` → focused N, hovered N, `+0x1c0`/`+0x41` = 1; off the
items hovered none, focus visual off), but the drawing showed two (ESC) or many (Graphics, a 76-row scrolled list)
lit rows; a click needed 3-4 tries (`0x232cc00(sel, 0x200)` returned 1 without opening); the Settings tabs are not
tab selectables (`tabs on screen: 0`; the bar is a tab control driven by LB/RB hotkeys). Since nativo9:

- the cursor item ("pointer") changes only on a real move: a list scrolling under a still mouse no longer moves the
  hover away from the focus;
- every frame, every item of the screen is read back: any item other than the pointer that reads hovered
  (`+0x1c0`) gets `0x2a2fb80(item, 0)`, and while the mouse is in use any item other than the focused one whose focus
  state reads on gets `0x230b540(item, 0)`; the cursor line logs `lit_focus` / `lit_hover` (every item read back on)
  and `hover_fixed` / `focus_fixed` (turned off by us that frame), to see whether the title re-lights rows;
- a click opens in one go: the activation with flags `8` (the pad accept's path) on items and tab selectables;
- tab bar: the tab control (`0x1461ba3e0`, type id `[0x146868fb8]`, index `+0x290`, count `+0x288`) is found in the
  screen's widget tree; its headers are the first widget level under it with `count` visible widgets, in x order
  [I]; a click on header i writes `+0x290 = i` and calls `0x232be50(control, old, dir)`, what LB/RB
  (`0x232be00`/`0x232bdb0`) do with the next/previous index: `menu pointer: tab clicked: index a -> b`, and
  `tab control on screen` (index, count, header rects) per screen.

nativo10 (06/12 ~00:20, static only, no run):

- the item's own handler: a behaviour's message handler (slot 21) is given a message object of ours whose
  `vt[0](msg, &type)` says yes only to the type the handler waits for (and no to "cursor message"), with a direction
  byte at `+8`: the same path as the pad's message. Known handlers only (selectable `0x232c680`, hotkey `0x2331730`,
  tab selectable `0x2329b40`, adjustable `0x2332a60`; bytes checked).
- click accept: the item's selectable gets its `+0x98` message: its handler sends its configured `+0xa0` message
  (e.g. `0x62996ffd`) and activates with flags 8, exactly as for the pad's A; `0x232cc00(sel, 8)` only if that is not
  possible.
- values: the arrows and the bar are the item's descendant widgets (up to 4 deep) read each click: arrows = the two
  rightmost small ones in the row's right third, bar = the widest flat one before them. Arrow click = the item's
  adjustable behaviour (type id `[0x146867ff0]`) gets its left/right message (type from `0x2333060(+0x90, +0x94)`,
  direction byte `-1`/`+1`), which works for list steppers ("Padrão 1/3") and sliders alike; bar click = position
  (`0x2336600`); held = drag (position each frame while the left button is down, `MK_LBUTTON` checked on every move).
- wheel over the tab bar (the control's widget rect) = the control's previous / next (`0x232be00` / `0x232bdb0`).
- F10 menu, world map or captured mouse: our hover and our focus-visual-off are undone at once.
- back: Esc arrives as `INPUT_FRONTEND_CANCEL` from the keyboard agent; the right click does nothing here.

Tab headers: the control's per-index array (`+0x2c4` count, `+0x2c8` 16-byte entries, `0x232acb0`) holds the PAGES
(`0x2a301f0` toggles their `+0x153`), not the headers; the headers are not tied to the index in the code read
(likely drawn from data by the Scaleform movie). Until a run shows the control's widget levels, the header mapping
stays the inferred one (a widget level with `count` visible widgets, x order). Measurement needed: open Settings,
log `tab control on screen` (it lists the header rects when the mapping holds).

Run nativo10 (06/12 00:31-00:33): hover and click right in the pause menu; in Settings > Graphics (76 rows) the wheel
left 2-3 rows lit (`lit_focus=5,6,7` after three wheel steps: in a scrolled list `0x232ed00` lights the new row and
the "lost the focus" goes to the row its path now resolves to, not the old one); no `tab control on screen` (the
control was not reached from the list's top widget within 4000 widgets). The click on items went through the
fallback activation (`handled=None`: that item's slot 21 is a subclass handler, not one we hand messages to). The
game stopped 2 s after the menu closed (title exception `0x80000003`, a break, after `root switched ... to=0x0`); our
code had acted last 3 s before, on a live screen, and does nothing on a screen that lost the focus. Since nativo11:

- one focus visual and one hover always, wheel and keys included: every row widget of the screen's lists (the
  children of each leaf nav's widget, also scrolled out or recycled ones) is read back each frame; rows other than
  the focused one that read focused get `0x230b540(row, 0)`, the focused row gets `0x230b790` if it reads off (unless
  the mouse is on no item); rows other than the pointer's that read hovered get `0x2a2fb80(row, 0)`;
- the tab control is looked for breadth-first (up to 40 000 widgets) from the list's top widget and from the tops
  of the screen's hotkeys, kept while it stays the control, and `no tab control in the widget trees looked at` is
  logged when it is not found.

Crash of nativo8/nativo10 (`0x80000003` at the title's free `0x3ab0` → `int3` `0x3bf4`, ~2 s after the menu closed;
`RE\crash-2026-12-06-menu.md`): ours. The hover loop walked every child of a list widget and read / cleared
`+0x1c0` (`Widget::SetHovered` writes it without a class test). Some children are 0x1c0-byte objects: their `+0x1c0`
is the next heap block's header tag, which we zeroed; the title's free checked it when the screen was destroyed.
Since nativo12 nothing of ours reads or writes `+0x1c0` / `+0x1c1` without the title's own class test (`0x230b170`,
the test it makes before writing `+0x1c1`): `has_hover_bytes`; `0x2a2fb80` only after it; `0x230b540` / `0x230b790`
only on a widget that has the focus byte or a focus behaviour (`0x0c80c30` by type, `+0x40`/`+0x41` of that
behaviour). Children skipped by class are counted in the summary (`skipped_by_class`). Every other write of ours is
to an object validated by its vtable (navs, tab control `+0x290`) or through the title's functions on behaviours
found by type.

Crash of the integrated run (06/12 01:00, `0xc0000005` at `larp.exe+0x5c6f62`, read `0x400000004`, right after the
pause menu opened): ours, `menupointer.rs` (the tab scan at the first look of the screen: `scan_tabs(top_widget(...))`,
inlined; PDB line 1453). The widget walks took any value that only looked like a pointer (aligned, under 2^47) as a
widget and read its fields. Since nativo13 every read of the title's memory goes through `rd`, which checks the range
first (VirtualQuery: committed, readable, not a guard page; regions kept per thread for 0.2 s) and reads zero
otherwise (`unreadable_reads` in the summary), and every node of a walk (parents, children, enumerated children, a
nav's widget, the class test) must be a title object: its first word a vtable inside the title's image.

| behaviour | native existing | built by us | pending |
|---|---|---|---|
| per-frame point | `0x31f560` (UI update: owner, store lock, queue drain) | our cursor update after `0x31f670` | the measured threads (next run) |
| hover | `0x2a2fb80` → `0x1a3eee0` → `0x230afe0` | the cursor manager (hit-test against the rects `0x108abf0`, on/off per item), as RDR2 `4df57c` | whether the console data draw `Hovered` |
| focus follows the hover | `0x232ed00`, `0x232e8a0` | the sequence (common parent, old branch, new nav) | RDR2's `+0xb7` gate equivalent not looked for |
| mouse leaves the items | `0x2a2fb80(item, 0)`, `0x230b540` / `0x230b790` | when to send them | if the drawing follows `Focused` only, the 05/12 run showed `0x230b540` did not unlight (then from other threads) |
| wheel | `0x232ed00` (lists scroll to keep the focus shown); tab bar: `0x232be00`/`0x232bdb0` | item above/below in the focused list; over the tab bar previous/next | a free scroll offset of the lists was not found (the lists in the code read scroll by focus) |
| click / accept | the item's handler (slot 21 `0x232c680`, its `+0x98` message → `+0xa0` message, activation flags 8 `0x2329e60`) | the message object handed to it, the hit-test and focus first | - |
| back | Esc = `INPUT_FRONTEND_CANCEL` (keyboard agent) | - | - (not the pointer's) |
| tabs | control `0x1461ba3e0` (`+0x290`, `0x232be50`, prev/next); tab selectable `0x1461ba540` | control found in the widget tree; header click = index the LB/RB way; wheel on the bar | header → index: inferred (count + x order); needs one run in Settings to confirm |
| values / sliders / steppers | adjustable handler `0x2332a60` (left/right message, `msg+8`), `0x2336600` (position) | real rects of arrows/bar from the item's widgets; arrow = message ±1; bar = position; drag | - |


The world map stays `LARP_MAP_MOUSE`'s; with the `F10` menu open nothing goes to the title; with the mouse captured
nothing is done.

Run of 05/12 ~22:30: hover worked twice (`0x232ed00`, point inside the item, rects right) then stopped: the
looks only run inside the title's own calls of the navigation (slot 8, its event handler), and the title makes
those on navigation events (`frames=3045`, `focus_ticks=17`), none while only the mouse moves. No per-frame call of
the navigation was found (slot 7 `Update` is empty and never called; the input binding at `+0x48` delivers input
as events). So, when the mouse goes onto another item (hit-tested in the window's thread against the last look's
cache: canvas, focus, rects), one D-pad step toward it is pressed (`menu pointer: one D-pad step toward the item
under the mouse`): the title's own navigation moves the focus that way and sends its events, whose look puts the
focus on the item under the mouse (`0x232ed00`) and drops the steps still queued. A step at most every 120 ms
while no look comes. A click on the focused item presses A at once; on another item it steps toward it and the
look focuses it and presses A. Summary: `kicks`.

Run of 05/12 ~22:50 (with the kick): the hover followed the mouse, but sometimes two items stayed lit, and in
Settings (Control scheme) three at once: the selector "Padrão 1/3", "A pé" and "Corpo a corpo" (the pink radio is
the chosen preview, a value, not the focus). `0x232ed00` called straight sets the focus in one nav and lights the new
item, but a move between panels done that way does not take the highlight off the other panel's item, which the
D-pad's own move does. Since then the hover moves the focus only by D-pad steps (no `0x232ed00`). Each dump also
logs the navigation tree of the screen (`menu pointer: navigation tree`: nav, parent, child navs, has focus,
focused item, widget rect), to see the panels of a screen like Settings.

Limits: the looks run only on the title's navigation events, so with the mouse alone the hover, the wheel and the
highlight wait for the next event (no D-pad steps any more to make one). A per-frame call of the UI on its threads was not found (the navigation's slot 7
`Update` is empty and never called; slots 1..4 run often but inside the title's walks over behaviour lists, not a
safe place to change focus). Tabs (LB/RB, `uiScreenHotkeyBehavior`) and values (left/right on an option) are not
done yet.

Not confirmed yet ([I], the next run says): how often the focused screen gets a look (`focus_ticks` against
`frames`: slot 8 ran ~17/s for all navs in the 05/12 run, so a hover lands within ~60 ms rather than the next frame;
no per-frame call of the navigation class was found: its `Update` slot 7 is empty and never called), the
coordinates of the rects (the `canvas` against the items' `rect`), and that `0x232ed00` moves the focus in the pause
menu's list (`leaf_ready` was 9 and 6, non-zero).

### What to look for in the log

- At start: `menu pointer: the menus' navigation goes through us ...` (`slots=5`). A `warn` `menu pointer: not build
  1.0.2.1's ...` means nothing was hooked.
- `menu pointer: a look at the menu ran on this thread (the navigation's own call)` (once per thread, up to 8).
- Run of 05/12 (first build): the event handler ran on many threads and that build only looked from the first one
  (`ticks=1` per summary, `other_thread_calls` = almost all `slot_calls`): no hover. Rects seen: pause list 9 items
  `[38, 236 + 112 i, 148, 96]`, another screen 6 items `[64, 432 + 144 i, 960, 128]`, canvas `[0, 0, 3840, 2160]`.
- With the pause menu open: `menu pointer: navigation root on screen` (`canvas`, `items`, `focused`) followed by one
  `menu pointer: focusable item` per item (`item`, `index`, `focused`, `rect`, `rect_ok`, `leaf_ready`, `leaf_grid`,
  `leaf_focus_index`); again 1.5 s later (`settled`). The root line has `canvas`, `thread`, `mouse` and `ui_point`:
  check that the items' rects fall inside the canvas and that `ui_point` lands on the item under the arrow.
- Moving the mouse over items: `menu pointer: focus moved to the item under the mouse (title's 0x232ed00)`, or
  `0x232ed00 did not move the focus there: D-pad steps instead` + `focus moved by D-pad pulses (fallback)`;
  `menu pointer: the title's focus is now on this item`.
- Clicks: `menu pointer: click on an item: A pressed on it` / `click outside the items: nothing pressed`; `right
  click: B pressed (back)`.
- Every ~5 s: `menu pointer: the last ~5 s` with `frames` (presented), `ticks` (looks), `focus_ticks` (looks at the
  screen with the focus), `tick_threads`, `busy_skips`, `slot_calls` (`8=..` `10=..` `13=..` `15=..`), `live_navs`,
  `dpad_steps`, `step_give_ups`, `highlight_off`, `accepts`, `clicks_outside`, `backs`, `wheel_steps`.
- `menu pointer: D-pad step toward the item under the mouse ...` (`from`, `to`, `from_leaf`, `to_leaf`), `the
  mouse is on no item: the focused item's highlight is off ...`, `the mouse is back on an item: ... on again`,
  `click on another item: D-pad steps to it, then A`, `the focus reached the clicked item: A pressed on it`. In the 05/12 run slot 8 ran ~17 times a second for all navs together, so the looks follow that, not
  every frame (see below).
- `menu pointer: no item has a rect: the mouse's Y picks the list's index (fallback ...)`: the rects are not
  there; tune `LARP_MENU_POINTER_LIST`.

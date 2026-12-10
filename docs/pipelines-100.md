# Pipelines without stutter

The title creates about 60,000 pipelines before its menu and about 23,500
after Start is pressed. It draws with only a few thousand of them. larp makes
all of them while the menu is held (the count at the top), keeps each one's
compiled blob on disk, and releases the graphics pipelines nothing has drawn
with yet, so memory stays low.

The stutter left after that is the **first draw** of a released pipeline: it
is created again from its blob on the drawing thread (milliseconds), or
compiled there if its blob is missing or the driver refuses it (up to about
2 s). The changes described here remove that residue.

## On v1.2.1 (branch juncao-v121)

Upstream's #1640 now does what our quad rule did: a quad mask variant that
is not lasting never holds the draw (its base pipeline draws meanwhile), and
it stays made once made. Ours (`quad_blocks`) is gone in favour of it;
`LARP_QUAD_WAIT=1` is kept as a second name for upstream's
`LARP_QUAD_VARIANT_WAIT=1`. #1858 (taken from upstream main, after v1.2.1)
makes the 25 static samplers right after the device in a fixed order on
Windows NVIDIA and adds their places to the blobs' names: the blobs written
before it are not read (one full pipeline compile on the first start).

## On v1.2.0 (branch juncao-v120)

Everything of v1.1.12 below holds. Upstream v1.2.0 adds its own quad-variant
rule (#1277): with `LARP_PIPELINE_WAIT_MS` set, a quad mask variant that has
a base pipeline spends none of the frame's wait budget
(`budgeted_wait` -> `SkipQuadVariant`). Both are in this build, ours first:
a variant with a base whose loss does not last never holds the draw, with or
without the budget (the draw goes whole while the workers make it).
`LARP_QUAD_WAIT=1` turns ours off and leaves the variant to upstream's paths
(no wait with a budget set, the default wait without one). `LARP_PRELOAD`
counts only as `1` (#1036, #1438), which `tools\preload-pipelines.bat`
already sets. v1.2.0's shader translation changes make its shader cache
FULL: `tools\jogar-larp-linha-v120.bat` uses `cache-v120` so the current
cache is not mixed with it (the first start compiles everything again).

## On v1.1.12 (branch juncao-v1112)

Upstream v1.1.12 brought its own versions of two pieces below, and theirs
are the ones in this build:

- **Used list -> `drawn-pipelines.txt`.** Upstream records the graphics
  pipelines draws used and keeps them resident from the next start
  (`LARP_KEEP_DRAWN_PIPELINES=0` turns it off; no count cap, but it stops
  keeping more when Windows commit headroom falls under 4 GiB; off in a
  `LARP_PRELOAD=1` run). `used-pipelines.txt`, `LARP_KEEP_USED_MAX` and
  `LARP_KEEP_ALL` are gone (the variables are ignored; upstream's
  `LARP_KEEP_GRAPHICS_PIPELINES=1` keeps every one). Ours kept: the listed
  ones draws used are queued first at the hold.
- **Driver stamp -> upstream's scoped folder** `blobs-windows-v1-<adapter>-<driver>-plain\`.
  The first start of this build renames our `blobs-w<stamp>\` to it when the
  stamp is this very adapter and driver (no recompile). The unstamped
  `blobs\` of older builds is left alone (upstream never loads a blob of an
  unknown driver), so a cache still in `blobs\` is compiled again once.
  Going back to an older `larp.exe` after that finds `blobs-w<stamp>\` empty.
- **Preload exit:** upstream's wait (until the writer's queue is empty, at
  most `LARP_PRELOAD_FLUSH_S`, default 120 s) replaces our drain; the lists
  are saved again and the crash diary closed before it leaves.

Quad variants, faster saves, the crash diary and the after-hold counts are
as described below.

## What larp does now

| Piece | File | What it does |
|---|---|---|
| Used list | `used-pipelines.txt` | Every graphics pipeline a draw asked for (quad mask variants included), with the run that last did. At most `LARP_KEEP_USED_MAX` (8000) keys, latest runs first. The file is rewritten whole each save (temporary name, then rename). |
| Retention | (in memory) | At the next start the used ones are queued first, made from their blobs **during the hold**, and kept. Their first draw finds them ready. |
| Driver stamp | `blobs-w<16 hex>\` | On Windows the blobs folder is per adapter and driver version (vendor, device, subsystem, revision, UMD version). After a driver update the folder is empty, so the hold compiles everything **before** input instead of at the first draw. The first run of this build **renames** the old `blobs\` to the stamped folder (nothing is recompiled). If the rename fails (a file in it open in another program), that run keeps using `blobs\` as it is and the next run tries again; no empty stamped folder is made. See "Going back to an older larp.exe" below. |
| Quad variants | (in memory) | A quad mask variant asked for the first time no longer holds the draw. The draw goes whole for a few frames while a worker makes it (`LARP_QUAD_WAIT=1` restores the wait). |
| Preload drain | `LARP_PRELOAD=1` | Waits until every blob is written before exiting. Before this, it slept 10 s, and a blob still queued was lost. |
| Faster saves | (timing) | Lists are saved every 20 s while the menu is held and every 2 s after it, so a crash loses almost nothing. |
| Crash diary | `inflight-<pid>.log`, `suspects.txt`, `bad-pipelines.txt` | Every compile with no blob is written down before the driver is called (`B`) and after it returns (`E`); a clean end writes `X`. If the process dies mid-compile, the next run marks the open ones as suspects and compiles them **one at a time**. A suspect goes to `bad-pipelines.txt` (not compiled again for this driver and folder) only when the dead run's diary has no `X` and that suspect is its **only** open `B`; with several open, none is blamed and all stay suspects. Compute pipelines never go there: a crash with one alone in flight is only logged. `LARP_QUARANTINE=0` neither refuses nor adds any. This is adapted from the Darner's `warm-bad.txt` (GPL-3.0). |

## Owner's flow

The package's `series-x.cmd` starts `bin\launch.ps1`, and `launch.ps1` removes
every `LARP_*` it inherits before starting `larp.exe` (only its own list goes
through). So `LARP_PRELOAD`, `LARP_KEEP_USED_MAX`, `LARP_QUAD_WAIT` or
`LARP_QUARANTINE` set in a shell or a `.bat` that then calls `series-x.cmd`
never reach the process. The two `.bat` files in `tools\` start `bin\larp.exe`
directly with the same arguments and variables `launch.ps1` builds (game
folder from `game-dir.txt`, `options.ini`'s `frame_rate` and
`stream_budget`, `LARP_CACHE_DIR`, `LARP_DATA_DIR`, DLSS and FSR paths, and
the rest), plus their own keys. Both take `-SeriesS` and `-Intro` like
`series-x.cmd`. `LARP_DIR` at the top of each names the package folder
(`D:\GTA6\GTA6.Xbox.v1.0.2.1\larp\Larp`); `LARP_EXE` can point to another
`larp.exe` (empty: `bin\larp.exe`).

- `tools\jogar-larp.bat`: play as `series-x.cmd`, with `LARP_KEEP_USED_MAX`,
  `LARP_QUAD_WAIT` and `LARP_QUARANTINE` set (to the defaults; edit them
  there). Log: `logs\play.log`.
- `tools\preload-pipelines.bat`: the preload, with `LARP_PRELOAD=1`,
  `LARP_PRELOAD_THREADS=medium` and `LARP_PRELOAD_FLUSH_S=10`. Log:
  `logs\preload.log` (the last `play.log` is left alone).

1. **Capture run.** Play with `tools\jogar-larp.bat` and this `larp.exe`.
   Enter the world and drive or walk through the places you use. Each new
   draw goes into `used-pipelines.txt` and each new creation into
   `created-pipelines.bin`. Close the game through its window (a clean end
   writes `X` in the diary).
2. **Preload.** Run `tools\preload-pipelines.bat`. The game makes everything
   listed, writes all blobs and exits by itself before the menu takes input.
3. **Check run.** Play with `tools\jogar-larp.bat`. In `logs\play.log`, find:
   - `pipelines: every queued one is made, the title gets its input` with
     `kept_ahead > 0` (the used ones are made and kept);
   - later, `pipelines: after the hold (...)` lines. In places you already
     visited, `after_hold_compiled = 0` and `after_hold_by_title_threads = 0`,
     and `after_hold_loaded` stays near 0.

   A new area or a new effect can still add a few, which the next run then
   has.

## What "100%" means here

Every pipeline the title has created in **some** run (`created-pipelines.bin`),
plus every quad variant a draw asked for, has a valid blob for the current
driver stamp before input is given. Every pipeline that has been drawn with
(up to the cap) is made and kept. The title never says ahead of time what it
will create, so a pipeline it has never created cannot be prepared. The only
residue is the first draw of a pipeline that was created but never drawn with.
That costs a blob load (milliseconds), not a compile.

## Log lines

- `pipelines used by draws in earlier runs: kept made from the menu's hold on`:
  `listed`, `kept`, `run`, `max`.
- `pipelines: those of the title's creations in earlier runs are queued`:
  `used_by_draws_first`.
- `host adapter: the stamp of its pipeline blobs' folder` and
  `pipeline blobs: this adapter's and driver's entries`.
- `pipeline blobs: the folder of earlier runs (no driver stamp) is now this driver's`:
  the one-time rename.
- `pipeline quarantine: ...`: diary on, suspects, and pipelines kept out.
- `pipelines: after the hold (...)`: `after_hold_compiled`,
  `after_hold_loaded`, `after_hold_by_title_threads`, `kept_ahead`,
  `refused_listed`.

## Housekeeping

- Old `blobs-w<stamp>` folders from earlier drivers are not deleted
  automatically, because a driver rollback or a second GPU would need them.
  Delete them by hand when you are sure.
- To reset the quarantine, delete `bad-pipelines.txt` and `suspects.txt`
  (in `cache\pipelines\`). With `LARP_QUARANTINE=0` the listed ones are
  compiled and nothing is added, but the file is kept.
- To go back to the old behaviour, set `LARP_KEEP_USED_MAX=0` and
  `LARP_QUAD_WAIT=1` (in `tools\jogar-larp.bat`). `LARP_KEEP_USED_MAX=0`
  only turns the retention off: `used-pipelines.txt` is still written and
  is not emptied.
- Memory: each pipeline kept holds about its blob's size in host memory. With
  8000 kept, that is roughly 1 GB (an estimate: 11.7 GB for about 95,000).
  Lower `LARP_KEEP_USED_MAX` if memory is tight.

## Going back to an older larp.exe

The first run of this build renames `cache\pipelines\blobs\` to
`cache\pipelines\blobs-w<stamp>\`. A `larp.exe` from before this branch knows
only `blobs\`: started after the rename it finds no blobs, makes a new, empty
`blobs\` and **compiles everything again** into it (about 17 GB and the long
hold of a first run).

To go back without that, before starting the old `larp.exe`, rename the
stamped folder back (in `Larp\cache\pipelines\`, with the game closed):

```
cd /d D:\GTA6\GTA6.Xbox.v1.0.2.1\larp\Larp\cache\pipelines
ren blobs-w<stamp> blobs
```

(`<stamp>` is the folder's 16 hex digits; the log line `pipeline blobs: this
adapter's and driver's entries` names it.) If an old `larp.exe` already made
a new `blobs\`, delete or move that one first. When this build starts again
it renames `blobs\` to the stamped folder once more, nothing recompiled.

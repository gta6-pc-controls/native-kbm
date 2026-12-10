//! Whether the title's frame reset may run now (build 1.0.2.1; study
//! `RE\ui\crash-graficos-sair-analise.md`, 07/12).
//!
//! The frame reset (`g_frame_reset_request` `0x75de420`, the 48 callbacks
//! of the list `0x75ddc20` that `0x2473560` runs on the render thread)
//! makes the renderer's resources again. Its 12th callback, `0x3292f80`,
//! frees and makes again the cascade shadows' shader (`[0x84dca20]`,
//! `0x328f990` then `0xcc1f50`). The cascade shadow phase keeps a copy of
//! that pointer (`phase + 0x49e0`, written by `0x7b4fc0`), and the frame
//! rendered right after a reset made while the game is in play used the
//! freed one: the crashes of 07/12 at `0x5387616` and `0x5387667` (two to
//! four "Subrender" threads at once, in the cascade job `0x111c550`).
//!
//! The console build never asks for the reset in play from its menus (its
//! settings menu has no Graphics tab). The layer can: the title's own page
//! turned back on (`larp_hle::graphicsmenu`), the F10 menu's options that
//! take effect "by the title's frame reset", a change of upscaler
//! (`crate::dlss`) and the experimental HUD. While the game is in play
//! those wait for the next start; at the start screen and in the menus
//! before the story loads, the reset runs as before.
//!
//! "In play": the title's in-game tick (`frame_game_state_ingame_tick_q`,
//! `larp_game::hooks::Hooks::ingame_tick`) ran in the last
//! [`IN_PLAY_MS`]. It runs every frame of the game in play, the pause menu
//! included (the Reflex lines count its sleeps there), and not on the
//! loading screen.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// The game counts as in play this long after its last in-game tick.
pub const IN_PLAY_MS: u64 = 1500;

static EPOCH: OnceLock<Instant> = OnceLock::new();
/// Milliseconds since [`EPOCH`] of the last in-game tick, plus one (0:
/// none yet).
static LAST_TICK: AtomicU64 = AtomicU64::new(0);
/// What [`in_play`] said last, for the log of its changes.
static SAID: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The title's update thread runs an in-game tick (called at its entry).
pub fn ingame_tick() {
    LAST_TICK.store(now_ms() + 1, Relaxed);
}

/// Whether a tick last seen at `last` (milliseconds plus one, 0 for none)
/// still counts as in play at `now`.
fn in_play_at(last: u64, now: u64) -> bool {
    last != 0 && last <= now + 1 && now + 1 < last + IN_PLAY_MS
}

/// The game is in play: a frame reset now would free resources the next
/// frame still uses (module comment), so nothing of the layer asks for one.
pub fn in_play() -> bool {
    let on = in_play_at(LAST_TICK.load(Relaxed), now_ms());
    if SAID.swap(on, Relaxed) != on {
        if on {
            tracing::info!(
                "frame reset guard: the game is in play (the in-game tick runs): the title's frame reset is not asked for; the settings that need it wait for the next start, their rows are locked"
            );
        } else {
            tracing::info!(
                "frame reset guard: the game is not in play (no in-game tick for {IN_PLAY_MS} ms): the settings that need the title's frame reset take effect at once again"
            );
        }
    }
    on
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_tick_is_not_in_play() {
        assert!(!in_play_at(0, 0));
        assert!(!in_play_at(0, 10_000));
    }

    #[test]
    fn a_recent_tick_is_in_play_until_the_window_ends() {
        // A tick at 1000 ms is stored as 1001.
        assert!(in_play_at(1001, 1000));
        assert!(in_play_at(1001, 1000 + IN_PLAY_MS - 1));
        assert!(!in_play_at(1001, 1000 + IN_PLAY_MS));
        assert!(!in_play_at(1001, 60_000));
    }
}

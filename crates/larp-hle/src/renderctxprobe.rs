//! Render context probe (build 1.0.2.1; RVAs from the preferred base
//! `0x140000000`). Measurement only, off by default: `LARP_RENDER_CTX_PROBE=1`.
//! Study: `RE\ui\crash-graficos-sair-analise.md` (07/12).
//!
//! Question it answers: after the title's frame reset frees and makes again
//! the cascade shadows' shader (`[0x84dca20]`, callback `0x3292f80`:
//! `0x328f990` frees it, `0xcc1f50` makes it), does the cascade job
//! `0x111c550` still bind the freed one, and was the copy it binds
//! (`phase + 0x49e0`, stored by `0x7b4fc0`) made before or after the reset,
//! on which thread (H1 of the study: the frame rendered right after the
//! reset was prepared before it).
//!
//! How, with nothing of the title changed (`larp_loader::callhook`, each
//! call's 5 bytes checked first):
//! - `0x7b50c3`, the `call 0x688e10` in `0x7b4fc0` four instructions before
//!   its `mov [rsi + 0x49e0], rax` of `[0x84dca20]`: the shader the phase
//!   is about to keep ("prepare");
//! - `0x3292f9a` (`call 0x328f990`) and `0x3292f9f` (`call 0xcc1f50`) in
//!   the reset's callback: the shader freed, and the moment it is made again;
//! - `0x111cb2a`, the job's `call 0x53872b0` (the call both crashes came
//!   through): the thread's shader `ctx = [[gs:0x58] + 0x1298]` against the
//!   global, and the effect `[ctx]` and its table `[[ctx] + 0xc68]`.
//!
//! Every read of the title's memory goes through `crate::memcheck`. The log:
//! every reset's two steps; the prepares and the jobs of the frames around
//! it (thread, frame, pointers); any job whose shader is not the global's
//! (the use after free) and any null table, the first ones of each reset;
//! every ~5 s a count.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

/// `[0x84dca20]`: the cascade shadows' shader (`0xcc1f50`: `"cascadeshadows"`).
const SHADER_GLOBAL: usize = 0x084d_ca20;
/// The job's call `0x111cb2a -> 0x53872b0`.
const JOB_SITE: usize = 0x0111_cb2a;
const JOB_TARGET: usize = 0x0538_72b0;
/// In `0x7b4fc0`: `call 0x688e10` before the store of the global into
/// `phase + 0x49e0` (`0x7b50da`).
const PREPARE_SITE: usize = 0x007b_50c3;
const PREPARE_TARGET: usize = 0x0068_8e10;
/// In the reset's callback `0x3292f80`.
const FREE_SITE: usize = 0x0329_2f9a;
const FREE_TARGET: usize = 0x0328_f990;
const MAKE_SITE: usize = 0x0329_2f9f;
const MAKE_TARGET: usize = 0x00cc_1f50;
/// The thread's shader in the title's TLS block 0 (`0x53872f6`) and the
/// effect's table read at `0x5387660`.
const TLS_CTX: usize = 0x1298;
const EFFECT_TABLE: usize = 0xc68;
/// Around each reset: the prepares and jobs logged whatever they hold.
const AROUND: u64 = 12;
/// Mismatches logged per reset (and before the first one).
const MISMATCHES_PER_RESET: u64 = 20;

static BASE: AtomicUsize = AtomicUsize::new(0);
static JOBS: AtomicU64 = AtomicU64::new(0);
static PREPARES: AtomicU64 = AtomicU64::new(0);
static MISMATCHES: AtomicU64 = AtomicU64::new(0);
static NULLS: AtomicU64 = AtomicU64::new(0);
/// Resets seen (frees of the shader), and what was logged since the last.
static RESETS: AtomicU64 = AtomicU64::new(0);
static JOBS_SINCE: AtomicU64 = AtomicU64::new(0);
static PREPARES_SINCE: AtomicU64 = AtomicU64::new(0);
static MISMATCHES_SINCE: AtomicU64 = AtomicU64::new(0);
/// The shader the last prepare kept, and the one the last reset freed.
static LAST_PREPARED: AtomicUsize = AtomicUsize::new(0);
static FREED: AtomicUsize = AtomicUsize::new(0);
static LAST_SUMMARY: Mutex<Option<Instant>> = Mutex::new(None);

fn thread() -> u32 {
    // SAFETY: a plain thread query.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

fn read_usize(at: usize) -> usize {
    if at == 0 {
        return 0;
    }
    // SAFETY: title memory no Rust value owns, read through the guarded copy.
    unsafe { crate::memcheck::read::<usize>(at) }.unwrap_or(0)
}

fn global() -> usize {
    match BASE.load(Relaxed) {
        0 => 0,
        base => read_usize(base + SHADER_GLOBAL),
    }
}

/// The title's TLS block 0 of this thread (`[gs:0x58]` then its first slot,
/// as `0x53872e8..0x53872f3` reads it).
fn tls_block() -> usize {
    let array: usize;
    // SAFETY: reads the running thread's TEB field `ThreadLocalStoragePointer`.
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags)) };
    read_usize(array)
}

/// Before `0x688e10` in `0x7b4fc0`: the shader the phase keeps next.
unsafe extern "C" fn prepare(_regs: *mut larp_loader::callhook::Regs) {
    PREPARES.fetch_add(1, Relaxed);
    let g = global();
    let was = LAST_PREPARED.swap(g, Relaxed);
    let since = PREPARES_SINCE.fetch_add(1, Relaxed);
    if g != was || (RESETS.load(Relaxed) != 0 && since < AROUND) {
        tracing::info!(
            thread = thread(),
            frame = larp_gpu::frame::current(),
            resets = RESETS.load(Relaxed),
            since_reset = since,
            shader = format_args!("{g:#x}"),
            before = format_args!("{was:#x}"),
            "render ctx probe: prepare (0x7b4fc0) keeps the cascade shader in phase+0x49e0"
        );
    }
}

/// Before `0x328f990` in the reset's callback: the shader about to be freed.
unsafe extern "C" fn freeing(_regs: *mut larp_loader::callhook::Regs) {
    let g = global();
    FREED.store(g, Relaxed);
    let resets = RESETS.fetch_add(1, Relaxed) + 1;
    JOBS_SINCE.store(0, Relaxed);
    PREPARES_SINCE.store(0, Relaxed);
    MISMATCHES_SINCE.store(0, Relaxed);
    tracing::warn!(
        thread = thread(),
        frame = larp_gpu::frame::current(),
        resets,
        shader = format_args!("{g:#x}"),
        last_prepared = format_args!("{:#x}", LAST_PREPARED.load(Relaxed)),
        "render ctx probe: the frame reset frees the cascade shader (0x3292f80 -> 0x328f990)"
    );
}

/// Before `0xcc1f50` in the reset's callback: the shader is made again.
unsafe extern "C" fn making(_regs: *mut larp_loader::callhook::Regs) {
    tracing::info!(
        thread = thread(),
        frame = larp_gpu::frame::current(),
        global_now = format_args!("{:#x}", global()),
        "render ctx probe: the frame reset makes the cascade shader again (0xcc1f50; the next prepare or job shows the new one)"
    );
}

/// Before `0x53872b0` at [`JOB_SITE`], on the render worker that runs the job.
unsafe extern "C" fn job(_regs: *mut larp_loader::callhook::Regs) {
    let jobs = JOBS.fetch_add(1, Relaxed) + 1;
    let block = tls_block();
    let ctx = if block == 0 { 0 } else { read_usize(block + TLS_CTX) };
    let effect = read_usize(ctx);
    let table = if effect < 0x1_0000 { 0 } else { read_usize(effect + EFFECT_TABLE) };
    let g = global();
    let since = JOBS_SINCE.fetch_add(1, Relaxed);
    let stale = ctx != g;
    let freed = ctx != 0 && ctx == FREED.load(Relaxed);
    if table == 0 {
        NULLS.fetch_add(1, Relaxed);
    }
    let log_around = RESETS.load(Relaxed) != 0 && since < AROUND;
    let log_bad = (stale || table == 0) && MISMATCHES_SINCE.fetch_add(1, Relaxed) < MISMATCHES_PER_RESET;
    if stale {
        MISMATCHES.fetch_add(1, Relaxed);
    }
    if log_bad {
        tracing::warn!(
            thread = thread(),
            frame = larp_gpu::frame::current(),
            resets = RESETS.load(Relaxed),
            since_reset = since,
            ctx = format_args!("{ctx:#x}"),
            global = format_args!("{g:#x}"),
            freed_by_the_last_reset = freed,
            effect = format_args!("{effect:#x}"),
            table = format_args!("{table:#x}"),
            last_prepared = format_args!("{:#x}", LAST_PREPARED.load(Relaxed)),
            "render ctx probe: the cascade job binds a shader that is not the global one (0x5387616/0x5387667 read it)"
        );
    } else if log_around {
        tracing::info!(
            thread = thread(),
            frame = larp_gpu::frame::current(),
            resets = RESETS.load(Relaxed),
            since_reset = since,
            ctx = format_args!("{ctx:#x}"),
            global = format_args!("{g:#x}"),
            effect = format_args!("{effect:#x}"),
            table = format_args!("{table:#x}"),
            "render ctx probe: a cascade job after the reset"
        );
    }
    let mut last = LAST_SUMMARY.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_none_or(|t| t.elapsed().as_secs() >= 5) {
        *last = Some(Instant::now());
        drop(last);
        tracing::info!(
            jobs,
            prepares = PREPARES.load(Relaxed),
            resets = RESETS.load(Relaxed),
            mismatches = MISMATCHES.load(Relaxed),
            nulls = NULLS.load(Relaxed),
            "render ctx probe: the last ~5 s"
        );
    }
}

/// Places the probe when `LARP_RENDER_CTX_PROBE` is on.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(base: usize) {
    if !larp_core::switch::on("LARP_RENDER_CTX_PROBE") {
        return;
    }
    BASE.store(base, Relaxed);
    let sites: [(&str, usize, usize, larp_loader::callhook::Before); 4] = [
        ("cascade job 0x111cb2a -> 0x53872b0", JOB_SITE, JOB_TARGET, job),
        ("prepare 0x7b50c3 -> 0x688e10", PREPARE_SITE, PREPARE_TARGET, prepare),
        ("reset free 0x3292f9a -> 0x328f990", FREE_SITE, FREE_TARGET, freeing),
        ("reset make 0x3292f9f -> 0xcc1f50", MAKE_SITE, MAKE_TARGET, making),
    ];
    for (what, site, target, before) in sites {
        // SAFETY: the caller's promise; `redirect_call` checks the call's bytes.
        match unsafe { larp_loader::callhook::redirect_call(base + site, base + target, before) } {
            Ok(()) => tracing::info!(site = what, "render ctx probe: placed (log only)"),
            Err(e) => tracing::warn!(site = what, "render ctx probe: not placed: {e}"),
        }
    }
}

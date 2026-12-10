//! The compiles in flight, kept in a diary on disk, and the pipelines that
//! ended a process in the driver's compiler kept out of later runs.
//!
//! Adapted from the Darner (GPL-3.0-or-later): its offline `darner warm`
//! compiles in child processes and writes the pipeline a child died on to
//! `warm-bad.txt`, against a fingerprint of the translator and the driver
//! (`apps/darner/src/warm.rs`, `bad_keys`; there from TaynanGT's Vice-Tay#316
//! and BlueCatsz's Belobug#294). Here the compiles run in the title's own
//! process (`super::make`), so the diary takes the child's place:
//!
//! - Before the host compiles a pipeline with no blob (`super::blobs::pipeline`)
//!   `B <name> <folder>` goes to `inflight-<pid>.log` beside the blobs, and
//!   `E <name> <folder>` when the call returns, each a plain `WriteFile`
//!   (no buffer: a crash loses nothing written before it). A run that ends
//!   cleanly writes `X` (`super::blobs::end`, the preload's exit).
//! - The first make of the next run reads the diaries of processes that are
//!   gone: one without `X` ended mid-run, and each `B` there without its `E`
//!   was being compiled at that moment. Those become suspects
//!   (`suspects.txt`, `<name> <folder>`).
//! - A suspect is compiled alone ([`SUSPECT_GATE`]): if the process dies
//!   while it is the **only** `B` open in its diary (and the diary has no
//!   `X`), that one is the culprit and goes to `bad-pipelines.txt`
//!   ([`judge`]). With more than one open, none is blamed: all of them are
//!   (or stay) suspects. One that compiles is a suspect no more.
//! - A compute pipeline is never kept out: its `B` carries `compute`, and a
//!   crash with it alone in flight is only said in the log.
//! - A pipeline in `bad-pipelines.txt` under this run's folder is not
//!   compiled: its creation fails (said once), as a refused one does.
//!   `LARP_QUARANTINE=0` neither keeps any out nor adds to the file (and
//!   compiles suspects side by side); the diary is written either way.
//!
//! `<folder>` is the blobs' folder (`blobs-w<stamp>`, `blobs-<vkd3d host>`):
//! a pipeline's name changes with its translation, the folder with the
//! adapter and its driver, so a driver update tries them all again.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

const SUSPECTS_FILE: &str = "suspects.txt";
const BAD_FILE: &str = "bad-pipelines.txt";
const LOG_PREFIX: &str = "inflight-";
const LOG_SUFFIX: &str = ".log";
/// The third word of a compute pipeline's `B` and `E`.
const COMPUTE: &str = "compute";

/// Held by the thread compiling a suspect: one at a time, so a crash names
/// one culprit.
static SUSPECT_GATE: Mutex<()> = Mutex::new(());

struct State {
    /// The blobs' folder's name: what the lines of this run are under.
    folder: String,
    /// This process's diary.
    log: Option<Mutex<std::fs::File>>,
    /// Suspects under this run's folder, and the files' lines of others.
    suspects: Mutex<HashSet<String>>,
    other_suspects: Vec<String>,
    any_suspect: AtomicBool,
    bad: HashSet<String>,
    /// Quarantined names said in the log already.
    said: Mutex<HashSet<String>>,
}

/// Whether the quarantine is on (`LARP_QUARANTINE`, on unless `0`).
fn quarantine_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_QUARANTINE").is_none_or(|v| v != "0"))
}

/// The diary and the quarantine, set up on the first compile: by then the
/// host device and the blobs' folder are known.
fn state() -> Option<&'static State> {
    static STATE: OnceLock<Option<State>> = OnceLock::new();
    // Not decided before the folder is known.
    if STATE.get().is_none() {
        super::blobs::entries_name()?;
    }
    STATE.get_or_init(set_up).as_ref()
}

fn set_up() -> Option<State> {
    let dir = super::blobs::dir()?.clone();
    let folder = super::blobs::entries_name()?;
    let (mut suspects, mut other_suspects) = (HashSet::new(), Vec::new());
    for line in std::fs::read_to_string(dir.join(SUSPECTS_FILE)).unwrap_or_default().lines() {
        match split(line) {
            Some((name, f)) if f == folder => {
                suspects.insert(name.to_owned());
            }
            Some(_) => other_suspects.push(line.to_owned()),
            None => {}
        }
    }
    let mut bad: HashSet<String> = std::fs::read_to_string(dir.join(BAD_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(split)
        .filter(|(_, f)| *f == folder)
        .map(|(name, _)| name.to_owned())
        .collect();
    // The diaries of processes that are gone.
    let me = std::process::id();
    let mut promoted = Vec::new();
    let mut new_suspects = 0usize;
    let mut changed = false;
    for (pid, path) in diaries(&dir) {
        if pid == me || alive(pid) {
            continue;
        }
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).into_owned();
        let open = scan(&text);
        changed |= !open.is_empty();
        let verdict = judge(&open, &folder, &mut suspects, quarantine_on());
        for line in verdict.other {
            if !other_suspects.contains(&line) {
                other_suspects.push(line);
            }
        }
        if !verdict.compute.is_empty() {
            tracing::warn!(
                pipelines = ?verdict.compute,
                "pipeline quarantine: the process ended while the driver compiled this compute pipeline alone; \
                 compute pipelines are never kept out, it stays a suspect"
            );
        }
        if open.len() > 1 {
            tracing::info!(
                open = open.len(),
                "pipeline quarantine: an earlier run ended with several compiles in flight; none is blamed, all \
                 are suspects"
            );
        }
        for line in verdict.promoted {
            if let Some((name, _)) = split(&line) {
                bad.insert(name.to_owned());
            }
            promoted.push(line);
        }
        new_suspects += verdict.new_suspects;
        let _ = std::fs::remove_file(&path);
    }
    if !promoted.is_empty() {
        let appended = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(BAD_FILE))
            .and_then(|mut f| f.write_all(promoted.iter().map(|l| format!("{l}\n")).collect::<String>().as_bytes()));
        if let Err(e) = appended {
            tracing::warn!(error = %e, "pipeline quarantine: bad-pipelines.txt not written");
        }
        tracing::warn!(
            pipelines = ?promoted,
            "pipeline quarantine: the process ended while the driver compiled this pipeline alone; it is kept out \
             from now on (bad-pipelines.txt; LARP_QUARANTINE=0 compiles it)"
        );
    }
    let state = State {
        folder,
        log: open_diary(&dir, me),
        any_suspect: AtomicBool::new(!suspects.is_empty()),
        suspects: Mutex::new(suspects),
        other_suspects,
        bad,
        said: Mutex::new(HashSet::new()),
    };
    if changed {
        state.save_suspects(&dir);
    }
    tracing::info!(
        folder = %state.folder,
        suspects = state.suspects.lock().unwrap_or_else(|e| e.into_inner()).len(),
        new_suspects,
        quarantined = state.bad.len(),
        quarantine = quarantine_on(),
        "pipeline quarantine: diary of compiles in flight on (suspects are compiled one at a time)"
    );
    Some(state)
}

impl State {
    /// Writes `suspects.txt` anew (to a temporary name, renamed over it).
    fn save_suspects(&self, dir: &Path) {
        let mut text = String::new();
        for line in &self.other_suspects {
            text.push_str(line);
            text.push('\n');
        }
        for name in self.suspects.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            text.push_str(&format!("{name} {}\n", self.folder));
        }
        if let Err(e) = super::created::write_whole(&dir.join(SUSPECTS_FILE), text.as_bytes()) {
            tracing::warn!(error = %e, "pipeline quarantine: suspects.txt not written");
        }
    }

    fn line(&self, mark: char, name: &str, compute: bool) {
        if let Some(log) = &self.log {
            let tail = if compute { " compute" } else { "" };
            let _ = log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .write_all(format!("{mark} {name} {}{tail}\n", self.folder).as_bytes());
        }
    }

    /// `name` compiled (or loaded): a suspect no more.
    fn cleared(&self, name: &str) {
        if !self.any_suspect.load(Relaxed) {
            return;
        }
        let left = {
            let mut suspects = self.suspects.lock().unwrap_or_else(|e| e.into_inner());
            if !suspects.remove(name) {
                return;
            }
            suspects.len()
        };
        self.any_suspect.store(left > 0, Relaxed);
        tracing::info!(pipeline = name, left, "pipeline quarantine: a suspect compiled, it is a suspect no more");
        if let Some(dir) = super::blobs::dir() {
            self.save_suspects(dir);
        }
    }

    fn is_suspect(&self, name: &str) -> bool {
        self.any_suspect.load(Relaxed) && self.suspects.lock().unwrap_or_else(|e| e.into_inner()).contains(name)
    }
}

/// `inflight-<pid>.log` files in `dir`, by pid.
fn diaries(dir: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    read.filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let pid = name.strip_prefix(LOG_PREFIX)?.strip_suffix(LOG_SUFFIX)?.parse().ok()?;
            Some((pid, e.path()))
        })
        .collect()
}

/// Opens this process's diary, empty.
fn open_diary(dir: &Path, pid: u32) -> Option<Mutex<std::fs::File>> {
    match std::fs::File::create(dir.join(format!("{LOG_PREFIX}{pid}{LOG_SUFFIX}"))) {
        Ok(file) => Some(Mutex::new(file)),
        Err(e) => {
            tracing::warn!(error = %e, "pipeline quarantine: no diary of compiles in flight");
            None
        }
    }
}

/// Whether the process `pid` is running.
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    const STILL_ACTIVE: u32 = 259;
    // SAFETY: plain calls; the handle is closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        ok && code == STILL_ACTIVE
    }
}

/// What the compiles left open by one diary of a process that is gone
/// ([`scan`]) make of the suspects under `folder` ([`judge`]).
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Verdict {
    /// `<name> <folder>` lines for `bad-pipelines.txt`.
    promoted: Vec<String>,
    /// Compute suspects that were alone in flight: said, not kept out.
    compute: Vec<String>,
    /// Suspects added under `folder`.
    new_suspects: usize,
    /// Open lines under other folders, kept in `suspects.txt` as they are.
    other: Vec<String>,
}

/// A suspect is blamed (`promoted`) only when it is the one `B` open in
/// its diary (`open`, which is empty for a diary with `X`), it is not a
/// compute pipeline and the quarantine is on. Every other open one becomes
/// (or stays) a suspect.
pub(crate) fn judge(open: &[String], folder: &str, suspects: &mut HashSet<String>, quarantine: bool) -> Verdict {
    let mut verdict = Verdict::default();
    let alone = open.len() == 1;
    for line in open {
        let Some((name, f)) = split(line) else { continue };
        if f != folder {
            verdict.other.push(format!("{name} {f}"));
            continue;
        }
        let compute = line.split_whitespace().nth(2) == Some(COMPUTE);
        if alone && suspects.contains(name) {
            if compute {
                verdict.compute.push(format!("{name} {f}"));
                continue;
            }
            if quarantine {
                suspects.remove(name);
                verdict.promoted.push(format!("{name} {f}"));
                continue;
            }
        }
        verdict.new_suspects += usize::from(suspects.insert(name.to_owned()));
    }
    verdict
}

/// `<name> <folder>` of a line.
fn split(line: &str) -> Option<(&str, &str)> {
    let mut words = line.split_whitespace();
    let (name, folder) = (words.next()?, words.next()?);
    (name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit())).then_some((name, folder))
}

/// The `<name> <folder>` of each `B` of a diary without its `E`, in the
/// order begun; none if the diary ends cleanly (an `X` line). A last line
/// cut short (no newline) is not read.
pub(crate) fn scan(log: &str) -> Vec<String> {
    let whole = match log.rfind('\n') {
        Some(end) => &log[..end],
        None => return Vec::new(),
    };
    let mut open: HashMap<&str, i64> = HashMap::new();
    let mut order = Vec::new();
    for line in whole.lines() {
        if line == "X" || line.starts_with("X ") {
            return Vec::new();
        }
        let Some((mark, rest)) = line.split_once(' ') else { continue };
        match mark {
            "B" => {
                let n = open.entry(rest).or_insert(0);
                if *n == 0 && !order.contains(&rest) {
                    order.push(rest);
                }
                *n += 1;
            }
            "E" => {
                if let Some(n) = open.get_mut(rest) {
                    *n = (*n - 1).max(0);
                }
            }
            _ => {}
        }
    }
    order.into_iter().filter(|r| open.get(r).is_some_and(|n| *n > 0)).map(str::to_owned).collect()
}

/// A compile of the pipeline `name` in flight ([`before_make`]): its `E` is
/// written when dropped, and a suspect's gate let go.
pub(crate) struct Making {
    name: String,
    compute: bool,
    suspect: bool,
    _gate: Option<MutexGuard<'static, ()>>,
}

impl Drop for Making {
    fn drop(&mut self) {
        if let Some(s) = state() {
            s.line('E', &self.name, self.compute);
            if self.suspect {
                s.cleared(&self.name);
            }
        }
    }
}

/// Before the host compiles the pipeline `name` with no blob: `Err` if it
/// is quarantined (said once); else its `B` is in the diary, and a suspect
/// holds the gate, until the returned value is dropped. A compute pipeline
/// (`compute`) is never refused: one listed in `bad-pipelines.txt` is only
/// said.
pub(crate) fn before_make(name: &str, compute: bool) -> Result<Option<Making>, ()> {
    let Some(s) = state() else { return Ok(None) };
    if quarantine_on() && s.bad.contains(name) {
        let first = s.said.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_owned());
        if compute {
            if first {
                tracing::warn!(
                    pipeline = name,
                    label = %super::blobs::label_text(),
                    "pipeline quarantine: a compute pipeline in bad-pipelines.txt is compiled anyway (compute is \
                     never kept out)"
                );
            }
        } else {
            if first {
                tracing::warn!(
                    pipeline = name,
                    label = %super::blobs::label_text(),
                    "pipeline quarantine: not compiled, it ended an earlier run in the driver's compiler \
                     (bad-pipelines.txt; LARP_QUARANTINE=0 compiles it)"
                );
            }
            return Err(());
        }
    }
    let suspect = s.is_suspect(name);
    let gate = (suspect && quarantine_on()).then(|| SUSPECT_GATE.lock().unwrap_or_else(|e| e.into_inner()));
    s.line('B', name, compute);
    Ok(Some(Making { name: name.to_owned(), compute, suspect, _gate: gate }))
}

/// The pipeline `name` was created from its blob: not a suspect.
pub(crate) fn loaded(name: &str) {
    if let Some(s) = state() {
        s.cleared(name);
    }
}

/// The run ends cleanly: what is in flight now did not end it.
pub(crate) fn clean_end() {
    if let Some(s) = state() {
        s.line('X', "", false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "fedcba9876543210fedcba9876543210";

    #[test]
    fn scan_finds_begun_without_end() {
        let log = format!("B {A} blobs-w1\nB {B} blobs-w1\nE {A} blobs-w1\n");
        assert_eq!(scan(&log), vec![format!("{B} blobs-w1")]);
    }

    #[test]
    fn scan_takes_duplicated_ends_and_repeats() {
        let log = format!("B {A} f\nE {A} f\nE {A} f\nB {A} f\n");
        assert_eq!(scan(&log), vec![format!("{A} f")]);
        let log = format!("B {A} f\nE {A} f\nE {A} f\n");
        assert!(scan(&log).is_empty());
    }

    #[test]
    fn scan_ignores_a_cut_last_line_and_clean_ends() {
        let log = format!("B {A} f\nE {A} f\nB {B} f\nE {B}");
        assert_eq!(scan(&log), vec![format!("{B} f")]);
        let log = format!("B {A} f\nX \n");
        assert!(scan(&log).is_empty());
        assert!(scan("").is_empty());
        assert!(scan(&format!("B {A} f")).is_empty());
    }

    #[test]
    fn scan_keeps_the_compute_mark() {
        let log = format!("B {A} f compute\nB {B} f\nE {B} f\n");
        assert_eq!(scan(&log), vec![format!("{A} f compute")]);
        let log = format!("B {A} f compute\nE {A} f compute\n");
        assert!(scan(&log).is_empty());
    }

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn judge_blames_a_suspect_only_when_it_is_the_one_open() {
        let mut suspects = set(&[A]);
        let open = scan(&format!("B {B} f\nE {B} f\nB {A} f\n"));
        let v = judge(&open, "f", &mut suspects, true);
        assert_eq!(v.promoted, vec![format!("{A} f")]);
        assert!(suspects.is_empty());
        assert_eq!(v.new_suspects, 0);
    }

    #[test]
    fn judge_blames_none_of_several_open() {
        // A suspect in flight with another open one: both are suspects, none bad.
        let mut suspects = set(&[A]);
        let open = scan(&format!("B {A} f\nB {B} f\n"));
        let v = judge(&open, "f", &mut suspects, true);
        assert!(v.promoted.is_empty());
        assert_eq!(suspects, set(&[A, B]));
        assert_eq!(v.new_suspects, 1);
    }

    #[test]
    fn judge_makes_a_new_open_one_a_suspect_not_bad() {
        let mut suspects = HashSet::new();
        let v = judge(&scan(&format!("B {A} f\n")), "f", &mut suspects, true);
        assert!(v.promoted.is_empty());
        assert_eq!(suspects, set(&[A]));
        assert_eq!(v.new_suspects, 1);
    }

    #[test]
    fn judge_never_blames_compute() {
        let mut suspects = set(&[A]);
        let v = judge(&scan(&format!("B {A} f compute\n")), "f", &mut suspects, true);
        assert!(v.promoted.is_empty());
        assert_eq!(v.compute, vec![format!("{A} f")]);
        assert_eq!(suspects, set(&[A]));
    }

    #[test]
    fn judge_blames_none_with_the_quarantine_off() {
        let mut suspects = set(&[A]);
        let v = judge(&scan(&format!("B {A} f\n")), "f", &mut suspects, false);
        assert!(v.promoted.is_empty());
        assert_eq!(suspects, set(&[A]));
    }

    #[test]
    fn judge_blames_none_after_a_clean_end() {
        let mut suspects = set(&[A]);
        let v = judge(&scan(&format!("B {A} f\nX  f\n")), "f", &mut suspects, true);
        assert_eq!(v, Verdict::default());
        assert_eq!(suspects, set(&[A]));
    }

    #[test]
    fn judge_keeps_other_folders_lines() {
        let mut suspects = set(&[A]);
        let v = judge(&scan(&format!("B {A} g\n")), "f", &mut suspects, true);
        assert!(v.promoted.is_empty());
        assert_eq!(v.other, vec![format!("{A} g")]);
        assert_eq!(suspects, set(&[A]));
    }

    #[test]
    fn split_takes_names_of_32_hex_digits() {
        assert_eq!(split(&format!("{A} blobs-w1")), Some((A, "blobs-w1")));
        assert_eq!(split("short blobs"), None);
        assert_eq!(split(A), None);
    }
}

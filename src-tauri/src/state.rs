//! Saving and telling the engine is one step inside `AppState` (`persist` for settings, `save_into` for the library); commands never send saved data themselves.
//!
//! `AppState`: the settings, the library, their file paths and the engine handle. Nothing outside this file writes either one.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TrySendError;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use light_core::engine::UiCommand;
use light_core::library::Library;

use crate::commands::{Pick, Selection, Status, StripStatus, Thresholds};
use crate::library_store;
use crate::runtime::{Input, RuntimeHandle};
use crate::settings::{self, Settings};
use crate::strip_store;
use crate::wizard::session::{Emit, Wizard};

/// The most the app waits at exit for the wizard to revoke its cloud session: the request already in
/// flight (10 s timeout) plus the revoke (10 s). It returns as soon as the run ends, and at once
/// when no wizard runs, so only a hanging network makes quitting slow.
const QUIT_WAIT: std::time::Duration = std::time::Duration::from_secs(22);

/// The most the app waits at exit for the engine to save the detector references.
const ENGINE_DONE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Mutable app state shared with the commands.
pub struct AppState {
    /// The last status the engine thread published.
    status: Mutex<Status>,
    settings: Mutex<Settings>,
    /// Where the settings file lives; set at startup.
    settings_path: Mutex<Option<std::path::PathBuf>>,
    library: Mutex<Library>,
    /// `library.json`; set at startup.
    library_path: Mutex<Option<std::path::PathBuf>>,
    runtime: Mutex<Option<RuntimeHandle>>,
    /// Read by the engine thread: status goes out only while this is true (popover or editor shows).
    visible: Arc<AtomicBool>,
    popover_shown: AtomicBool,
    editor_shown: AtomicBool,
    wizard: Wizard,
    /// When the last editor identify went out (see `identify_gate`).
    identify_at: Mutex<Option<std::time::Instant>>,
    /// Inputs `deliver` could not queue yet, in order (see `deliver`).
    backlog: Arc<Mutex<Backlog>>,
    /// The backups already rotated in this launch: they rotate on the first real edit only.
    rotated: AtomicBool,
}

#[derive(Default)]
struct Backlog {
    waiting: std::collections::VecDeque<Input>,
    /// An `engine-news` thread is working through `waiting`.
    draining: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            status: Mutex::new(Status::initial()),
            settings: Mutex::new(Settings::default()),
            settings_path: Mutex::new(None),
            library: Mutex::new(Library::builtin(10)),
            library_path: Mutex::new(None),
            runtime: Mutex::new(None),
            visible: Arc::new(AtomicBool::new(false)),
            popover_shown: AtomicBool::new(false),
            editor_shown: AtomicBool::new(false),
            wizard: Wizard::default(),
            identify_at: Mutex::new(None),
            backlog: Arc::default(),
            rotated: AtomicBool::new(false),
        }
    }
}

/// The live set exists (else the first) and the pinned palette belongs to it (else Auto).
fn keep_live_valid(lib: &mut Library) {
    if lib.current_set().is_none()
        && let Some(first) = lib.sets.first()
    {
        lib.active_set = first.id;
    }
    let pin = lib.active_palette;
    if pin.is_some_and(|p| lib.current_set().is_none_or(|s| !s.palettes.contains(&p))) {
        lib.active_palette = None;
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    /// Loads the settings file (defaults on any problem) and remembers its path.
    pub fn init_settings(&self, path: std::path::PathBuf) {
        *lock(&self.settings) = settings::load(&path);
        *lock(&self.settings_path) = Some(path);
    }

    /// Loads the library file (built-ins for `segments` on any problem) and remembers its path.
    pub fn init_library(&self, path: std::path::PathBuf, segments: u8) {
        let phrase_bars = lock(&self.settings).phrase_bars;
        *lock(&self.library) = library_store::load(&path, segments, phrase_bars);
        *lock(&self.library_path) = Some(path);
    }

    /// A library that was never saved is just the first-run built-ins: rebuild it for the strip's new
    /// segment count. A saved one is the user's: `adapt_library` resizes it (after a backup).
    pub(crate) fn adapt_library(&self, segments: u8) -> Result<Option<Library>, String> {
        if let Some(lib) = self.rebuild_unsaved_library(segments) {
            return Ok(Some(lib));
        }
        let Some(path) = lock(&self.library_path).clone().filter(|p| p.exists()) else {
            return Ok(None);
        };
        // One lock from the snapshot to the save: an editor save in between is not overwritten.
        let mut cur = lock(&self.library);
        if cur.segments() == segments {
            return Ok(None);
        }
        backup_library(&path, cur.segments())?;
        let mut resized = with_wired(&cur, segments);
        keep_live_valid(&mut resized);
        self.save_into(&mut cur, resized).map(Some)
    }

    /// Tells the engine about the new strip. The library was already handed over by the save that
    /// adapted it; the strip change follows it in order because both go through `deliver`.
    pub(crate) fn hand_over(&self, cfg: strip_store::StripConfig) {
        self.deliver(Input::StripChanged(cfg));
    }

    fn rebuild_unsaved_library(&self, segments: u8) -> Option<Library> {
        let path = lock(&self.library_path).clone()?;
        let mut current = lock(&self.library);
        if path.exists() || current.segments() == segments {
            return None;
        }
        *current = Library::builtin(segments);
        self.deliver(Input::Library(Box::new(current.clone())));
        Some(current.clone())
    }

    pub fn library(&self) -> Library {
        lock(&self.library).clone()
    }

    /// Steps the active set or palette by one, wrapping, and saves it like an editor save. One lock
    /// from read to save: a concurrent editor save cannot be overwritten with a stale copy.
    pub fn select(&self, pick: Pick, delta: i8) -> Result<Selection, String> {
        if delta != 1 && delta != -1 {
            return Err("delta must be -1 or 1".into());
        }
        let mut current = lock(&self.library);
        let mut lib = current.clone();
        let step = |len: usize, at: usize| {
            if delta > 0 {
                (at + 1) % len
            } else {
                (at + len - 1) % len
            }
        };
        match pick {
            Pick::Set => {
                let at = lib
                    .sets
                    .iter()
                    .position(|s| s.id == lib.active_set)
                    .unwrap_or(0);
                lib.active_set = lib.sets[step(lib.sets.len().max(1), at)..]
                    .first()
                    .ok_or("no sets")?
                    .id;
                keep_live_valid(&mut lib);
            }
            Pick::Palette => {
                // Auto sits at both ends of the wrap: Auto, p1 .. pn, Auto.
                let mut ring = vec![None];
                ring.extend(
                    lib.current_set()
                        .into_iter()
                        .flat_map(|s| &s.palettes)
                        .map(|p| Some(*p)),
                );
                let at = ring
                    .iter()
                    .position(|p| *p == lib.active_palette)
                    .unwrap_or(0);
                lib.active_palette = ring[step(ring.len(), at)];
            }
        }
        self.save_into(&mut current, lib).map(|l| Selection::of(&l))
    }

    /// Makes `id` the live set (Sets button); a pin the new set does not hold goes back to Auto.
    pub fn set_live_set(&self, id: u32) -> Result<Selection, String> {
        let mut current = lock(&self.library);
        if !current.sets.iter().any(|s| s.id == id) {
            return Err("No such set.".into());
        }
        let mut lib = current.clone();
        lib.active_set = id;
        keep_live_valid(&mut lib);
        self.save_into(&mut current, lib).map(|l| Selection::of(&l))
    }

    /// Validates, assigns ids to new entries, persists, swaps, then tells the engine. Any failure keeps the previous
    /// library on disk and in memory; messages never echo the input.
    pub(crate) fn save_library(&self, mut new: Library) -> Result<Library, String> {
        let mut current = lock(&self.library);
        // The editor never moves the live selection; only the popover does.
        new.active_set = current.active_set;
        new.active_palette = current.active_palette;
        keep_live_valid(&mut new);
        self.save_into(&mut current, new)
    }

    /// Validates, writes, swaps, then hands the library to the engine, all under the caller's library
    /// lock, so saves are handed over in order; `deliver` keeps their order (inputs sent with
    /// `send` do not wait behind its backlog). Lock order: `library` -> `library_path` -> `runtime` (released) -> backlog; never take `library` while holding `runtime`.
    fn save_into(&self, current: &mut Library, mut new: Library) -> Result<Library, String> {
        let path = lock(&self.library_path)
            .clone()
            .ok_or("library unavailable")?;
        // A re-paired strip with another segment count: the sequences follow the new shape.
        if new.segments() != current.segments() {
            new.resize_segments(new.segments());
        }
        new.validate().map_err(|e| e.to_string())?;
        library_store::assign_ids(current, &mut new).map_err(str::to_string)?;
        // A step of the live selection is not an edit: it must not push real edits out of the backups.
        let real_edit = Library {
            active_set: new.active_set,
            active_palette: new.active_palette,
            ..current.clone()
        } != new;
        // Once per launch: five quick edits must not push the previous session's state out of the backups.
        let rotate = real_edit && !self.rotated.load(Ordering::Relaxed);
        library_store::save(&path, &new, rotate).map_err(|e| {
            log::warn!("library not saved: {e}");
            "library not saved".to_string()
        })?;
        self.rotated.fetch_or(rotate, Ordering::Relaxed);
        *current = new.clone();
        self.deliver(Input::Library(Box::new(new.clone())));
        Ok(new)
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    /// Overlays the UI's changed fields on the current settings under one lock, so a field it
    /// did not name keeps whatever another window or Rust set meanwhile. The patch is untrusted:
    /// unknown keys and bad values fail the typed parse or `validate`, with a fixed message.
    pub(crate) fn patch_settings(
        &self,
        patch: serde_json::Map<String, serde_json::Value>,
    ) -> Result<Settings, String> {
        let mut cur = lock(&self.settings);
        let serde_json::Value::Object(mut merged) =
            serde_json::to_value(&*cur).map_err(|_| "settings not valid")?
        else {
            return Err("settings not valid".into());
        };
        merged.extend(patch.into_iter().filter(|(k, _)| k != "detectorByInput"));
        let new = serde_json::from_value::<Settings>(serde_json::Value::Object(merged))
            .map_err(|_| "settings not valid")?;
        Self::persist(self, &mut cur, new)
    }

    /// Edits the current settings and saves them under one lock: a concurrent edit of another
    /// field cannot be overwritten by a stale copy.
    pub fn save_settings_with(&self, edit: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
        let mut cur = lock(&self.settings);
        let mut new = cur.clone();
        edit(&mut new);
        Self::persist(self, &mut cur, new)
    }

    /// Validates, writes, swaps, then hands the save to the engine, all under the caller's settings
    /// lock, so saves are handed over in order; `deliver` keeps their order (inputs sent with
    /// `send` do not wait behind its backlog). Lock order: `settings` -> `settings_path` -> `runtime` (released) -> backlog; never take `settings` while holding `runtime`.
    fn persist(&self, cur: &mut Settings, mut new: Settings) -> Result<Settings, String> {
        new.round_thresholds();
        new.validate()?;
        new.switch_input(cur);
        let path = lock(&self.settings_path)
            .clone()
            .ok_or("settings unavailable")?;
        settings::save(&path, &new).map_err(|e| {
            log::warn!("settings not saved: {e}");
            "settings not saved".to_string()
        })?;
        *cur = new.clone();
        self.deliver(Input::Settings(new.clone()));
        Ok(new)
    }

    /// Saves the lights switch and hands it to the engine under the same settings lock; while the
    /// queue is full the news is delayed, never failed, and keeps its order among `deliver` calls.
    pub(crate) fn set_lights(&self, on: bool) -> Result<(), String> {
        let mut cur = lock(&self.settings);
        let mut new = cur.clone();
        new.lights_on = on;
        Self::persist(self, &mut cur, new)?;
        self.deliver(Input::Ui(UiCommand::Lights(on)));
        Ok(())
    }

    /// The engine picked the only MIDI source by itself: keep it (a failed save is logged by
    /// `save_settings_with`; the choice still holds until restart).
    pub fn remember_midi_source(&self, name: &str) {
        let _ = self.save_settings_with(|s| s.midi_source = Some(name.to_string()));
    }

    /// Saves the Detection panel's thresholds (range-checked by `Settings::validate`); the rest of
    /// the settings stay as they are.
    pub(crate) fn set_thresholds(&self, t: Thresholds) -> Result<Settings, String> {
        self.save_settings_with(|s| {
            (s.calm_kick_db, s.calm_high_db, s.riser_db) =
                (t.calm_kick_db, t.calm_high_db, t.riser_db);
        })
    }

    pub(crate) fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    pub(crate) fn wizard(&self) -> &Wizard {
        &self.wizard
    }

    pub(crate) fn identify_at(&self) -> &Mutex<Option<std::time::Instant>> {
        &self.identify_at
    }

    pub fn set_status(&self, s: Status) {
        *lock(&self.status) = s;
    }

    /// The strip state alone, kept current while the popover is hidden (status is published only
    /// while it shows); the editor decides pairing vs shape from it.
    pub fn set_strip(&self, strip: StripStatus) {
        lock(&self.status).strip = strip;
    }

    pub fn visible_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.visible)
    }

    /// Called once at startup: a drainer started for an earlier runtime would keep that runtime's sender.
    pub fn set_runtime(&self, handle: RuntimeHandle) {
        *lock(&self.runtime) = Some(handle);
    }

    /// Queues an input for the engine thread; never blocks.
    pub(crate) fn send(&self, input: Input) -> Result<(), String> {
        let guard = lock(&self.runtime);
        let handle = guard.as_ref().ok_or("engine not running")?;
        handle.tx.try_send(input).map_err(|e| match e {
            TrySendError::Full(_) => "engine busy".to_string(),
            TrySendError::Disconnected(_) => "engine stopped".to_string(),
        })
    }

    /// Switching a preview or the calibration off must not be dropped by a full queue.
    pub(crate) fn send_off(&self, input: Input) -> Result<(), String> {
        if lock(&self.runtime).is_none() {
            return Err("engine not running".into());
        }
        self.deliver(input);
        Ok(())
    }

    pub(crate) fn send_strip_pause(&self, pause: bool) {
        self.deliver(Input::StripPause(pause));
    }

    /// For news that must not be lost (a pause that got lost would leave the strip offline; a saved
    /// library the engine never hears of; meters that never stop). Inputs sent through `deliver`
    /// arrive in the order delivered: on a full queue they wait in one backlog that a single
    /// `engine-news` thread drains with a blocking `send`; `send` does not wait behind the backlog.
    /// While the engine runs, its inputs are dropped only if the OS refuses to start the drainer thread; with no engine (never set, or stopped) they are discarded.
    /// Never blocks, never fails. Lock order: data lock -> backlog; `runtime` is taken and released
    /// (to clone the sender) before the backlog lock, which is never held across a blocking `send`.
    fn deliver(&self, input: Input) {
        let Some(tx) = lock(&self.runtime).as_ref().map(|h| h.tx.clone()) else {
            return;
        };
        let mut b = lock(&self.backlog);
        // Direct send only with nothing waiting, under the lock, so it cannot overtake the backlog.
        let input = if b.waiting.is_empty() && !b.draining {
            match tx.try_send(input) {
                Ok(()) | Err(TrySendError::Disconnected(_)) => return,
                Err(TrySendError::Full(input)) => input,
            }
        } else {
            input
        };
        // shortcut: unbounded backlog, bound it if anything periodic ever uses deliver
        b.waiting.push_back(input);
        if b.draining {
            return;
        }
        b.draining = true;
        let backlog = Arc::clone(&self.backlog);
        let spawned = std::thread::Builder::new()
            .name("engine-news".into())
            .spawn(move || {
                loop {
                    let next = {
                        let mut b = lock(&backlog);
                        let next = b.waiting.pop_front();
                        if next.is_none() {
                            b.draining = false;
                        }
                        next
                    };
                    let Some(next) = next else { return };
                    if tx.send(next).is_err() {
                        let mut b = lock(&backlog);
                        b.waiting.clear();
                        b.draining = false;
                        return;
                    }
                }
            });
        if let Err(e) = spawned {
            // No drainer: drop the backlog rather than leave inputs stuck behind `draining`.
            log::warn!("engine news not delivered: {e}");
            b.waiting.clear();
            b.draining = false;
        }
    }

    /// Called by the tray when the popover shows or hides.
    pub fn set_popover_visible(&self, visible: bool) {
        self.set_popover(visible, "tray");
    }

    /// The popover's own report (document visibility): it knows best whether it is on screen.
    pub fn popover_reports_visible(&self, visible: bool) {
        self.set_popover(visible, "webview");
    }

    fn set_popover(&self, visible: bool, who: &str) {
        if self.popover_shown.swap(visible, Ordering::Relaxed) != visible {
            log::debug!("popover visible={visible} (set by {who})");
        }
        self.refresh_visible();
    }

    /// Called when the editor window opens or closes: it shows the live readout.
    pub fn set_editor_visible(&self, visible: bool) {
        self.editor_shown.store(visible, Ordering::Relaxed);
        self.refresh_visible();
    }

    fn refresh_visible(&self) {
        let any =
            self.popover_shown.load(Ordering::Relaxed) || self.editor_shown.load(Ordering::Relaxed);
        self.visible.store(any, Ordering::Relaxed);
        if any && self.send(Input::PopoverShown).is_err() {
            log::debug!("a window shown but the engine did not get the news");
        }
    }

    /// `strip.json` next to the settings file.
    pub(crate) fn strip_path(&self) -> Result<std::path::PathBuf, String> {
        let path = lock(&self.settings_path).clone();
        path.and_then(|p| p.parent().map(|d| d.join("strip.json")))
            .ok_or_else(|| "settings unavailable".to_string())
    }

    /// Editor window closed: revoke and forget whatever the wizard holds.
    pub fn editor_closed(&self, emit: &Emit) {
        self.wizard.cancel(emit);
        self.deliver(Input::DetectionWatch(false));
        self.deliver(Input::PreviewPalette(None));
        self.deliver(Input::Calibrate(false));
    }

    /// App exit: a running wizard is cancelled (its cloud session revoked) before the engine stops.
    pub fn quit(&self, emit: &Emit) {
        self.wizard.shutdown(emit, QUIT_WAIT);
        self.deliver(Input::Quit);
        // Taken out of the lock: nothing else may wait on it while this waits for the engine.
        let handle = lock(&self.runtime).take();
        if let Some(h) = handle {
            // A closed channel (engine already gone) returns at once.
            let _ = h.done.recv_timeout(ENGINE_DONE_WAIT);
        }
    }
}

/// Copies the saved library to `<file>.pre-<segments>seg` (`.N` appended when taken) before a resize
/// drops what no longer fits. Never overwrites a copy; a failed copy leaves nothing behind.
fn backup_library(path: &std::path::Path, segments: u8) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let fail = |e: std::io::Error| {
        log::warn!("library backup not written: {e}");
        "Could not back up the library.".to_string()
    };
    // Never looser than the library itself.
    let source_mode = std::fs::metadata(path).map_err(fail)?.permissions().mode() & 0o777;
    for i in 0..100 {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".pre-{segments}seg"));
        if i > 0 {
            name.push(format!(".{i}"));
        }
        let target = path.with_file_name(name);
        let out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(source_mode)
            .open(&target);
        let mut out = match out {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(fail(e)),
        };
        let copied =
            std::fs::File::open(path).and_then(|mut src| std::io::copy(&mut src, &mut out));
        if let Err(e) = copied {
            let _ = std::fs::remove_file(&target);
            return Err(fail(e));
        }
        return Ok(());
    }
    Err("Too many library backups.".into())
}

/// The shape with exactly `n` pieces: the first ones stay; new ones continue from the last piece in
/// its direction (one cell per step). shortcut: clamps at the grid edge instead of wrapping a row.
fn with_wired(lib: &Library, n: u8) -> Library {
    use light_core::library::{GRID, Piece};
    let mut out = lib.clone();
    out.shape.pieces.truncate(usize::from(n));
    while out.shape.pieces.len() < usize::from(n) {
        let last = out.shape.pieces.last().copied().unwrap_or(Piece {
            x: 0.0,
            y: 0.0,
            angle: 0,
            len: 1,
        });
        let (dx, dy): (f32, f32) = match last.angle {
            90 => (0.0, 1.0),
            180 => (-1.0, 0.0),
            270 => (0.0, -1.0),
            0 => (1.0, 0.0),
            a => {
                let (sin, cos) = f32::from(a).to_radians().sin_cos();
                (cos, sin)
            }
        };
        let step = f32::from(last.len.max(1));
        out.shape.pieces.push(Piece {
            x: dx.mul_add(step, last.x).clamp(0.0, GRID),
            y: dy.mul_add(step, last.y).clamp(0.0, GRID),
            ..last
        });
    }
    out
}

impl AppState {
    /// Resizes the shape and the sequences to `n` pieces and saves the library, then saves the wired
    /// count in `strip.json` (mode and key untouched).
    pub(crate) fn set_wired(&self, n: u8) -> Result<Library, String> {
        let path = self.strip_path()?;
        let cfg = strip_store::load(&path).map_err(|_| "No strip saved yet.".to_string())?;
        if !(1..=cfg.reported).contains(&n) {
            return Err("Wired segments must be between 1 and what the strip reports.".into());
        }
        // Library first: if it fails, strip.json is not left ahead of it. One lock from the
        // snapshot to the save: an editor save in between is not overwritten.
        let lib = {
            let mut cur = lock(&self.library);
            if n < cur.segments()
                && lock(&self.library_path)
                    .as_deref()
                    .is_some_and(std::path::Path::exists)
            {
                let path = lock(&self.library_path).clone().unwrap_or_default();
                backup_library(&path, cur.segments())?;
            }
            let mut resized = with_wired(&cur, n);
            keep_live_valid(&mut resized);
            self.save_into(&mut cur, resized)?
        };
        // Re-checked under the store lock: the file may have changed since the snapshot.
        let saved = match strip_store::update(&path, |c| {
            let ok = c.id == cfg.id && (1..=c.reported).contains(&n);
            if ok {
                c.segments = n;
            }
            ok
        }) {
            Ok(Some(saved)) => saved,
            Ok(None) => {
                log::warn!("strip file changed meanwhile, wired count not saved");
                return Err("Strip not saved.".into());
            }
            Err(e) => {
                log::warn!("strip file not saved: {e}");
                return Err("Strip not saved.".into());
            }
        };
        self.deliver(Input::StripChanged(saved));
        Ok(lib)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_editor_switches_the_preview_off() {
        let (state, rx) = full_queue();
        let emit: Emit = Arc::new(|_| {});
        state.editor_closed(&emit);
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        let got: Vec<Input> = (0..3)
            .map(|_| rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap())
            .collect();
        assert!(got.iter().any(|i| matches!(i, Input::PreviewPalette(None))));
        assert!(got.iter().any(|i| matches!(i, Input::Calibrate(false))));
    }

    #[test]
    fn quit_returns_at_once_when_the_engine_is_gone_and_waits_for_it_otherwise() {
        let state = AppState::default();
        let emit: Emit = Arc::new(|_| {});
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let (done_tx, done) = std::sync::mpsc::sync_channel(1);
        state.set_runtime(RuntimeHandle { tx, done });
        let t = std::time::Instant::now();
        std::thread::scope(|s| {
            s.spawn(move || {
                assert!(matches!(rx.recv(), Ok(Input::Quit)));
                std::thread::sleep(std::time::Duration::from_millis(100));
                done_tx.send(()).unwrap();
            });
            state.quit(&emit);
        });
        assert!(t.elapsed() >= std::time::Duration::from_millis(100));
        // Engine thread gone: both ends dropped, no wait.
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        drop(rx);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        let t = std::time::Instant::now();
        state.quit(&emit);
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn quit_does_not_hold_the_runtime_lock_while_waiting_for_the_engine() {
        let state = AppState::default();
        let emit: Emit = Arc::new(|_| {});
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let (done_tx, done) = std::sync::mpsc::sync_channel(1);
        let (got_tx, got) = std::sync::mpsc::channel();
        state.set_runtime(RuntimeHandle { tx, done });
        std::thread::scope(|s| {
            s.spawn(|| state.quit(&emit));
            s.spawn(move || {
                assert!(matches!(rx.recv(), Ok(Input::Quit)));
                got_tx.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(600));
                done_tx.send(()).unwrap();
            });
            got.recv().unwrap();
            // Engine commands from other threads (the tray, the UI) are not stuck behind quit.
            let t = std::time::Instant::now();
            let _ = state.send(Input::PopoverShown);
            assert!(t.elapsed() < std::time::Duration::from_millis(300));
        });
    }

    #[test]
    fn popover_report_sets_the_flag_and_wakes_the_engine() {
        let state = AppState::default();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        let flag = state.visible_flag();
        state.popover_reports_visible(true);
        assert!(flag.load(Ordering::Relaxed));
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        state.popover_reports_visible(false);
        assert!(!flag.load(Ordering::Relaxed));
    }

    #[test]
    fn status_flows_while_either_window_shows() {
        let state = AppState::default();
        let flag = state.visible_flag();
        assert!(!flag.load(Ordering::Relaxed));
        state.set_editor_visible(true);
        assert!(flag.load(Ordering::Relaxed));
        state.set_popover_visible(true);
        state.set_editor_visible(false);
        assert!(flag.load(Ordering::Relaxed), "the popover still shows");
        state.set_popover_visible(false);
        assert!(
            !flag.load(Ordering::Relaxed),
            "both hidden: nothing is sent"
        );
    }

    #[test]
    fn saving_another_input_swaps_the_detector_settings_and_persists_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let state = AppState::default();
        state.init_settings(path.clone());
        let a = state
            .save_settings_with(|s| {
                *s = Settings {
                    audio_input: Some("A".into()),
                    sensitivity: 9,
                    ..s.clone()
                }
            })
            .unwrap();
        assert_eq!(a.sensitivity, 5, "A is new: defaults");
        state
            .save_settings_with(|s| {
                *s = Settings {
                    sensitivity: 9,
                    ..a
                }
            })
            .unwrap();
        let sys = state
            .save_settings_with(|s| {
                *s = Settings {
                    audio_input: None,
                    ..s.clone()
                }
            })
            .unwrap();
        assert_eq!(sys.sensitivity, 5);
        let back = state
            .save_settings_with(|s| {
                *s = Settings {
                    audio_input: Some("A".into()),
                    ..s.clone()
                }
            })
            .unwrap();
        assert_eq!(back.sensitivity, 9);
        assert_eq!(settings::load(&path), back, "persisted");
    }

    #[test]
    fn concurrent_settings_edits_do_not_lose_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::default());
        state.init_settings(dir.path().join("settings.json"));
        let a = Arc::clone(&state);
        let source = std::thread::spawn(move || {
            for _ in 0..50 {
                a.remember_midi_source("IAC");
            }
        });
        for i in 0..50_u8 {
            let t = Thresholds {
                calm_kick_db: f32::from(10 + i % 10),
                calm_high_db: 12.0,
                riser_db: 7.0,
            };
            state.set_thresholds(t).unwrap();
        }
        source.join().unwrap();
        let s = state.settings();
        assert_eq!(s.midi_source.as_deref(), Some("IAC"));
        assert!((s.calm_kick_db - 19.0).abs() < 1e-4);
    }

    #[test]
    fn thresholds_validated_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let state = AppState::default();
        state.init_settings(path.clone());
        let t = |kick, high, riser| Thresholds {
            calm_kick_db: kick,
            calm_high_db: high,
            riser_db: riser,
        };
        let saved = state.set_thresholds(t(20.0, 10.0, 5.0)).unwrap();
        assert_eq!(
            (saved.calm_kick_db, saved.calm_high_db, saved.riser_db),
            (20.0, 10.0, 5.0)
        );
        assert_eq!(settings::load(&path), saved, "persisted");
        for bad in [
            t(7.0, 12.0, 7.0),
            t(31.0, 12.0, 7.0),
            t(16.0, 5.0, 7.0),
            t(16.0, 25.0, 7.0),
            t(16.0, 12.0, 0.9),
            t(16.0, 12.0, 16.0),
            t(7.9, 12.0, 7.0),
            t(16.0, 12.0, 15.1),
            t(f32::NAN, 12.0, 7.0),
            t(16.0, f32::INFINITY, 7.0),
        ] {
            assert!(state.set_thresholds(bad).is_err());
        }
        assert_eq!(state.settings(), saved, "a refused value changes nothing");
        assert!(
            serde_json::from_str::<Thresholds>(r#"{"calmKickDb":"x","calmHighDb":12,"riserDb":7}"#)
                .is_err()
        );
    }

    #[test]
    fn thresholds_keep_tenths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let state = AppState::default();
        state.init_settings(path.clone());
        let saved = state
            .set_thresholds(Thresholds {
                calm_kick_db: 14.3,
                calm_high_db: 10.5,
                riser_db: 6.7,
            })
            .unwrap();
        assert_eq!(
            (saved.calm_kick_db, saved.calm_high_db, saved.riser_db),
            (14.3, 10.5, 6.7)
        );
        assert_eq!(settings::load(&path), saved);
    }

    #[test]
    fn thresholds_round_to_tenths() {
        let state = AppState::default();
        state.init_settings(tempfile::tempdir().unwrap().keep().join("settings.json"));
        let saved = state
            .set_thresholds(Thresholds {
                calm_kick_db: 14.349,
                calm_high_db: 10.0,
                riser_db: 6.76,
            })
            .unwrap();
        assert!((saved.calm_kick_db - 14.3).abs() < 1e-4);
        assert!((saved.riser_db - 6.8).abs() < 1e-4);
    }

    #[test]
    fn strip_state_is_readable_without_a_status_publish() {
        let state = AppState::default();
        let on = StripStatus::Connected {
            name: "dj".into(),
            segments: 12,
            reported: 12,
            ip: None,
        };
        state.set_strip(on.clone());
        assert_eq!(lock(&state.status).strip, on);
    }

    #[test]
    fn turning_preview_or_calibration_off_survives_a_full_queue() {
        let (state, rx) = full_queue();
        assert!(state.send_off(Input::PreviewPalette(None)).is_ok());
        assert!(state.send_off(Input::Calibrate(false)).is_ok());
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        let got: Vec<Input> = (0..2)
            .map(|_| rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap())
            .collect();
        assert!(got.iter().any(|i| matches!(i, Input::PreviewPalette(None))));
        assert!(got.iter().any(|i| matches!(i, Input::Calibrate(false))));
    }

    fn lib_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::default();
        state.init_library(dir.path().join("library.json"), 10);
        (dir, state)
    }

    /// Like `lib_state`, with a saved library that has sequences.
    fn seeded_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::default();
        let path = dir.path().join("library.json");
        crate::library_store::save(&path, &crate::library_store::seeded_builtin(10), true).unwrap();
        state.init_library(path, 10);
        (dir, state)
    }

    #[test]
    fn unsaved_builtin_library_follows_the_strip_but_a_saved_one_does_not() {
        let (dir, state) = lib_state();
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        assert_eq!(state.rebuild_unsaved_library(10), None, "same count");
        assert!(rx.try_recv().is_err(), "nothing rebuilt, nothing told");
        let lib = state.rebuild_unsaved_library(12).expect("rebuilt");
        assert!(matches!(rx.try_recv(), Ok(Input::Library(l)) if *l == lib && l.segments() == 12));
        assert!(rx.try_recv().is_err());
        assert_eq!((lib.segments(), lib.validate()), (12, Ok(())));
        assert_eq!(state.library(), lib);
        assert_eq!(lib.sets[0].name, "Auto");
        // Once saved it is the user's.
        state.save_library(lib.clone()).unwrap();
        assert!(dir.path().join("library.json").exists());
        assert_eq!(state.rebuild_unsaved_library(6), None);
        assert_eq!(state.library(), lib);
    }

    #[test]
    fn a_new_segment_count_adapts_the_saved_library_and_backs_it_up() {
        let (dir, state) = lib_state();
        let mut mine = state.library();
        mine.sets[0].name = "Mine".into();
        state.save_library(mine).unwrap();
        let before = std::fs::read(dir.path().join("library.json")).unwrap();
        let lib = state.adapt_library(6).unwrap().expect("adapted");
        assert_eq!((lib.segments(), lib.validate()), (6, Ok(())));
        assert_eq!(lib.sets[0].name, "Mine", "the user's show survives");
        assert!(lib.sequences.iter().all(|(_, s)| s.validate(6).is_ok()));
        assert_eq!(state.library(), lib);
        assert_eq!(
            std::fs::read(dir.path().join("library.json.pre-10seg")).unwrap(),
            before
        );
        assert_eq!(state.adapt_library(6).unwrap(), None, "same count");
    }

    #[test]
    fn a_failed_backup_leaves_the_library_alone() {
        let (dir, state) = lib_state();
        state.save_library(state.library()).unwrap();
        let path = dir.path().join("library.json");
        let before = std::fs::read(&path).unwrap();
        // The copy cannot read its source: a directory stands where the file was.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(state.adapt_library(6).is_err());
        assert_eq!(state.library().segments(), 10);
        assert!(
            !dir.path().join("library.json.pre-10seg").exists(),
            "no partial copy"
        );
        drop(before);
    }

    #[test]
    fn shrinking_the_wired_count_backs_the_library_up() {
        let (dir, state) = state_with_strip(10, 10);
        state.save_library(state.library()).unwrap();
        state.set_wired(6).unwrap();
        assert!(dir.path().join("library.json.pre-10seg").exists());
    }

    fn strip_cfg(segments: u8) -> strip_store::StripConfig {
        strip_store::StripConfig {
            id: "abc".into(),
            name: "n".into(),
            local_key: secrecy::SecretString::from("0123456789abcdef"),
            segments,
            reported: 10,
            last_ip: None,
        }
    }

    #[test]
    fn the_wizard_strip_reaches_the_engine_when_the_queue_is_full() {
        let (state, rx) = full_queue();
        state.hand_over(strip_cfg(6));
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        assert!(matches!(rx.recv(), Ok(Input::StripChanged(c)) if c.segments == 6));
    }

    #[test]
    fn a_wizard_save_tells_the_engine_the_library_once_then_the_strip() {
        let (_dir, state) = lib_state();
        state.save_library(state.library()).unwrap();
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        assert!(state.adapt_library(6).unwrap().is_some());
        // The retry: nothing left to adapt, and the engine already has the library.
        assert_eq!(state.adapt_library(6).unwrap(), None);
        state.hand_over(strip_cfg(6));
        assert!(matches!(rx.try_recv(), Ok(Input::Library(l)) if l.segments() == 6));
        assert!(matches!(rx.try_recv(), Ok(Input::StripChanged(_))));
        assert!(rx.try_recv().is_err(), "nothing else is queued");
    }

    #[test]
    fn the_backup_is_never_looser_than_the_library() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, state) = lib_state();
        state.save_library(state.library()).unwrap();
        let path = dir.path().join("library.json");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        backup_library(&path, 10).unwrap();
        let mode = std::fs::metadata(dir.path().join("library.json.pre-10seg"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    fn state_with_strip(n: u8, m: u8) -> (tempfile::TempDir, AppState) {
        let (dir, state) = lib_state();
        *lock(&state.settings_path) = Some(dir.path().join("settings.json"));
        let cfg = strip_store::StripConfig {
            id: "abc".into(),
            name: "n".into(),
            local_key: secrecy::SecretString::from("0123456789abcdef"),
            segments: n,
            reported: m,
            last_ip: None,
        };
        strip_store::save(&dir.path().join("strip.json"), &cfg).unwrap();
        (dir, state)
    }

    #[test]
    fn connected_status_carries_the_reported_count() {
        let s = StripStatus::Connected {
            name: "dj".into(),
            segments: 8,
            reported: 10,
            ip: None,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(
            (v["segments"].as_u64(), v["reported"].as_u64()),
            (Some(8), Some(10))
        );
    }

    #[test]
    fn connected_status_shows_only_a_private_ip() {
        let mut c = strip_store::StripConfig {
            id: "bf1234".into(),
            name: "dj".into(),
            local_key: secrecy::SecretString::from("0123456789abcdef"),
            segments: 8,
            reported: 10,
            last_ip: Some("192.168.1.42".parse().unwrap()),
        };
        let json = |c: &strip_store::StripConfig| {
            serde_json::to_value(crate::strip::connected_status(c)).unwrap()
        };
        assert_eq!(json(&c)["ip"], "192.168.1.42");
        c.last_ip = Some("8.8.8.8".parse().unwrap());
        assert!(json(&c).get("ip").is_none());
    }

    #[test]
    fn growing_continues_along_an_off_axis_piece() {
        let mut lib = Library::builtin(1);
        lib.shape.pieces[0] = light_core::library::Piece {
            x: 10.0,
            y: 10.0,
            angle: 45,
            len: 1,
        };
        let grown = with_wired(&lib, 2);
        let p = grown.shape.pieces[1];
        assert!(
            (p.x - 10.707).abs() < 0.01 && (p.y - 10.707).abs() < 0.01,
            "{p:?}"
        );
    }

    #[test]
    fn set_wired_segments_keeps_existing_pieces() {
        let (dir, state) = state_with_strip(10, 10);
        let before = state.library();
        let lib = state.set_wired(8).unwrap();
        assert_eq!(lib.shape.pieces, before.shape.pieces[..8]);
        let cfg = strip_store::load(&dir.path().join("strip.json")).unwrap();
        assert_eq!((cfg.segments, cfg.reported), (8, 10));
        // Growing continues the row after the last piece; the others are untouched.
        let lib = state.set_wired(10).unwrap();
        assert_eq!(lib.shape.pieces[..8], before.shape.pieces[..8]);
        assert_eq!((lib.shape.pieces[9].x, lib.shape.pieces[9].y), (9.0, 0.0));
        assert_eq!(lib.validate(), Ok(()));
        assert!(state.set_wired(0).is_err());
        assert!(state.set_wired(11).is_err());
    }

    #[test]
    fn a_resize_clears_a_pin_outside_the_live_set() {
        let (_dir, state) = state_with_strip(10, 10);
        let mut lib = state.library();
        let mut club = lib.sets[0].clone();
        club.id = 900;
        club.palettes = vec![lib.palettes[0].0];
        let outside = lib.palettes[1].0;
        lib.sets.push(club);
        let saved = state.save_library(lib).unwrap();
        {
            let mut cur = lock(&state.library);
            cur.active_set = saved.sets[1].id;
            cur.active_palette = Some(outside);
        }
        let lib = state.set_wired(6).unwrap();
        assert_eq!(lib.active_palette, None);
        assert_eq!(state.library().active_palette, None);
    }

    #[test]
    fn a_resize_keeps_an_edit_saved_at_the_same_time() {
        use std::sync::Barrier;
        let (_dir, state) = state_with_strip(10, 10);
        state.save_library(state.library()).unwrap();
        // `backup_library` keeps at most 100 copies: 100 rounds = 50 shrinks stay under it.
        for round in 0..100u32 {
            let n = if round % 2 == 0 { 6 } else { 10 };
            let name = format!("Edit {round}");
            let barrier = Barrier::new(2);
            std::thread::scope(|s| {
                s.spawn(|| {
                    let mut lib = state.library();
                    lib.sets[0].name = name.clone();
                    barrier.wait();
                    state.save_library(lib).unwrap();
                });
                s.spawn(|| {
                    barrier.wait();
                    state.set_wired(n).unwrap();
                });
            });
            assert_eq!(state.library().sets[0].name, name, "round {round}");
        }
    }

    #[test]
    fn key_file_mode_stays_0600_after_resize() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, state) = state_with_strip(10, 10);
        state.set_wired(6).unwrap();
        let mode = std::fs::metadata(dir.path().join("strip.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn save_library_rejects_invalid_and_keeps_previous() {
        let (dir, state) = lib_state();
        let before = state.library();
        let mut bad = before.clone();
        bad.sets[0].palettes = vec![4242];
        let msg = state.save_library(bad).unwrap_err();
        assert!(msg.contains("palettes") && !msg.contains("4242"), "{msg}");
        assert_eq!(state.library(), before);
        assert!(!dir.path().join("library.json").exists());
    }

    #[test]
    fn saving_a_shape_with_another_piece_count_resizes_the_roles() {
        use light_core::library::Shape;
        use light_core::model::Role;
        let (dir, state) = seeded_state();
        for m in [12u8, 6] {
            let mut lib = state.library();
            lib.shape = Shape::row(m);
            let saved = state.save_library(lib).unwrap();
            assert_eq!(saved.segments(), m);
            for (_, q) in &saved.sequences {
                // The same predicate the engine uses to decide the library fits the strip.
                assert_eq!(q.validate(m), Ok(()));
            }
            if m == 12 {
                assert_eq!(saved.sequences[0].1.steps[0].roles[10..], [Role::Off; 2]);
            }
            assert_eq!(
                crate::library_store::load(&dir.path().join("library.json"), 10, 8),
                saved
            );
        }
        // A client that sends wrong-length roles for an unchanged shape is still refused.
        let mut bad = state.library();
        bad.sequences[0].1.steps[0].roles.pop();
        assert!(state.save_library(bad).is_err());
    }

    fn full_queue() -> (AppState, std::sync::mpsc::Receiver<Input>) {
        let state = AppState::default();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        tx.send(Input::PopoverShown).unwrap();
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        (state, rx)
    }

    #[test]
    fn switching_the_lights_is_saved_and_reaches_a_busy_engine() {
        let dir = tempfile::tempdir().unwrap();
        let (state, rx) = full_queue();
        state.init_settings(dir.path().join("settings.json"));
        let on = !state.settings().lights_on;
        state.set_lights(on).expect("saved");
        assert_eq!(
            settings::load(&dir.path().join("settings.json")).lights_on,
            on
        );
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        let got: Vec<Input> = (0..2)
            .map(|_| rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap())
            .collect();
        assert!(
            got.iter()
                .any(|i| matches!(i, Input::Ui(UiCommand::Lights(o)) if *o == on))
        );
    }

    #[test]
    fn a_failed_lights_save_does_not_switch_the_lights() {
        let state = AppState::default(); // no settings path: `persist` fails
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        assert!(state.set_lights(false).is_err());
        assert!(rx.try_recv().is_err());
    }

    fn settings_state(
        cap: usize,
    ) -> (
        tempfile::TempDir,
        AppState,
        std::sync::mpsc::Receiver<Input>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::default();
        state.init_settings(dir.path().join("settings.json"));
        let (tx, rx) = std::sync::mpsc::sync_channel(cap);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        (dir, state, rx)
    }

    #[test]
    fn a_settings_save_reaches_the_engine_when_the_queue_is_full() {
        let dir = tempfile::tempdir().unwrap();
        let (state, rx) = full_queue();
        state.init_settings(dir.path().join("settings.json"));
        let saved = state
            .save_settings_with(|s| s.brightness_pct = 40)
            .expect("saved: a busy engine is not a failed save");
        let t = Thresholds {
            calm_kick_db: 11.0,
            calm_high_db: 12.0,
            riser_db: 7.0,
        };
        state.set_thresholds(t).expect("saved");
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        let got: Vec<Input> = (0..2)
            .map(|_| rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap())
            .collect();
        assert!(
            got.iter()
                .any(|i| matches!(i, Input::Settings(s) if *s == saved))
        );
        assert!(got.iter().all(|i| matches!(i, Input::Settings(_))));
    }

    #[test]
    fn a_settings_save_tells_the_engine_exactly_what_is_on_disk() {
        let (dir, state, rx) = settings_state(4);
        state.save_settings_with(|s| s.lead_ms = 100).unwrap();
        let Ok(Input::Settings(told)) = rx.try_recv() else {
            panic!("not told")
        };
        assert_eq!(told, settings::load(&dir.path().join("settings.json")));
        assert!(rx.try_recv().is_err(), "told once");
    }

    #[allow(clippy::needless_pass_by_value)] // call sites pass a `json!` temporary
    fn patch(json: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        json.as_object().unwrap().clone()
    }

    #[test]
    fn a_patch_keeps_the_fields_it_does_not_name() {
        let (dir, state, _rx) = settings_state(4);
        state
            .save_settings_with(|s| s.midi_source = Some("IAC".into()))
            .unwrap();
        let saved = state
            .patch_settings(patch(serde_json::json!({ "leadMs": 50 })))
            .unwrap();
        assert_eq!(saved.lead_ms, 50);
        assert_eq!(saved.midi_source.as_deref(), Some("IAC"));
        assert_eq!(state.settings(), saved);
        assert_eq!(settings::load(&dir.path().join("settings.json")), saved);
    }

    #[test]
    fn a_patch_can_clear_a_name() {
        let (_dir, state, _rx) = settings_state(4);
        state
            .save_settings_with(|s| s.midi_source = Some("IAC".into()))
            .unwrap();
        let saved = state
            .patch_settings(patch(serde_json::json!({ "midiSource": null })))
            .unwrap();
        assert_eq!(saved.midi_source, None);
    }

    #[test]
    fn a_patch_with_an_unknown_field_is_refused() {
        let (_dir, state, rx) = settings_state(4);
        let before = state.settings();
        let err = state
            .patch_settings(patch(serde_json::json!({ "leadMs": 50, "nope": 1 })))
            .unwrap_err();
        assert!(!err.contains("nope"), "fixed message, no echo: {err}");
        assert_eq!(state.settings(), before);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_patch_out_of_range_changes_nothing() {
        let (dir, state, rx) = settings_state(4);
        let before = state.settings();
        assert!(
            state
                .patch_settings(patch(serde_json::json!({ "leadMs": 501 })))
                .is_err()
        );
        assert!(
            state
                .patch_settings(patch(serde_json::json!({ "leadMs": "x" })))
                .is_err()
        );
        assert_eq!(state.settings(), before);
        assert!(
            !dir.path().join("settings.json").exists()
                || settings::load(&dir.path().join("settings.json")) == before
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_patch_naming_the_detector_map_cannot_set_it() {
        let (_dir, state, _rx) = settings_state(4);
        let saved = state
            .patch_settings(patch(serde_json::json!({ "detectorByInput": { "X": {
                "sensitivity": 9, "calmKickDb": 20.0, "calmHighDb": 10.0, "riserDb": 8.0 } } })))
            .unwrap();
        assert!(saved.detector_by_input.is_empty());
    }

    #[test]
    fn a_patch_naming_a_malformed_detector_map_still_saves_its_other_fields() {
        let (_dir, state, _rx) = settings_state(4);
        let saved = state
            .patch_settings(patch(serde_json::json!({ "leadMs": 50,
                "detectorByInput": { "X": { "sensitivity": 99 } } })))
            .unwrap();
        assert_eq!(saved.lead_ms, 50);
        assert!(saved.detector_by_input.is_empty());
        assert_eq!(state.settings(), saved);
    }

    #[test]
    fn a_failed_settings_save_tells_the_engine_nothing() {
        let (_dir, state, rx) = settings_state(4);
        let before = state.settings();
        // 0 % is below the 10..=100 range of `Settings::validate`.
        assert!(state.save_settings_with(|s| s.brightness_pct = 0).is_err());
        assert_eq!(state.settings(), before);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_save_succeeds_when_the_engine_is_gone() {
        let (_dir, state, rx) = settings_state(4);
        drop(rx);
        assert!(state.save_settings_with(|s| s.lead_ms = 50).is_ok());
        assert_eq!(state.settings().lead_ms, 50);
    }

    #[test]
    fn remembering_the_midi_source_tells_the_engine_the_same_settings() {
        let (_dir, state, rx) = settings_state(4);
        state.remember_midi_source("IAC");
        assert!(
            matches!(rx.try_recv(), Ok(Input::Settings(s)) if s.midi_source.as_deref() == Some("IAC"))
        );
    }

    #[test]
    fn overflowed_deliveries_arrive_in_the_order_they_were_made() {
        let (state, rx) = full_queue();
        for n in 1..=40_u8 {
            state.deliver(Input::Identify(n));
        }
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        let got: Vec<u8> = (0..40)
            .map(
                |_| match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                    Ok(Input::Identify(n)) => n,
                    _ => panic!("lost"),
                },
            )
            .collect();
        assert_eq!(got, (1..=40).collect::<Vec<u8>>());
    }

    #[test]
    fn a_backlog_does_not_outlive_a_gone_engine() {
        let (state, rx) = full_queue();
        state.deliver(Input::Identify(1));
        drop(rx);
        state.deliver(Input::Identify(2)); // must return, not hang or panic
    }

    #[test]
    fn a_full_queue_still_gets_the_library_and_the_meters_off() {
        let (state, rx) = full_queue();
        state.deliver(Input::Library(Box::new(Library::builtin(10))));
        let emit: Emit = Arc::new(|_| {});
        state.editor_closed(&emit);
        assert!(matches!(rx.recv(), Ok(Input::PopoverShown)));
        let got: Vec<Input> = (0..4)
            .map(|_| rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap())
            .collect();
        assert!(got.iter().any(|i| matches!(i, Input::Library(_))));
        assert!(
            got.iter()
                .any(|i| matches!(i, Input::DetectionWatch(false)))
        );
    }

    fn lib_state_with_engine(
        cap: usize,
    ) -> (
        tempfile::TempDir,
        AppState,
        std::sync::mpsc::Receiver<Input>,
    ) {
        let (dir, state) = seeded_state();
        let (tx, rx) = std::sync::mpsc::sync_channel(cap);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        (dir, state, rx)
    }

    #[test]
    fn every_library_save_tells_the_engine_what_is_on_disk() {
        let (dir, state, rx) = lib_state_with_engine(8);
        let path = dir.path().join("library.json");
        let told = |rx: &std::sync::mpsc::Receiver<Input>| match rx.try_recv() {
            Ok(Input::Library(l)) => *l,
            _ => panic!("not told"),
        };
        let saved = state.save_library(state.library()).unwrap();
        assert_eq!(told(&rx), saved);
        state.select(Pick::Palette, 1).unwrap();
        assert_eq!(told(&rx), state.library());
        state.set_live_set(state.library().sets[0].id).unwrap();
        let last = told(&rx);
        assert_eq!(last, state.library());
        assert_eq!(
            last,
            crate::library_store::load(&path, 10, state.settings().phrase_bars)
        );
        assert!(rx.try_recv().is_err(), "told once per save");
    }

    #[test]
    fn a_failed_library_save_tells_the_engine_nothing() {
        let (_dir, state, rx) = lib_state_with_engine(8);
        let mut bad = state.library();
        bad.sequences[0].1.steps[0].roles.pop();
        assert!(state.save_library(bad).is_err());
        assert!(state.set_live_set(u32::MAX).is_err());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_new_wired_count_tells_the_engine_the_library_before_the_strip() {
        let (_dir, state) = state_with_strip(10, 10);
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        state.set_runtime(RuntimeHandle {
            tx,
            done: std::sync::mpsc::sync_channel(1).1,
        });
        let lib = state.set_wired(6).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Input::Library(l)) if *l == lib));
        assert!(matches!(rx.try_recv(), Ok(Input::StripChanged(c)) if c.segments == 6));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn select_and_save_succeed_when_the_queue_is_full() {
        let (dir, state) = lib_state();
        let (full, _rx) = full_queue();
        *lock(&state.runtime) = lock(&full.runtime).take();
        assert!(state.select(Pick::Set, 1).is_ok());
        assert!(state.save_library(state.library()).is_ok());
        drop(dir);
    }

    #[test]
    fn palette_cycle_includes_auto() {
        let (dir, state) = lib_state();
        let name = |sel: Selection| (sel.palette_auto, sel.palette.name);
        assert!(state.library().active_palette.is_none());
        // Auto -> p1 -> p2 ... -> p9 -> Auto, over the active set's palettes.
        assert_eq!(
            state.select(Pick::Palette, 1).unwrap().palette.name,
            "Ocean"
        );
        assert_eq!(state.library().active_palette, Some(1));
        assert_eq!(
            name(state.select(Pick::Palette, 1).unwrap()),
            (false, "Laser".into())
        );
        assert_eq!(
            crate::library_store::load(&dir.path().join("library.json"), 10, 8).active_palette,
            Some(2)
        );
        state.select(Pick::Palette, -1).unwrap();
        assert!(state.select(Pick::Palette, -1).unwrap().palette_auto);
        assert_eq!(state.library().active_palette, None);
        // Backwards from Auto lands on the last palette, forwards from it on Auto.
        state.select(Pick::Palette, -1).unwrap();
        assert_eq!(state.library().active_palette, Some(9));
        assert!(state.select(Pick::Palette, 1).unwrap().palette_auto);
        for bad in [0, 2, -2] {
            assert!(state.select(Pick::Palette, bad).is_err());
            assert!(state.select(Pick::Set, bad).is_err());
        }
    }

    fn two_set_state() -> (tempfile::TempDir, AppState) {
        let (dir, state) = lib_state();
        let mut lib = state.library();
        let mut set = lib.sets[0].clone();
        set.name = "Club".into();
        set.id = 900;
        set.palettes = vec![3, 4];
        lib.sets.push(set);
        state.save_library(lib).unwrap();
        (dir, state)
    }

    #[test]
    fn backups_rotate_on_the_first_edit_of_a_launch_only() {
        let (dir, state) = lib_state();
        let json = dir.path().join("library.json");
        // L0 is saved by an earlier launch.
        crate::library_store::save(&json, &Library::builtin(10), false).unwrap();
        state.init_library(json.clone(), 10);
        let rename = |state: &AppState, n: &str| {
            let mut l = state.library();
            l.palettes[0].1.name = n.into();
            state.save_library(l).unwrap();
        };
        let l0 = std::fs::read(&json).unwrap();
        for n in ["L1", "L2", "L3"] {
            rename(&state, n);
        }
        let l3 = std::fs::read(&json).unwrap();
        assert_eq!(
            std::fs::read(dir.path().join("library.json.1")).unwrap(),
            l0
        );
        assert!(!dir.path().join("library.json.2").exists());
        let next = AppState::default();
        next.init_library(json.clone(), 10);
        rename(&next, "L4");
        assert_eq!(
            std::fs::read(dir.path().join("library.json.1")).unwrap(),
            l3
        );
        assert_eq!(
            std::fs::read(dir.path().join("library.json.2")).unwrap(),
            l0
        );
    }

    #[test]
    fn stepping_the_live_selection_keeps_the_backups_for_real_edits() {
        let (dir, first_launch) = two_set_state();
        drop(first_launch);
        // A new launch: stepping the selection comes first and must not rotate.
        let state = AppState::default();
        state.init_library(dir.path().join("library.json"), 10);
        let one = dir.path().join("library.json.1");
        for _ in 0..6 {
            state.select(Pick::Set, 1).unwrap();
            state.select(Pick::Palette, 1).unwrap();
        }
        state.set_live_set(state.library().sets[0].id).unwrap();
        assert!(!one.exists(), "a selection step is not an edit");
        let on_disk = crate::library_store::load(&dir.path().join("library.json"), 10, 8);
        assert_eq!(
            on_disk.active_set,
            state.library().active_set,
            "the selection is still saved"
        );
        // The first real edit then rotates, and the backup holds the file as the launch left it
        // (selection steps included, the edit not).
        let before_edit = std::fs::read(dir.path().join("library.json")).unwrap();
        let mut edited = state.library();
        edited.palettes[0].1.name = "Edited".into();
        state.save_library(edited).unwrap();
        assert_eq!(std::fs::read(&one).unwrap(), before_edit);
    }

    #[test]
    fn save_keeps_live_selection() {
        let (_dir, state) = two_set_state();
        state.set_live_set(2).unwrap();
        state.select(Pick::Palette, 1).unwrap(); // pins 3
        let mut lib = state.library();
        lib.active_set = 1;
        lib.active_palette = None;
        lib.sets[1].name = "Renamed".into();
        let saved = state.save_library(lib).unwrap();
        assert_eq!((saved.active_set, saved.active_palette), (2, Some(3)));
        assert_eq!(saved.sets[1].name, "Renamed");
        // Deleting the live set falls back to the first one.
        let mut lib = saved;
        lib.sets.pop();
        let saved = state.save_library(lib).unwrap();
        assert_eq!((saved.active_set, saved.active_palette), (1, Some(3)));
    }

    #[test]
    fn save_drops_pin_not_in_active_set() {
        let (_dir, state) = two_set_state();
        state.set_live_set(2).unwrap();
        state.select(Pick::Palette, 1).unwrap();
        assert_eq!(state.library().active_palette, Some(3));
        let mut lib = state.library();
        lib.sets[1].palettes = vec![4];
        let saved = state.save_library(lib).unwrap();
        assert_eq!((saved.active_set, saved.active_palette), (2, None));
    }

    #[test]
    fn set_live_set_validates_and_clears_foreign_pin() {
        let (_dir, state) = two_set_state();
        state.select(Pick::Palette, 1).unwrap(); // pins 1 in set 1
        assert!(state.set_live_set(77).is_err());
        assert_eq!(state.library().active_set, 1);
        let sel = state.set_live_set(2).unwrap();
        assert_eq!((sel.set.as_str(), sel.palette_auto), ("Club", true));
        assert_eq!(state.library().active_palette, None);
    }

    #[test]
    fn set_cycles_through_sets() {
        let (_dir, state) = lib_state();
        let mut lib = state.library();
        let mut set = lib.sets[0].clone();
        set.name = "Club".into();
        set.id = 900;
        lib.sets.push(set);
        state.save_library(lib).unwrap();
        assert_eq!(state.select(Pick::Set, 1).unwrap().set, "Club");
        assert_eq!(state.select(Pick::Set, 1).unwrap().set, "Auto");
        assert_eq!(state.select(Pick::Set, -1).unwrap().set, "Club");
    }

    #[test]
    fn new_entries_get_ids_in_rust() {
        use light_core::library::SeqRef;
        let (dir, state) = seeded_state();
        let mut lib = state.library();
        // Ids the stored library does not have are new: the client's number is only a handle.
        let pal = lib.palettes[0].1.clone();
        let seq = lib.sequences[0].1.clone();
        lib.palettes.push((900, pal));
        lib.sequences.push((901, seq));
        let mut set = lib.sets[0].clone();
        set.id = 902;
        set.rhythm.sequences = vec![SeqRef::Id(901)];
        set.palettes = vec![900];
        lib.sets.push(set);
        lib.active_set = 902;
        lib.active_palette = Some(900);

        let saved = state.save_library(lib).unwrap();
        assert_eq!(
            saved.palettes.iter().map(|p| p.0).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
        );
        assert_eq!(
            saved.sequences.iter().map(|p| p.0).collect::<Vec<_>>(),
            (1..=11).collect::<Vec<_>>()
        );
        assert_eq!(saved.sets[1].id, 2);
        assert_eq!(saved.sets[1].rhythm.sequences, [SeqRef::Id(11)]);
        assert_eq!(saved.sets[1].palettes, [10]);
        // The editor's selection is ignored: the live one stays.
        assert_eq!((saved.active_set, saved.active_palette), (1, None));
        assert_eq!(state.library(), saved);
        assert_eq!(
            crate::library_store::load(&dir.path().join("library.json"), 10, 8),
            saved
        );
    }
}

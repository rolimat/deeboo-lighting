//! The flush round trip: closing the editor or quitting is held in Rust until the editor has saved what
//! is pending (it answers with `editor_flushed`) or `FLUSH_LIMIT` passes, then the held action runs once.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

/// The most Rust waits for the editor's answer; a hung webview cannot hold a close or a quit longer.
pub const FLUSH_LIMIT: Duration = Duration::from_secs(2);

/// Event the editor listens for: "save what is pending, then call `editor_flushed`". Unit payload.
const FLUSH_EVENT: &str = "editor-flush";

/// What happens once the editor has flushed (or the limit passed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    CloseEditor,
    Exit,
}

/// The pending round trip. Pure: no Tauri types, no clock.
#[derive(Default)]
pub struct Flush {
    generation: u64,
    pending: Option<(u64, After)>,
}

impl Flush {
    /// Starts a round trip and returns its generation (the caller emits the event and arms the timer), or
    /// returns `None` when one is already pending; a pending close is upgraded to exit by an exit, never back.
    pub fn begin(&mut self, after: After) -> Option<u64> {
        if let Some((_, held)) = &mut self.pending {
            if after == After::Exit {
                *held = After::Exit;
            }
            return None;
        }
        self.generation += 1;
        self.pending = Some((self.generation, after));
        Some(self.generation)
    }

    /// The editor was opened again while its close was held: the window stays. A held exit is kept.
    pub fn keep_open(&mut self) {
        if matches!(self.pending, Some((_, After::CloseEditor))) {
            self.pending = None;
        }
    }

    /// Takes the held action, at most once: `None` is the editor's answer (takes whatever is pending),
    /// `Some(generation)` is the timer (takes it only if that round trip is still the pending one).
    pub fn finish(&mut self, by: Option<u64>) -> Option<After> {
        match self.pending {
            Some((g, after)) if by.is_none_or(|b| b == g) => {
                self.pending = None;
                Some(after)
            }
            _ => None,
        }
    }
}

/// The shared round trip, in Tauri managed state.
#[derive(Default)]
pub struct Round(Mutex<Flush>);

impl Round {
    fn begin(&self, after: After) -> Option<u64> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin(after)
    }

    fn finish(&self, by: Option<u64>) -> Option<After> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .finish(by)
    }

    /// See [`Flush::keep_open`].
    pub fn keep_open(&self) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keep_open();
    }
}

/// Everything the round trip does to the outside world; a fake stands in for it in tests.
pub trait Shell {
    fn editor_exists(&self) -> bool;
    /// Emits the flush event to the editor window; false when it could not be sent. A page that is not
    /// listening yet (still loading) counts as sent: nobody answers and the limit ends the wait.
    fn emit_flush(&self) -> bool;
    /// Calls `expired(generation)` once `FLUSH_LIMIT` has passed (one delayed task, no polling).
    fn arm(&self, generation: u64);
    fn perform(&self, after: After);
}

/// A close or quit asks the editor to flush first; with no editor window it happens at once.
pub fn request(round: &Round, shell: &impl Shell, after: After) {
    if !shell.editor_exists() {
        return shell.perform(after);
    }
    let Some(generation) = round.begin(after) else {
        return;
    };
    if !shell.emit_flush() {
        // The event did not go out, so nobody will answer: do not wait the limit out.
        return expired(round, shell, generation);
    }
    shell.arm(generation);
}

/// The editor answered (`editor_flushed`). A no-op when nothing is pending.
pub fn answered(round: &Round, shell: &impl Shell) {
    if let Some(after) = round.finish(None) {
        shell.perform(after);
    }
}

/// The timer of round trip `generation` fired. A no-op when it was already answered.
pub fn expired(round: &Round, shell: &impl Shell, generation: u64) {
    if let Some(after) = round.finish(Some(generation)) {
        shell.perform(after);
    }
}

impl Shell for AppHandle {
    fn editor_exists(&self) -> bool {
        self.get_webview_window(crate::editor_window::EDITOR)
            .is_some()
    }

    fn emit_flush(&self) -> bool {
        self.emit_to(crate::editor_window::EDITOR, FLUSH_EVENT, ())
            .map_err(|e| log::warn!("editor flush not delivered: {e}"))
            .is_ok()
    }

    fn arm(&self, generation: u64) {
        let app = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(FLUSH_LIMIT).await;
            expired(&app.state::<Round>(), &app, generation);
        });
    }

    fn perform(&self, after: After) {
        match after {
            After::CloseEditor => {
                // Already gone is fine: the user may have closed it by other means meanwhile.
                if let Some(w) = self.get_webview_window(crate::editor_window::EDITOR) {
                    let _ = w.destroy();
                }
            }
            After::Exit => self.exit(0),
        }
    }
}

/// Asks the editor to flush, then performs `after` (see [`request`]).
pub fn request_app(app: &AppHandle, after: After) {
    request(&app.state::<Round>(), app, after);
}

/// The editor has saved what was pending; the held close or quit goes ahead.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri passes the handle by value
pub fn editor_flushed(app: AppHandle) {
    answered(&app.state::<Round>(), &app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Fake {
        editor: Cell<bool>,
        emit_ok: Cell<bool>,
        emitted: Cell<u32>,
        armed: RefCell<Vec<u64>>,
        performed: RefCell<Vec<After>>,
    }

    impl Fake {
        fn with_editor() -> Self {
            Self {
                editor: Cell::new(true),
                emit_ok: Cell::new(true),
                emitted: Cell::new(0),
                armed: RefCell::default(),
                performed: RefCell::default(),
            }
        }
    }

    impl Shell for Fake {
        fn editor_exists(&self) -> bool {
            self.editor.get()
        }
        fn emit_flush(&self) -> bool {
            self.emitted.set(self.emitted.get() + 1);
            self.emit_ok.get()
        }
        fn arm(&self, generation: u64) {
            self.armed.borrow_mut().push(generation);
        }
        fn perform(&self, after: After) {
            self.performed.borrow_mut().push(after);
        }
    }

    #[test]
    fn a_second_begin_while_pending_starts_nothing() {
        let mut f = Flush::default();
        assert!(f.begin(After::CloseEditor).is_some());
        assert_eq!(f.begin(After::CloseEditor), None);
    }

    #[test]
    fn an_exit_upgrades_a_pending_close_and_a_close_never_downgrades_an_exit() {
        let mut f = Flush::default();
        f.begin(After::CloseEditor);
        assert_eq!(f.begin(After::Exit), None);
        assert_eq!(f.finish(None), Some(After::Exit));
        f.begin(After::Exit);
        assert_eq!(f.begin(After::CloseEditor), None);
        assert_eq!(f.finish(None), Some(After::Exit));
    }

    #[test]
    fn the_answer_takes_the_action_once() {
        let mut f = Flush::default();
        f.begin(After::CloseEditor);
        assert_eq!(f.finish(None), Some(After::CloseEditor));
        assert_eq!(f.finish(None), None);
    }

    #[test]
    fn the_timer_after_the_answer_and_the_answer_after_the_timer_do_nothing() {
        let mut f = Flush::default();
        let g = f.begin(After::Exit);
        assert_eq!(f.finish(None), Some(After::Exit));
        assert_eq!(f.finish(g), None);
        let g = f.begin(After::Exit);
        assert_eq!(f.finish(g), Some(After::Exit));
        assert_eq!(f.finish(None), None);
    }

    #[test]
    fn a_stale_timer_cannot_take_a_later_round_trip() {
        let mut f = Flush::default();
        let old = f.begin(After::CloseEditor);
        f.finish(None);
        let new = f.begin(After::Exit);
        assert_ne!(old, new);
        assert_eq!(f.finish(old), None);
        assert_eq!(f.finish(new), Some(After::Exit));
    }

    #[test]
    fn opening_the_editor_again_drops_a_held_close_but_not_a_held_exit() {
        let mut f = Flush::default();
        let old = f.begin(After::CloseEditor);
        f.keep_open();
        // Neither the late answer nor the old timer closes the window the user asked for again.
        assert_eq!(f.finish(None), None);
        assert_eq!(f.finish(old), None);
        f.begin(After::Exit);
        f.keep_open();
        assert_eq!(f.finish(None), Some(After::Exit));
    }

    #[test]
    fn without_an_editor_window_the_action_happens_at_once() {
        let (round, w) = (Round::default(), Fake::with_editor());
        w.editor.set(false);
        request(&round, &w, After::Exit);
        assert_eq!(*w.performed.borrow(), [After::Exit]);
        assert_eq!(w.emitted.get(), 0);
        assert!(w.armed.borrow().is_empty());
    }

    #[test]
    fn with_an_editor_the_event_goes_out_and_one_timer_is_armed_until_it_answers() {
        let (round, w) = (Round::default(), Fake::with_editor());
        request(&round, &w, After::CloseEditor);
        request(&round, &w, After::Exit);
        request(&round, &w, After::CloseEditor);
        assert_eq!(w.emitted.get(), 1);
        assert_eq!(w.armed.borrow().len(), 1);
        assert!(w.performed.borrow().is_empty());
        answered(&round, &w);
        // The quit that arrived while the close was pending upgraded it.
        assert_eq!(*w.performed.borrow(), [After::Exit]);
    }

    #[test]
    fn the_limit_performs_the_action_and_a_late_answer_does_nothing() {
        let (round, w) = (Round::default(), Fake::with_editor());
        request(&round, &w, After::CloseEditor);
        let g = w.armed.borrow()[0];
        expired(&round, &w, g); // the simulated 2 s
        answered(&round, &w);
        assert_eq!(*w.performed.borrow(), [After::CloseEditor]);
    }

    #[test]
    fn the_timer_after_the_answer_does_nothing() {
        let (round, w) = (Round::default(), Fake::with_editor());
        request(&round, &w, After::Exit);
        let g = w.armed.borrow()[0];
        answered(&round, &w);
        expired(&round, &w, g);
        assert_eq!(*w.performed.borrow(), [After::Exit]);
    }

    #[test]
    fn a_failed_emit_performs_at_once_and_leaves_nothing_pending() {
        let (round, w) = (Round::default(), Fake::with_editor());
        w.emit_ok.set(false);
        request(&round, &w, After::Exit);
        assert_eq!(*w.performed.borrow(), [After::Exit]);
        assert!(w.armed.borrow().is_empty());
        answered(&round, &w);
        assert_eq!(w.performed.borrow().len(), 1);
        w.emit_ok.set(true);
        request(&round, &w, After::CloseEditor);
        assert_eq!(w.armed.borrow().len(), 1);
    }

    #[test]
    fn an_answer_with_nothing_pending_does_nothing() {
        let (round, w) = (Round::default(), Fake::with_editor());
        answered(&round, &w);
        assert!(w.performed.borrow().is_empty());
    }
}

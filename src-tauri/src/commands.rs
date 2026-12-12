//! IPC commands. The TypeScript side of every DTO here is generated into `ui/src/wire.ts` by `src-tauri/src/wire.rs`.
//! Saving and telling the engine happens inside `AppState` (see `state.rs`); commands never send saved data themselves.

use std::sync::{Arc, Mutex};

use light_core::detect::Moment;
use light_core::engine::UiCommand;
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};

use crate::runtime::Input;
pub use crate::state::AppState;
use crate::state::lock;

use crate::settings::Settings;
use crate::wizard::session::{Emit, RealLan};
use crate::wizard::state::WizardState;
use light_core::library::Library;
use light_core::model::{Sequence, resolve};
use light_core::scene;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StripStatus {
    NotConfigured,
    Connecting,
    Connected {
        name: String,
        /// Wired segments.
        segments: u8,
        /// What the controller reports (at least `segments`).
        reported: u8,
        /// The strip's LAN address (private ranges only), when known.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional, type = "string"))]
        ip: Option<std::net::Ipv4Addr>,
    },
    Error,
    /// The strip refused the saved key (re-added in Smart Life): pair again.
    KeyInvalid,
    /// Discovery did not see the strip's ID.
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MidiStatus {
    pub source: Option<String>,
    pub ok: bool,
}

/// Live audio: open only while playing with Auto and Lights on.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AudioStatus {
    pub ok: bool,
    /// The capture could not open or died; retried on the next play.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub failed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub device: Option<String>,
    /// Peak of the last beat in dBFS.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub level_db: Option<f32>,
}

/// The look the popover names: the active set and the palette in force.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub set: String,
    pub set_id: u32,
    /// The palette follows the set's rotation (nothing pinned).
    pub palette_auto: bool,
    pub palette: PaletteView,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PaletteView {
    pub name: String,
    /// Principal, Contraste, Suave.
    pub colours: [light_core::paint::Hsv; 3],
}

impl Selection {
    pub fn of(lib: &Library) -> Self {
        Self::in_force(lib, None)
    }

    /// `in_force`: the palette the engine plays (library id), which under Auto is the rotation's.
    pub fn in_force(lib: &Library, in_force: Option<u32>) -> Self {
        let p = in_force
            .and_then(|id| lib.palettes.iter().find(|(i, _)| *i == id))
            .map_or_else(|| lib.current_palette(), |(_, p)| p.clone());
        Self {
            set_id: lib.active_set,
            set: lib
                .current_set()
                .map_or_else(String::new, |s| s.name.clone()),
            palette_auto: lib.active_palette.is_none(),
            palette: PaletteView {
                name: p.name,
                colours: [p.principal, p.contraste, p.suave],
            },
        }
    }
}

/// Which list `select` steps through.
#[derive(Clone, Copy)]
pub enum Pick {
    Set,
    Palette,
}

/// What the popover shows; the engine thread publishes it only while the popover is visible.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // the UI's status type is generated from this one
pub struct Status {
    pub strip: StripStatus,
    pub bpm: Option<f32>,
    pub playing: bool,
    pub beat_in_bar: Option<u8>,
    pub bar_in_phrase: Option<u8>,
    pub phrase_bars: u8,
    pub moment: MomentDto,
    pub auto: bool,
    pub predicted: bool,
    pub lights_on: bool,
    pub midi: MidiStatus,
    pub audio: AudioStatus,
    pub selection: Selection,
    /// Which entry of the live set's list plays now (the Sets tab highlights it).
    pub clip: Option<ClipDto>,
}

/// `PlayingClip` for the UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClipDto {
    pub moment: MomentDto,
    #[cfg_attr(test, ts(type = "number"))]
    pub index: usize,
    pub elapsed: u32,
    pub total: u32,
}

impl Status {
    /// Before the engine thread has said anything.
    pub(crate) fn initial() -> Self {
        Self {
            strip: StripStatus::NotConfigured,
            bpm: None,
            playing: false,
            beat_in_bar: None,
            bar_in_phrase: None,
            phrase_bars: 8,
            moment: MomentDto::Rhythm,
            auto: true,
            predicted: false,
            lights_on: true,
            midi: MidiStatus {
                source: None,
                ok: true,
            },
            audio: AudioStatus::default(),
            selection: Selection::of(&Library::builtin(10)),
            clip: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "MomentName"))]
#[serde(rename_all = "camelCase")]
pub enum MomentDto {
    Rhythm,
    Calm,
    BuildUp,
}

impl From<Moment> for MomentDto {
    fn from(m: Moment) -> Self {
        match m {
            Moment::Rhythm => Self::Rhythm,
            Moment::Calm => Self::Calm,
            Moment::BuildUp => Self::BuildUp,
        }
    }
}

/// What the popover can ask of the show; anything else is rejected by serde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "UiCommand"))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UiCommandDto {
    Lights { on: bool },
    Force { moment: MomentDto },
    Auto,
}

impl From<UiCommandDto> for UiCommand {
    fn from(c: UiCommandDto) -> Self {
        match c {
            UiCommandDto::Lights { on } => UiCommand::Lights(on),
            UiCommandDto::Force { moment } => UiCommand::Force(match moment {
                MomentDto::Rhythm => Moment::Rhythm,
                MomentDto::Calm => Moment::Calm,
                MomentDto::BuildUp => Moment::BuildUp,
            }),
            UiCommandDto::Auto => UiCommand::Auto,
        }
    }
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri::State is passed by value by the macro
pub fn get_status(state: tauri::State<'_, AppState>) -> Status {
    state.status()
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri::State is passed by value by the macro
pub fn get_settings(state: tauri::State<'_, AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn patch_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    patch: serde_json::Map<String, serde_json::Value>,
) -> Result<Settings, String> {
    let saved = state.patch_settings(patch)?;
    crate::editor_window::apply_dock(&app, app.get_webview_window("editor").is_some());
    Ok(saved)
}

/// The Detection panel's sliders, in dB; rounded to a tenth and range-checked on save.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(clippy::struct_field_names)] // the wire names are the settings keys
pub struct Thresholds {
    pub(crate) calm_kick_db: f32,
    pub(crate) calm_high_db: f32,
    pub(crate) riser_db: f32,
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn set_detection_thresholds(
    state: tauri::State<'_, AppState>,
    thresholds: Thresholds,
) -> Result<Settings, String> {
    state.set_thresholds(thresholds)
}

/// The editor's Detection section is open (`true`) or closed: meters flow only while open.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn detection_watch(state: tauri::State<'_, AppState>, on: bool) -> Result<(), String> {
    state.send(Input::DetectionWatch(on))
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri::State is passed by value by the macro
pub fn get_library(state: tauri::State<'_, AppState>) -> Library {
    state.library()
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn select_set(state: tauri::State<'_, AppState>, delta: i8) -> Result<Selection, String> {
    state.select(Pick::Set, delta)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn select_palette(state: tauri::State<'_, AppState>, delta: i8) -> Result<Selection, String> {
    state.select(Pick::Palette, delta)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn set_live_set(state: tauri::State<'_, AppState>, id: u32) -> Result<Selection, String> {
    state.set_live_set(id)
}

/// Entries whose id the stored library lacks are new; the saved library (with real ids) is returned.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn save_library(
    state: tauri::State<'_, AppState>,
    library: Library,
) -> Result<Library, String> {
    state.save_library(library)
}

/// Messages each step costs to reach from the previous one (the first from the last: it wraps),
/// so the editor can flag steps the strip would show in several parts. Messages never echo input.
fn message_counts_of(lib: &Library, seq: &Sequence, palette_id: u32) -> Result<Vec<u8>, String> {
    if seq.steps.len() > light_core::library::MAX_STEPS {
        return Err("A sequence has at most 128 steps.".into());
    }
    seq.validate(lib.segments())
        .map_err(|_| "Every step needs one role per segment.".to_string())?;
    let (_, palette) = lib
        .palettes
        .iter()
        .find(|(id, _)| *id == palette_id)
        .ok_or("No such palette.")?;
    let scenes: Vec<Vec<_>> = seq
        .steps
        .iter()
        .map(|s| s.roles.iter().map(|r| resolve(*r, palette, 100)).collect())
        .collect();
    let n = scenes.len();
    Ok((0..n)
        .map(|i| {
            let count = scene::diff(&scenes[(i + n - 1) % n], &scenes[i]).len();
            u8::try_from(count).unwrap_or(u8::MAX)
        })
        .collect())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn message_counts(
    state: tauri::State<'_, AppState>,
    sequence: Sequence,
    palette_id: u32,
) -> Result<Vec<u8>, String> {
    message_counts_of(&state.library(), &sequence, palette_id)
}

/// `pattern` for the library's own segment count (every sequence in the library matches it; no
/// strip needed). Deterministic.
fn pattern_sequence_of(
    lib: &Library,
    pattern: light_core::patterns::Pattern,
) -> Result<Sequence, String> {
    let n = lib.segments();
    let seq = light_core::patterns::build(pattern, n);
    seq.validate(n)
        .map_err(|_| "Could not build that pattern for this library.".to_string())?;
    Ok(seq)
}

/// A named pattern as an editable sequence ("Duplicate to edit") or a read-only preview.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn pattern_sequence(
    state: tauri::State<'_, AppState>,
    pattern: light_core::patterns::Pattern,
) -> Result<Sequence, String> {
    pattern_sequence_of(&state.library(), pattern)
}

/// One example of what Generated would play for `moment`, built for the saved shape and a fresh seed.
fn preview_generated_of(lib: &Library, moment: Moment, seed: u64) -> Result<Sequence, String> {
    let n = lib.segments();
    let seq = light_core::generator::Generator::new(seed).next(moment, n);
    seq.validate(n)
        .map_err(|_| "Could not generate a sequence for this strip.".to_string())?;
    Ok(seq)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn preview_generated(
    state: tauri::State<'_, AppState>,
    moment: MomentDto,
) -> Result<Sequence, String> {
    let moment = match moment {
        MomentDto::Rhythm => Moment::Rhythm,
        MomentDto::Calm => Moment::Calm,
        MomentDto::BuildUp => Moment::BuildUp,
    };
    // Wall-clock microseconds: any seed works, it only has to differ between clicks.
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| u64::try_from(d.as_micros()).unwrap_or(1));
    preview_generated_of(&state.library(), moment, seed)
}

/// A preview must fit the segments the strip is wired for now (the library's count when no strip is
/// connected); the engine ignores one that does not, so say so.
fn fit_strip(
    p: Box<(light_core::model::Palette, Sequence)>,
    strip: &StripStatus,
    lib: &Library,
) -> Result<Box<(light_core::model::Palette, Sequence)>, String> {
    let n = match strip {
        StripStatus::Connected { segments, .. } => *segments,
        _ => lib.segments(),
    };
    p.1.validate(n)
        .map_err(|_| "That sequence does not fit the strip.".to_string())?;
    Ok(p)
}

/// What "Show on strip" plays: the palette as sent (range-checked) with the library's own sequence,
/// which must fit the library's segments.
fn preview_palette_of(
    lib: &Library,
    palette: light_core::model::Palette,
    sequence: u32,
) -> Result<Box<(light_core::model::Palette, Sequence)>, String> {
    light_core::library::validate_palette(&palette).map_err(|e| e.to_string())?;
    let seq = lib
        .sequences
        .iter()
        .find(|(id, _)| *id == sequence)
        .map(|(_, s)| s.clone())
        .ok_or("No such sequence.")?;
    seq.validate(lib.segments())
        .map_err(|_| "That sequence does not fit the strip.")?;
    Ok(Box::new((palette, seq)))
}

/// Shows `sequence` in `palette` on the strip (`on`), or hands the strip back to the show.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn preview_palette(
    state: tauri::State<'_, AppState>,
    on: bool,
    palette: light_core::model::Palette,
    sequence: u32,
) -> Result<(), String> {
    if !on {
        return state.send_off(Input::PreviewPalette(None));
    }
    let lib = state.library();
    let p = preview_palette_of(&lib, palette, sequence)?;
    let p = Some(fit_strip(p, &state.status().strip, &lib)?);
    state.send(Input::PreviewPalette(p))
}

/// Setup's "Calibrate": while `on`, the strip flashes white on every beat instead of the show (free-running
/// at 120 BPM without a clock; a clock Stop does not end it). Never persisted; the UI and closing the editor
/// switch it off.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn calibrate_latency(state: tauri::State<'_, AppState>, on: bool) -> Result<(), String> {
    if on {
        state.send(Input::Calibrate(true))
    } else {
        state.send_off(Input::Calibrate(false))
    }
}

/// What holding a set clip plays: the palette as sent (range-checked) with the clip's sequence, a
/// pattern or a generated one, built for the saved shape; it must fit the strip.
fn preview_sequence_of(
    lib: &Library,
    palette: light_core::model::Palette,
    clip: light_core::library::SeqRef,
    moment: Moment,
    seed: u64,
) -> Result<Box<(light_core::model::Palette, Sequence)>, String> {
    use light_core::library::SeqRef;
    light_core::library::validate_palette(&palette).map_err(|e| e.to_string())?;
    let seq = match clip {
        SeqRef::Id(id) => return preview_palette_of(lib, palette, id),
        SeqRef::Pattern(p) => pattern_sequence_of(lib, p)?,
        SeqRef::Generated => preview_generated_of(lib, moment, seed)?,
    };
    Ok(Box::new((palette, seq)))
}

/// Hold-to-preview in Sets: plays one clip in `palette` on the strip (`on`), or hands the strip back.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn preview_sequence(
    state: tauri::State<'_, AppState>,
    on: bool,
    palette: light_core::model::Palette,
    sequence: light_core::library::SeqRef,
    moment: MomentDto,
) -> Result<(), String> {
    if !on {
        return state.send_off(Input::PreviewPalette(None));
    }
    let p = {
        let moment = match moment {
            MomentDto::Rhythm => Moment::Rhythm,
            MomentDto::Calm => Moment::Calm,
            MomentDto::BuildUp => Moment::BuildUp,
        };
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| u64::try_from(d.as_micros()).unwrap_or(1));
        let lib = state.library();
        let p = preview_sequence_of(&lib, palette, sequence, moment, seed)?;
        Some(fit_strip(p, &state.status().strip, &lib)?)
    };
    state.send(Input::PreviewPalette(p))
}

#[tauri::command]
pub async fn list_midi_sources() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(crate::devices::midi_sources)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_audio_inputs() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(crate::devices::audio_inputs)
        .await
        .map_err(|e| e.to_string())
}

/// Validated by serde on the way in. The lights switch is also persisted.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri::State is passed by value by the macro
pub fn ui_command(state: tauri::State<'_, AppState>, cmd: UiCommandDto) -> Result<(), String> {
    match cmd {
        UiCommandDto::Lights { on } => state.set_lights(on),
        other => state.send(Input::Ui(other.into())),
    }
}

/// Pushes wizard states to the editor window only.
pub fn wizard_emit(app: &tauri::AppHandle) -> Emit {
    let app = app.clone();
    Arc::new(move |state| {
        if let Err(e) = app.emit_to("editor", "wizard", &state) {
            log::debug!("wizard event not delivered: {e}");
        }
    })
}

/// The User Code is validated here (`UserCode::parse`) and never logged or echoed.
#[tauri::command]
pub async fn wizard_start(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    user_code: secrecy::SecretString,
) -> Result<(), String> {
    let code = tuya_cloud::UserCode::parse(secrecy::ExposeSecret::expose_secret(&user_code))
        .map_err(|_| {
            "Enter the User Code from Smart Life (letters and digits only).".to_string()
        })?;
    let handle = app.clone();
    let pause: Arc<dyn Fn(bool) + Send + Sync> =
        Arc::new(move |p| handle.state::<AppState>().send_strip_pause(p));
    state.wizard().start(
        Arc::new(RealLan(pause)),
        Arc::new(tuya_cloud::UreqTransport::new()),
        code,
        wizard_emit(&app),
    )
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri deserialises owned arguments
pub fn wizard_choose(state: tauri::State<'_, AppState>, device_id: String) -> Result<(), String> {
    state.wizard().choose(&device_id)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri passes the handle by value
pub fn wizard_retry(app: tauri::AppHandle, state: tauri::State<'_, AppState>) {
    state.wizard().retry(&wizard_emit(&app));
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri passes the handle by value
pub fn wizard_cancel(app: tauri::AppHandle, state: tauri::State<'_, AppState>) {
    state.wizard().cancel(&wizard_emit(&app));
}

/// `segment` is 1-based and checked against the strip's segment count.
/// The wizard's current state, so a remounted view picks up where the run is. Never a secret.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri passes the state by value
pub fn wizard_state(state: tauri::State<'_, AppState>) -> WizardState {
    state.wizard().state()
}

#[tauri::command]
pub async fn strip_identify(state: tauri::State<'_, AppState>, segment: u8) -> Result<(), String> {
    state.wizard().identify(segment).await
}

/// The strip must be connected and `segment` (1-based) one of its segments.
fn identify_check(strip: &StripStatus, segment: u8) -> Result<(), String> {
    match strip {
        // Counts what the strip reports, so the unwired tail can be checked too.
        StripStatus::Connected { reported, .. } if (1..=*reported).contains(&segment) => Ok(()),
        StripStatus::Connected { .. } => Err("No such segment.".into()),
        _ => Err("Strip not connected.".into()),
    }
}

/// The strip loses back-to-back messages: an identify inside the engine's gate would be dropped
/// silently, so the caller hears about it instead.
fn identify_gate(
    last: &Mutex<Option<std::time::Instant>>,
    now: std::time::Instant,
) -> Result<(), String> {
    let mut g = lock(last);
    if g.is_some_and(|t| {
        now < t + std::time::Duration::from_micros(crate::runtime::IDENTIFY_GATE_US)
    }) {
        return Err("Wait a moment and try again.".into());
    }
    *g = Some(now);
    Ok(())
}

/// Flashes one segment through the app's own strip connection (the shape editor, after pairing).
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn identify_segment(state: tauri::State<'_, AppState>, segment: u8) -> Result<(), String> {
    identify_check(&state.status().strip, segment)?;
    identify_gate(state.identify_at(), std::time::Instant::now())?;
    state.send(Input::Identify(segment))
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri passes the handle by value
pub fn wizard_save(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    wired: u8,
) -> Result<(), String> {
    // The library was already handed to the engine by the save that adapted it; the strip change
    // follows it in order (both go through `deliver`) and cannot be refused.
    // Library first (as `set_wired` does): a failed backup leaves strip.json and the library as they
    // were. If the strip write then fails, the adapted library stays (a retry with the same count
    // finds nothing left to adapt); the backup is kept.
    state.wizard().save_prepared(
        &state.strip_path()?,
        &wizard_emit(&app),
        wired,
        |n| state.adapt_library(n).map(drop),
        |cfg| {
            state.hand_over(cfg);
            Ok(())
        },
    )
}

/// How many segments are wired (the strip may report more). Returns the resized library.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn set_wired_segments(state: tauri::State<'_, AppState>, n: u8) -> Result<Library, String> {
    state.set_wired(n)
}

/// The popover reports whether it is on screen (the engine publishes status only then).
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri::State is passed by value by the macro
pub fn popover_visible(visible: bool, state: tauri::State<'_, AppState>) {
    state.popover_reports_visible(visible);
}

/// The Quit buttons: the editor flushes a pending edit first (at most `FLUSH_LIMIT`), then the app
/// exits and `RunEvent::Exit` stops the engine.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // tauri passes the handle by value
pub fn quit(app: tauri::AppHandle) {
    crate::editor_flush::request_app(&app, crate::editor_flush::After::Exit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_palette_validates_everything() {
        use light_core::paint::Hsv;
        let lib = crate::library_store::seeded_builtin(10);
        let id = lib.sequences[0].0;
        let pal = lib.palettes[0].1.clone();
        let (p, s) = *preview_palette_of(&lib, pal.clone(), id).unwrap();
        assert_eq!((p, s.name), (pal.clone(), lib.sequences[0].1.name.clone()));
        assert!(preview_palette_of(&lib, pal.clone(), 999_999).is_err());
        let mut bad = pal.clone();
        bad.principal = Hsv { h: 361, s: 0, v: 0 };
        assert!(preview_palette_of(&lib, bad, id).is_err());
        let mut short = lib.clone();
        short.sequences[0].1.steps[0].roles.pop();
        assert!(preview_palette_of(&short, pal, id).is_err());
    }

    #[test]
    fn preview_sequence_resolves_every_kind_of_clip() {
        use light_core::library::SeqRef;
        use light_core::paint::Hsv;
        let lib = crate::library_store::seeded_builtin(10);
        let id = lib.sequences[0].0;
        let pal = lib.palettes[0].1.clone();
        let m = Moment::Rhythm;
        let (_, s) = *preview_sequence_of(&lib, pal.clone(), SeqRef::Id(id), m, 1).unwrap();
        assert_eq!(s.name, lib.sequences[0].1.name);
        assert!(preview_sequence_of(&lib, pal.clone(), SeqRef::Generated, m, 1).is_ok());
        let pat = light_core::patterns::Pattern::CrossPairs;
        assert!(preview_sequence_of(&lib, pal.clone(), SeqRef::Pattern(pat), m, 1).is_ok());
        assert!(preview_sequence_of(&lib, pal.clone(), SeqRef::Id(999_999), m, 1).is_err());
        let mut bad = pal;
        bad.principal = Hsv { h: 361, s: 0, v: 0 };
        assert!(preview_sequence_of(&lib, bad.clone(), SeqRef::Generated, m, 1).is_err());
        assert!(preview_sequence_of(&lib, bad, SeqRef::Pattern(pat), m, 1).is_err());
    }

    #[test]
    fn popover_capability_grants_its_visibility_command_only_to_it() {
        let popover = include_str!("../capabilities/popover.json");
        let editor = include_str!("../capabilities/editor.json");
        assert!(popover.contains("allow-popover-visible"));
        assert!(!editor.contains("allow-popover-visible"));
    }

    #[test]
    fn status_serialises_as_the_ui_expects() {
        let json = serde_json::to_string(&Status::initial()).unwrap_or_default();
        assert_eq!(
            json,
            r#"{"strip":{"kind":"notConfigured"},"bpm":null,"playing":false,"beatInBar":null,"barInPhrase":null,"phraseBars":8,"moment":"rhythm","auto":true,"predicted":false,"lightsOn":true,"midi":{"source":null,"ok":true},"audio":{"ok":false},"selection":{"set":"Auto","setId":1,"paletteAuto":true,"palette":{"name":"Ocean","colours":[{"h":190,"s":1000,"v":1000},{"h":320,"s":900,"v":1000},{"h":190,"s":300,"v":1000}]}},"clip":null}"#
        );
        let clip = ClipDto {
            moment: MomentDto::Calm,
            index: 1,
            elapsed: 3,
            total: 16,
        };
        assert_eq!(
            serde_json::to_string(&clip).unwrap_or_default(),
            r#"{"moment":"calm","index":1,"elapsed":3,"total":16}"#
        );
        let connected = StripStatus::Connected {
            name: "dj lights".into(),
            segments: 10,
            reported: 10,
            ip: None,
        };
        assert_eq!(
            serde_json::to_string(&connected).unwrap_or_default(),
            r#"{"kind":"connected","name":"dj lights","segments":10,"reported":10}"#
        );
    }

    #[test]
    fn release_manifest_has_no_dev_commands() {
        let build = include_str!("../build.rs");
        assert!(!build.contains("dev_"), "build.rs must list no dev command");
        let list = build
            .split("COMMANDS: &[&str] = &[")
            .nth(1)
            .and_then(|r| r.split("];").next())
            .unwrap_or_default();
        let mut commands: Vec<String> = list
            .split('"')
            .skip(1)
            .step_by(2)
            .map(|c| format!("allow-{}", c.replace('_', "-")))
            .collect();
        // The popover and editor capabilities together grant exactly those commands.
        let mut granted: Vec<String> = Vec::new();
        for cap in [
            include_str!("../capabilities/popover.json"),
            include_str!("../capabilities/editor.json"),
        ] {
            let cap: serde_json::Value = serde_json::from_str(cap).unwrap_or_default();
            granted.extend(
                cap["permissions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                    .filter(|p| p.starts_with("allow-"))
                    .map(String::from),
            );
        }
        granted.sort();
        granted.dedup();
        commands.sort();
        assert_eq!(commands.len(), 32);
        assert_eq!(granted, commands);
        // The popover calls none of these; only the editor may.
        let popover = include_str!("../capabilities/popover.json");
        for unused in [
            "set-live-set",
            "list-midi-sources",
            "list-audio-inputs",
            "editor-flushed",
        ] {
            assert!(!popover.contains(unused), "{unused}");
        }
    }

    #[test]
    fn identify_check_needs_a_connected_strip_and_a_segment_in_range() {
        let on = StripStatus::Connected {
            name: "dj".into(),
            segments: 10,
            reported: 10,
            ip: None,
        };
        assert_eq!(identify_check(&on, 1), Ok(()));
        assert_eq!(identify_check(&on, 10), Ok(()));
        for bad in [0, 11] {
            assert_eq!(identify_check(&on, bad), Err("No such segment.".into()));
        }
        assert_eq!(
            identify_check(&StripStatus::Connecting, 1),
            Err("Strip not connected.".into())
        );
    }

    #[test]
    fn an_identify_inside_the_gate_is_an_error_not_ok() {
        let last = Mutex::new(None);
        let t0 = std::time::Instant::now();
        assert_eq!(identify_gate(&last, t0), Ok(()));
        assert_eq!(
            identify_gate(&last, t0 + std::time::Duration::from_millis(100)),
            Err("Wait a moment and try again.".into())
        );
        // The refused attempt does not extend the wait.
        assert_eq!(
            identify_gate(&last, t0 + std::time::Duration::from_millis(300)),
            Ok(())
        );
    }

    #[test]
    fn identify_check_counts_the_unwired_tail_too() {
        let on = StripStatus::Connected {
            name: "dj".into(),
            segments: 8,
            reported: 10,
            ip: None,
        };
        for ok in [1, 8, 9, 10] {
            assert_eq!(identify_check(&on, ok), Ok(()));
        }
        for bad in [0, 11] {
            assert_eq!(identify_check(&on, bad), Err("No such segment.".into()));
        }
    }

    #[test]
    fn message_counts_matches_scene_diff() {
        use Role::{Contraste as C, Off, Principal as P};
        use light_core::model::{Role, Step, StepLen};
        let lib = Library::builtin(4);
        let step = |roles: [Role; 4]| Step {
            len: StepLen::One,
            roles: roles.to_vec(),
        };
        let seq = Sequence {
            name: "t".into(),
            fade: true,
            moment: Moment::Rhythm,
            steps: vec![
                step([P, P, P, P]),         // from the last (all off): 1 bucket
                step([C, P, Off, Off]),     // a pencil and an eraser: 2
                step([Off, Off, Off, Off]), // 1 eraser
                step([Off, Off, Off, Off]), // unchanged: 0
            ],
        };
        assert_eq!(message_counts_of(&lib, &seq, 1), Ok(vec![1, 2, 1, 0]));
        assert!(message_counts_of(&lib, &seq, 99).is_err());
        let mut short = seq.clone();
        short.steps[1].roles.pop();
        assert!(message_counts_of(&lib, &short, 1).is_err());
        short.steps.clear();
        assert!(message_counts_of(&lib, &short, 1).is_err());
        let mut long = seq.clone();
        long.steps = vec![seq.steps[0].clone(); light_core::library::MAX_STEPS + 1];
        assert!(
            message_counts_of(&lib, &long, 1).is_err(),
            "IPC input is capped"
        );
    }

    #[test]
    fn preview_generated_validates_for_current_n() {
        for n in [1u8, 4, 10, 16] {
            let lib = Library::builtin(n);
            for m in [Moment::Rhythm, Moment::Calm, Moment::BuildUp] {
                let seq = preview_generated_of(&lib, m, 42 + u64::from(n)).unwrap();
                assert_eq!(seq.moment, m);
                assert!(seq.validate(n).is_ok());
            }
        }
    }

    #[test]
    fn a_preview_for_another_segment_count_than_the_strip_is_refused() {
        let lib = crate::library_store::seeded_builtin(10);
        let pal = lib.palettes[0].1.clone();
        let p = preview_palette_of(&lib, pal, lib.sequences[0].0).unwrap();
        let strip = |segments| StripStatus::Connected {
            name: "n".into(),
            segments,
            reported: 10,
            ip: None,
        };
        assert!(fit_strip(p.clone(), &strip(10), &lib).is_ok());
        assert_eq!(
            fit_strip(p.clone(), &strip(6), &lib).unwrap_err(),
            "That sequence does not fit the strip."
        );
        assert!(fit_strip(p, &StripStatus::Connecting, &lib).is_ok());
    }

    #[test]
    fn pattern_sequence_works_without_strip() {
        use light_core::patterns::Pattern;
        // No strip connected: the library's own segment count rules.
        let lib = Library::builtin(8);
        let seq = pattern_sequence_of(&lib, Pattern::CrossPairs).unwrap();
        assert!(seq.validate(8).is_ok());
        assert!(seq.steps.iter().all(|s| s.roles.len() == 8));
    }

    #[test]
    fn pattern_sequence_is_deterministic() {
        use light_core::patterns::Pattern;
        let lib = Library::builtin(8);
        assert_eq!(
            pattern_sequence_of(&lib, Pattern::CrossPairs).unwrap(),
            pattern_sequence_of(&lib, Pattern::CrossPairs).unwrap()
        );
    }

    #[test]
    fn pattern_sequence_rejects_unknown_pattern() {
        use light_core::patterns::Pattern;
        assert!(serde_json::from_str::<Pattern>(r#""nope""#).is_err());
        assert!(serde_json::from_str::<Pattern>(r#""halvesBlinkX""#).is_err());
        assert!(serde_json::from_str::<Pattern>(r#""crossPairs""#).is_ok());
    }

    #[test]
    fn ui_command_dto_parses_and_rejects_unknown() {
        let parse = |j: &str| serde_json::from_str::<UiCommandDto>(j);
        assert_eq!(
            parse(r#"{"kind":"lights","on":false}"#).ok(),
            Some(UiCommandDto::Lights { on: false })
        );
        assert_eq!(
            UiCommand::from(parse(r#"{"kind":"force","moment":"buildUp"}"#).unwrap()),
            UiCommand::Force(Moment::BuildUp)
        );
        assert_eq!(parse(r#"{"kind":"auto"}"#).ok(), Some(UiCommandDto::Auto));
        assert!(parse(r#"{"kind":"reboot"}"#).is_err());
        assert!(parse(r#"{"kind":"force","moment":"loud"}"#).is_err());
    }
}

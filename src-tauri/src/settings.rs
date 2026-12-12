//! Non-secret user settings: one JSON file in the app config dir, written atomically.
//! The strip's `local_key` never goes through here (spec §12).

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::ops::RangeInclusive;
use std::path::Path;

use light_core::detect::DetectorParams;
use serde::{Deserialize, Serialize};

const MAX_NAME: usize = 255;
/// A real file is under 1 KiB; a bigger one is hand-edited garbage and must not be read whole.
const MAX_BYTES: u64 = 64 << 10;

/// `serde_json`'s own message echoes the offending value; only its kind and position are safe to log.
pub(crate) fn describe(e: &serde_json::Error) -> String {
    format!("{:?} at {}:{}", e.classify(), e.line(), e.column())
}

/// Reads at most `max` bytes: `None` when the file is bigger.
pub(crate) fn read_capped(path: &Path, max: u64) -> io::Result<Option<String>> {
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(max + 1)
        .read_to_string(&mut text)?;
    Ok((text.len() as u64 <= max).then_some(text))
}

/// When the Dock icon shows; anything else is rejected by serde.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ShowInDock {
    /// Only while the editor window is open.
    #[default]
    Editor,
    Always,
}

/// Whether the app is a regular (Dock) app right now.
#[must_use]
pub const fn dock_visible(mode: ShowInDock, editor_open: bool) -> bool {
    matches!(mode, ShowInDock::Always) || editor_open
}

/// Most audio inputs whose detector settings are remembered besides the active one.
pub const MAX_INPUTS: usize = 16;
/// Key of "System default" in `detector_by_input` (never a valid device name: it is empty).
pub const SYSTEM_DEFAULT: &str = "";

/// The detector settings that belong to one audio input.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DetectorConfig {
    pub sensitivity: u8,
    pub calm_kick_db: f32,
    pub calm_high_db: f32,
    pub riser_db: f32,
}

impl Default for DetectorConfig {
    /// The "Reset to defaults" values.
    fn default() -> Self {
        let d = DetectorParams::default();
        Self {
            sensitivity: 5,
            calm_kick_db: d.calm_kick_db,
            calm_high_db: d.calm_high_db,
            riser_db: d.riser_db,
        }
    }
}

impl DetectorConfig {
    fn validate(self) -> Result<(), String> {
        if !(1..=10).contains(&self.sensitivity) {
            return Err("sensitivity must be 1 to 10".into());
        }
        if !CALM_KICK_DB.contains(&self.calm_kick_db) {
            return Err(range_msg("kick", &CALM_KICK_DB));
        }
        if !CALM_HIGH_DB.contains(&self.calm_high_db) {
            return Err(range_msg("highs", &CALM_HIGH_DB));
        }
        if !RISER_DB.contains(&self.riser_db) {
            return Err(range_msg("riser", &RISER_DB));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Settings {
    pub midi_source: Option<String>,
    pub audio_input: Option<String>,
    /// 4, 8 or 16.
    pub phrase_bars: u8,
    /// 1..=10.
    pub sensitivity: u8,
    /// 10..=100.
    pub brightness_pct: u8,
    /// 0..=500.
    pub lead_ms: u16,
    pub lights_on: bool,
    /// Detection panel: dB under the learned level that count as quiet. 8..=30.
    pub calm_kick_db: f32,
    /// 6..=24.
    pub calm_high_db: f32,
    /// Rise of the bar means of highs that makes a riser. 2..=15.
    pub riser_db: f32,
    /// Show the `?` help tooltips in the editor.
    pub help_tooltips: bool,
    pub show_in_dock: ShowInDock,
    /// Detector settings of the inputs that are not active (the active input's live in the
    /// top-level fields above). Owned by Rust: `switch_input` rewrites it on every save.
    pub detector_by_input: BTreeMap<String, DetectorConfig>,
}

/// Nearest tenth of a dB.
#[must_use]
pub fn round_db(x: f32) -> f32 {
    (x * 10.0).round() / 10.0
}

pub const CALM_KICK_DB: RangeInclusive<f32> = 8.0..=30.0;
pub const CALM_HIGH_DB: RangeInclusive<f32> = 6.0..=24.0;
pub const RISER_DB: RangeInclusive<f32> = 2.0..=15.0;

/// "<what> threshold must be <lo> to <hi> dB", from the range constant (whole dB).
fn range_msg(what: &str, r: &RangeInclusive<f32>) -> String {
    format!("{what} threshold must be {} to {} dB", r.start(), r.end())
}

impl Default for Settings {
    fn default() -> Self {
        let d = DetectorParams::default();
        Settings {
            midi_source: None,
            audio_input: None,
            phrase_bars: 8,
            sensitivity: 5,
            brightness_pct: 100,
            lead_ms: 100,
            lights_on: true,
            calm_kick_db: d.calm_kick_db,
            calm_high_db: d.calm_high_db,
            riser_db: d.riser_db,
            help_tooltips: true,
            show_in_dock: ShowInDock::Editor,
            detector_by_input: BTreeMap::new(),
        }
    }
}

pub(crate) fn check_name(what: &str, name: Option<&String>) -> Result<(), String> {
    let Some(n) = name else { return Ok(()) };
    if n.is_empty() || n.chars().count() > MAX_NAME || n.chars().any(char::is_control) {
        return Err(format!("invalid {what} name"));
    }
    Ok(())
}

impl Settings {
    /// # Errors
    /// Returns what is out of range; every IPC argument goes through this.
    pub fn validate(&self) -> Result<(), String> {
        check_name("MIDI source", self.midi_source.as_ref())?;
        check_name("audio input", self.audio_input.as_ref())?;
        if ![4, 8, 16].contains(&self.phrase_bars) {
            return Err("phrase must be 4, 8 or 16 bars".into());
        }
        self.detector().validate()?;
        if self.detector_by_input.len() > MAX_INPUTS {
            return Err("too many audio inputs".into());
        }
        for (name, cfg) in &self.detector_by_input {
            if !name.is_empty() {
                check_name("audio input", Some(name))?;
            }
            cfg.validate()?;
        }
        if !(10..=100).contains(&self.brightness_pct) {
            return Err("brightness must be 10 to 100".into());
        }
        if self.lead_ms > 500 {
            return Err("lead must be 0 to 500 ms".into());
        }
        Ok(())
    }

    /// Snaps every threshold (top-level and per input) to a tenth of a dB.
    pub fn round_thresholds(&mut self) {
        for (k, h, r) in std::iter::once((
            &mut self.calm_kick_db,
            &mut self.calm_high_db,
            &mut self.riser_db,
        ))
        .chain(
            self.detector_by_input
                .values_mut()
                .map(|c| (&mut c.calm_kick_db, &mut c.calm_high_db, &mut c.riser_db)),
        ) {
            (*k, *h, *r) = (round_db(*k), round_db(*h), round_db(*r));
        }
    }

    /// The active input's detector settings.
    #[must_use]
    pub const fn detector(&self) -> DetectorConfig {
        DetectorConfig {
            sensitivity: self.sensitivity,
            calm_kick_db: self.calm_kick_db,
            calm_high_db: self.calm_high_db,
            riser_db: self.riser_db,
        }
    }

    fn input_key(input: Option<&String>) -> String {
        input.cloned().unwrap_or_else(|| SYSTEM_DEFAULT.to_string())
    }

    /// Call on a settings value about to replace `prev`. The map always comes from `prev` (the
    /// UI never edits it). If the audio input changed, the outgoing input's values are kept and
    /// the incoming input's come back, or the defaults if it is new. Old files need no migration:
    /// their top-level values are the current input's.
    pub fn switch_input(&mut self, prev: &Settings) {
        self.detector_by_input = prev.detector_by_input.clone();
        if self.audio_input == prev.audio_input {
            return;
        }
        let map = &mut self.detector_by_input;
        map.insert(Self::input_key(prev.audio_input.as_ref()), prev.detector());
        let cfg = map
            .remove(&Self::input_key(self.audio_input.as_ref()))
            .unwrap_or_default();
        // Never evict System default or the entry just stored.
        let keep = Self::input_key(prev.audio_input.as_ref());
        while map.len() > MAX_INPUTS {
            let Some(k) = map
                .keys()
                .find(|k| **k != keep && *k != SYSTEM_DEFAULT)
                .cloned()
            else {
                break;
            };
            map.remove(&k);
        }
        (
            self.sensitivity,
            self.calm_kick_db,
            self.calm_high_db,
            self.riser_db,
        ) = (
            cfg.sensitivity,
            cfg.calm_kick_db,
            cfg.calm_high_db,
            cfg.riser_db,
        );
    }
}

/// Defaults on a missing, corrupt or invalid file.
#[must_use]
pub fn load(path: &Path) -> Settings {
    let text = match read_capped(path, MAX_BYTES) {
        Ok(Some(t)) => t,
        Ok(None) => {
            log::warn!("settings too large, using defaults");
            keep_aside(path);
            return Settings::default();
        }
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                log::warn!("settings unreadable, using defaults: {e}");
                keep_aside(path);
            }
            return Settings::default();
        }
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(mut s) => {
            // The riser range used to start at 1 dB: raise old values instead of resetting the file.
            let min = *RISER_DB.start();
            s.riser_db = s.riser_db.max(min);
            for c in s.detector_by_input.values_mut() {
                c.riser_db = c.riser_db.max(min);
            }
            // Same order as `AppState::persist`: a 7.96 that saves as 8.0 must load as 8.0.
            s.round_thresholds();
            match s.validate() {
                Ok(()) => s,
                Err(e) => {
                    log::warn!("settings invalid, using defaults: {e}");
                    keep_aside(path);
                    Settings::default()
                }
            }
        }
        Err(e) => {
            log::warn!("settings corrupt, using defaults: {}", describe(&e));
            keep_aside(path);
            Settings::default()
        }
    }
}

/// Spec §12: an invalid file is copied to `<name>.json.bad` so the next save never loses the user's data.
pub(crate) fn keep_aside(path: &Path) {
    if let Err(e) = std::fs::copy(path, path.with_extension("json.bad")) {
        log::warn!("cannot keep a copy of an invalid file: {e}");
    }
}

/// Writes `bytes` to a temp file next to `path`, then renames over it. With `durable` the temp file
/// is synced to disk before the rename, so a power loss never leaves an empty file in place.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8], durable: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    if durable {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    } else {
        std::fs::write(&tmp, bytes)?;
    }
    std::fs::rename(&tmp, path)
}

/// Atomic write of the settings file.
///
/// # Errors
/// Returns the I/O (or serialisation) error.
pub fn save(path: &Path, s: &Settings) -> io::Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(s)?, true)
}

/// Detector thresholds: the panel sets the base, the popover's sensitivity shifts the calm ones
/// (higher means Calm sooner: they drop `sensitivity - 5` dB). Riser is not shifted.
#[must_use]
pub fn detector_params(s: &Settings) -> DetectorParams {
    let shift = f32::from(s.sensitivity) - 5.0;
    DetectorParams {
        calm_kick_db: s.calm_kick_db - shift,
        calm_high_db: s.calm_high_db - shift,
        riser_db: s.riser_db,
        ..DetectorParams::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        (dir, p)
    }

    #[test]
    fn keep_aside_copies_next_to_the_file_as_json_bad() {
        let (_d, p) = tmp();
        std::fs::write(&p, b"x").unwrap();
        keep_aside(&p);
        assert_eq!(std::fs::read(p.with_extension("json.bad")).unwrap(), b"x");
    }

    #[test]
    fn settings_without_help_tooltips_defaults_true() {
        let (_d, p) = tmp();
        std::fs::write(&p, r#"{"phraseBars":4}"#).unwrap();
        let s = load(&p);
        assert!(s.help_tooltips);
        assert_eq!(s.phrase_bars, 4);
        assert!(Settings::default().help_tooltips);
    }

    #[test]
    fn show_in_dock_defaults_to_editor_and_old_files_load() {
        let (_d, p) = tmp();
        std::fs::write(&p, r#"{"phraseBars":4}"#).unwrap();
        assert_eq!(load(&p).show_in_dock, ShowInDock::Editor);
        std::fs::write(&p, r#"{"showInDock":"always"}"#).unwrap();
        assert_eq!(load(&p).show_in_dock, ShowInDock::Always);
        assert_eq!(
            serde_json::to_string(&ShowInDock::Editor).unwrap(),
            r#""editor""#
        );
    }

    #[test]
    fn unknown_show_in_dock_value_is_rejected() {
        assert!(serde_json::from_str::<Settings>(r#"{"showInDock":"never"}"#).is_err());
    }

    #[test]
    fn dock_is_visible_when_always_or_while_the_editor_is_open() {
        assert!(dock_visible(ShowInDock::Always, false));
        assert!(dock_visible(ShowInDock::Always, true));
        assert!(dock_visible(ShowInDock::Editor, true));
        assert!(!dock_visible(ShowInDock::Editor, false));
    }

    #[test]
    fn oversized_file_is_kept_aside_and_defaults_load() {
        let (d, p) = tmp();
        let body = format!(r#"{{"phraseBars":4}}{}"#, " ".repeat(65 * 1024));
        std::fs::write(&p, body).unwrap();
        assert_eq!(load(&p), Settings::default());
        assert!(d.path().join("settings.json.bad").exists());
    }

    #[test]
    fn invalid_file_is_kept_aside_before_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(load(&path), Settings::default());
        let kept = dir.path().join("settings.json.bad");
        assert_eq!(std::fs::read(&kept).unwrap(), b"{not json");
    }

    #[test]
    fn non_utf8_file_is_kept_aside_before_defaults() {
        let (d, p) = tmp();
        std::fs::write(&p, [0xff, 0xfe, 0x00, 0x80]).unwrap();
        assert_eq!(load(&p), Settings::default());
        assert_eq!(
            std::fs::read(d.path().join("settings.json.bad")).unwrap(),
            [0xff, 0xfe, 0x00, 0x80]
        );
    }

    #[test]
    fn eviction_keeps_system_default_and_the_key_just_stored() {
        // "" and "zz" sort around the evictable keys; both must survive a full map.
        let mut cur = on(None);
        for i in 0..MAX_INPUTS + 3 {
            let next = Settings {
                audio_input: Some(format!("in{i:02}")),
                ..cur.clone()
            };
            cur = saved(&cur, next);
        }
        let last = Settings {
            audio_input: Some("zz".into()),
            ..cur.clone()
        };
        cur = saved(&cur, last);
        let back = Settings {
            audio_input: Some("in00".into()),
            ..cur.clone()
        };
        cur = saved(&cur, back);
        assert!(cur.detector_by_input.contains_key(SYSTEM_DEFAULT));
        assert!(cur.detector_by_input.contains_key("zz"));
        assert!(cur.detector_by_input.len() <= MAX_INPUTS);
    }

    #[test]
    fn defaults_on_missing_or_corrupt_file() {
        let (_d, p) = tmp();
        assert_eq!(load(&p), Settings::default());
        std::fs::write(&p, "{not json").unwrap();
        assert_eq!(load(&p), Settings::default());
    }

    #[test]
    fn invalid_values_fall_back_to_defaults() {
        let (_d, p) = tmp();
        std::fs::write(&p, r#"{"phraseBars":5}"#).unwrap();
        assert_eq!(load(&p), Settings::default());
        std::fs::write(&p, r#"{"sensitivity":0}"#).unwrap();
        assert_eq!(load(&p), Settings::default());
    }

    #[test]
    fn save_is_atomic_and_round_trips() {
        let (d, p) = tmp();
        let s = Settings {
            midi_source: Some("IAC Driver".into()),
            phrase_bars: 16,
            lead_ms: 250,
            lights_on: false,
            ..Settings::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
        let names: Vec<_> = std::fs::read_dir(d.path()).unwrap().collect();
        assert_eq!(names.len(), 1, "no temp file left behind");
    }

    #[test]
    fn a_durable_save_leaves_the_new_file_and_no_temp_file() {
        let (d, p) = tmp();
        save(&p, &Settings::default()).unwrap();
        let s = Settings {
            phrase_bars: 16,
            ..Settings::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
        assert!(!d.path().join("settings.json.tmp").exists());
    }

    #[test]
    fn save_creates_missing_config_dir() {
        let (d, _) = tmp();
        let p = d.path().join("fresh").join("config").join("settings.json");
        save(&p, &Settings::default()).unwrap();
        assert_eq!(load(&p), Settings::default());
    }

    #[test]
    fn rejects_control_chars_and_long_names() {
        let with = |n: &str| Settings {
            midi_source: Some(n.into()),
            ..Settings::default()
        };
        assert!(with("ok name").validate().is_ok());
        assert!(with("bad\nname").validate().is_err());
        assert!(with("").validate().is_err());
        assert!(with(&"a".repeat(256)).validate().is_err());
        assert!(with(&"a".repeat(255)).validate().is_ok());
    }

    #[test]
    fn a_name_with_a_trailing_space_is_accepted() {
        let n = "USB Audio CODEC ";
        assert!(on(Some(n)).validate().is_ok());
        let midi = Settings {
            midi_source: Some(n.into()),
            ..Settings::default()
        };
        assert!(midi.validate().is_ok());
    }

    #[test]
    fn check_name_refuses_tab_nul_and_next_line_but_accepts_only_spaces() {
        for bad in ["a\tb", "a\0b", "a\u{85}b"] {
            assert!(check_name("x", Some(&bad.to_string())).is_err(), "{bad:?}");
        }
        // The system may report a name of only spaces.
        assert!(check_name("x", Some(&"   ".to_string())).is_ok());
    }

    #[test]
    fn a_100_char_name_is_accepted() {
        assert!(on(Some(&"a".repeat(100))).validate().is_ok());
    }

    fn on(input: Option<&str>) -> Settings {
        Settings {
            audio_input: input.map(String::from),
            ..Settings::default()
        }
    }

    /// What the app does on a save: the UI's value, then the switch against the stored one.
    fn saved(prev: &Settings, mut new: Settings) -> Settings {
        new.switch_input(prev);
        new
    }

    #[test]
    fn old_file_keeps_its_values_for_the_current_input() {
        let old: Settings =
            serde_json::from_str(r#"{"audioInput":"USB","sensitivity":8,"calmKickDb":20}"#)
                .unwrap();
        assert!(old.detector_by_input.is_empty());
        let away = saved(
            &old,
            Settings {
                audio_input: None,
                ..old.clone()
            },
        );
        assert_eq!(
            away.detector(),
            DetectorConfig::default(),
            "new input: defaults"
        );
        let back = saved(
            &away,
            Settings {
                audio_input: Some("USB".into()),
                ..away.clone()
            },
        );
        assert_eq!((back.sensitivity, back.calm_kick_db), (8, 20.0));
    }

    #[test]
    fn each_input_keeps_its_thresholds() {
        let a = Settings {
            sensitivity: 9,
            riser_db: 4.0,
            ..on(Some("Mic A"))
        };
        let b = saved(&a, on(Some("Mic B")));
        assert_eq!(b.detector(), DetectorConfig::default());
        let b = Settings {
            calm_high_db: 20.0,
            ..b
        };
        let a2 = saved(
            &b,
            Settings {
                audio_input: Some("Mic A".into()),
                ..b.clone()
            },
        );
        assert_eq!(
            (a2.sensitivity, a2.riser_db, a2.calm_high_db),
            (9, 4.0, 12.0)
        );
        let b2 = saved(
            &a2,
            Settings {
                audio_input: Some("Mic B".into()),
                ..a2.clone()
            },
        );
        assert_eq!((b2.sensitivity, b2.calm_high_db), (5, 20.0));
        let sys = saved(
            &b2,
            Settings {
                audio_input: None,
                ..b2.clone()
            },
        );
        assert!(!sys.detector_by_input.contains_key(SYSTEM_DEFAULT));
        let back = saved(
            &sys,
            Settings {
                audio_input: Some("Mic B".into()),
                ..sys.clone()
            },
        );
        assert!(back.detector_by_input.contains_key(SYSTEM_DEFAULT));
        assert!(back.validate().is_ok());
    }

    #[test]
    fn the_ui_cannot_edit_the_map_and_it_stays_bounded() {
        let mut cur = on(Some("in0"));
        let mut forged = cur.clone();
        forged.detector_by_input.insert(
            "x".into(),
            DetectorConfig {
                sensitivity: 9,
                ..Default::default()
            },
        );
        assert!(saved(&cur, forged).detector_by_input.is_empty());
        for i in 1..40 {
            let next = Settings {
                audio_input: Some(format!("in{i}")),
                ..cur.clone()
            };
            cur = saved(&cur, next);
            assert!(cur.detector_by_input.len() <= MAX_INPUTS);
            assert!(cur.validate().is_ok());
        }
    }

    #[test]
    fn the_map_is_validated() {
        let with = |k: &str, c: DetectorConfig| {
            let mut s = Settings::default();
            s.detector_by_input.insert(k.into(), c);
            s
        };
        let ok = DetectorConfig::default();
        assert!(with("USB", ok).validate().is_ok());
        assert!(with(SYSTEM_DEFAULT, ok).validate().is_ok());
        assert!(with("bad\nname", ok).validate().is_err());
        assert!(with("x ", ok).validate().is_ok());
        assert!(with(&"x".repeat(256), ok).validate().is_err());
        assert!(
            with(
                "USB",
                DetectorConfig {
                    riser_db: 99.0,
                    ..ok
                }
            )
            .validate()
            .is_err()
        );
        let mut many = Settings::default();
        for i in 0..=MAX_INPUTS {
            many.detector_by_input.insert(format!("in{i}"), ok);
        }
        assert!(many.validate().is_err());
    }

    #[test]
    fn the_reset_defaults_are_the_detector_defaults() {
        let d = DetectorParams::default();
        let want = (d.calm_kick_db, d.calm_high_db, d.riser_db);
        let c = DetectorConfig::default();
        assert_eq!((c.calm_kick_db, c.calm_high_db, c.riser_db), want);
        let s = Settings::default();
        assert_eq!((s.calm_kick_db, s.calm_high_db, s.riser_db), want);
    }

    /// The defaults follow the detector: a retune outside the panel's ranges must fail here, not
    /// on a user's first save.
    #[test]
    fn the_defaults_are_valid() {
        assert!(Settings::default().validate().is_ok());
        assert!(DetectorConfig::default().validate().is_ok());
    }

    #[test]
    fn the_threshold_range_messages_are_pinned() {
        let bad = |f: fn(&mut DetectorConfig)| {
            let mut c = DetectorConfig::default();
            f(&mut c);
            c.validate().unwrap_err()
        };
        assert_eq!(
            bad(|c| c.calm_kick_db = 99.0),
            "kick threshold must be 8 to 30 dB"
        );
        assert_eq!(
            bad(|c| c.calm_high_db = 99.0),
            "highs threshold must be 6 to 24 dB"
        );
        assert_eq!(
            bad(|c| c.riser_db = 99.0),
            "riser threshold must be 2 to 15 dB"
        );
    }

    #[test]
    fn thresholds_default_to_the_detector_and_old_files_load() {
        let d = DetectorParams::default();
        let s = Settings::default();
        assert_eq!(
            (s.calm_kick_db, s.calm_high_db, s.riser_db),
            (d.calm_kick_db, d.calm_high_db, d.riser_db)
        );
        let old: Settings = serde_json::from_str(r#"{"sensitivity":7}"#).unwrap();
        assert_eq!((old.sensitivity, old.calm_kick_db), (7, 16.0));
        let bad = |f: fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            s.validate().is_err()
        };
        assert!(
            bad(|s| s.calm_kick_db = 7.0)
                && bad(|s| s.calm_kick_db = 31.0)
                && bad(|s| s.calm_kick_db = 7.9)
                && bad(|s| s.calm_kick_db = f32::NAN)
        );
        assert!(bad(|s| s.calm_high_db = 5.0) && bad(|s| s.calm_high_db = 25.0));
        assert!(
            bad(|s| s.riser_db = 1.9) && bad(|s| s.riser_db = 16.0) && bad(|s| s.riser_db = 15.1)
        );
        assert!(!bad(|s| s.riser_db = 15.0) && !bad(|s| s.riser_db = 2.0));
        assert!(bad(|s| s.riser_db = f32::INFINITY));
    }

    #[test]
    fn load_rounds_thresholds_before_validating() {
        let (_d, p) = tmp();
        std::fs::write(&p, r#"{"calmKickDb":7.96,"phraseBars":4}"#).unwrap();
        let s = load(&p);
        assert_eq!((s.calm_kick_db, s.phrase_bars), (8.0, 4));
    }

    #[test]
    fn old_integer_settings_file_loads() {
        let (_d, p) = tmp();
        std::fs::write(
            &p,
            r#"{"calmKickDb":16,"calmHighDb":12,"riserDb":7,
                "detectorByInput":{"USB":{"sensitivity":5,"calmKickDb":16,"calmHighDb":12,"riserDb":7}}}"#,
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(
            (s.calm_kick_db, s.calm_high_db, s.riser_db),
            (16.0, 12.0, 7.0)
        );
        let u = s.detector_by_input["USB"];
        assert_eq!(
            (u.calm_kick_db, u.calm_high_db, u.riser_db),
            (16.0, 12.0, 7.0)
        );
    }

    #[test]
    fn old_riser_below_the_range_loads_clamped_and_keeps_the_rest() {
        let (_d, p) = tmp();
        std::fs::write(
            &p,
            r#"{"midiSource":"IAC Driver","brightnessPct":40,"riserDb":1.5,
                "detectorByInput":{"USB":{"sensitivity":5,"calmKickDb":16,"calmHighDb":12,"riserDb":1.0}}}"#,
        )
        .unwrap();
        let s = load(&p);
        assert_eq!(s.riser_db, 2.0);
        assert_eq!(s.detector_by_input["USB"].riser_db, 2.0);
        assert_eq!(s.midi_source.as_deref(), Some("IAC Driver"));
        assert_eq!(s.brightness_pct, 40);
    }

    #[test]
    fn detector_params_shift_keeps_tenths() {
        let s = Settings {
            sensitivity: 7,
            calm_kick_db: 14.3,
            ..Settings::default()
        };
        assert!((detector_params(&s).calm_kick_db - 12.3).abs() < 1e-4);
    }

    #[test]
    fn sensitivity_5_is_default_params() {
        let d = DetectorParams::default();
        let st = |sensitivity| Settings {
            sensitivity,
            ..Settings::default()
        };
        let p = detector_params(&st(5));
        assert!((p.riser_db - d.riser_db).abs() < 1e-6);
        assert!((p.calm_kick_db - d.calm_kick_db).abs() < 1e-6);
        assert!((p.calm_high_db - d.calm_high_db).abs() < 1e-6);
        assert!(detector_params(&st(10)).calm_kick_db < d.calm_kick_db);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn any_valid() -> impl Strategy<Value = Settings> {
            (
                proptest::option::of("[a-zA-Z0-9][a-zA-Z0-9 ]{0,60}[a-zA-Z0-9]"),
                prop::sample::select(vec![4u8, 8, 16]),
                1u8..=10,
                10u8..=100,
                0u16..=500,
                any::<bool>(),
                (8u8..=30, 6u8..=24, 3u8..=15),
            )
                .prop_map(
                    |(
                        m,
                        phrase_bars,
                        sensitivity,
                        brightness_pct,
                        lead_ms,
                        lights_on,
                        (k, h, r),
                    )| {
                        Settings {
                            midi_source: m,
                            phrase_bars,
                            sensitivity,
                            brightness_pct,
                            lead_ms,
                            lights_on,
                            calm_kick_db: f32::from(k),
                            calm_high_db: f32::from(h),
                            riser_db: f32::from(r),
                            ..Settings::default()
                        }
                    },
                )
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            #[test]
            fn arbitrary_bytes_never_panic_and_never_yield_invalid_settings(
                raw in proptest::collection::vec(any::<u8>(), 0..2048)
            ) {
                let (_d, p) = tmp();
                std::fs::write(&p, &raw).unwrap();
                let s = load(&p);
                prop_assert!(s.validate().is_ok());
                // Garbage is never accepted: unless the bytes are a valid file, defaults come back.
                if serde_json::from_slice::<Settings>(&raw).map_or(true, |x| x.validate().is_err()) {
                    prop_assert_eq!(s, Settings::default());
                }
            }

            #[test]
            fn valid_settings_round_trip(s in any_valid()) {
                prop_assert!(s.validate().is_ok());
                let (_d, p) = tmp();
                save(&p, &s).unwrap();
                prop_assert_eq!(load(&p), s);
            }
        }
    }
}

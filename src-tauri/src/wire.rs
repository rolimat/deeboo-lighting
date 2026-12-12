//! Generates `ui/src/wire.ts` from the Rust wire types (ts-rs is a dev-dependency: nothing here
//! ships). The test fails when the committed file differs; regenerate it with `UPDATE_FIXTURES=1`.
use ts_rs::{Config, TS};

use crate::commands::{
    AudioStatus, ClipDto, MidiStatus, MomentDto, PaletteView, Selection, Status, StripStatus,
    Thresholds, UiCommandDto,
};
use crate::editor_window::Section;
use crate::settings::{DetectorConfig, Settings, ShowInDock};
use light_core::detect::{Cause, Moment, Progress};
use light_core::library::{
    Interval, Library, MomentSet, Order, PaletteChange, Piece, SeqRef, Set, Shape,
};
use light_core::model::{Palette, Role, Sequence, Step, StepLen};
use light_core::paint::Hsv;
use light_core::patterns::{Pattern, for_moment};

use crate::qr::QrMatrix;
use crate::runtime::DetectorEvent;
use crate::wizard::state::{DeviceDto, Step as WizardStep, WizardState};

const WIRE_TS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/src/wire.ts");

const HEADER: &str =
    "// Generated from the Rust wire types by src-tauri/src/wire.rs. Do not edit.\n";

/// Every wire type the UI imports, in a fixed order. `MomentDto` is not listed: it renders as a
/// reference to `MomentName`, which `Moment` declares.
pub fn wire_ts() -> String {
    let cfg = Config::new();
    let decls = [
        StripStatus::decl(&cfg),
        MidiStatus::decl(&cfg),
        AudioStatus::decl(&cfg),
        Hsv::decl(&cfg),
        PaletteView::decl(&cfg),
        Selection::decl(&cfg),
        Moment::decl(&cfg),
        ClipDto::decl(&cfg),
        Status::decl(&cfg),
        UiCommandDto::decl(&cfg),
        Thresholds::decl(&cfg),
        ShowInDock::decl(&cfg),
        DetectorConfig::decl(&cfg),
        Settings::decl(&cfg),
        Section::decl(&cfg),
        QrMatrix::decl(&cfg),
        WizardStep::decl(&cfg),
        DeviceDto::decl(&cfg),
        WizardState::decl(&cfg),
        DetectorEvent::decl(&cfg),
        Cause::decl(&cfg),
        Progress::decl(&cfg),
        Pattern::decl(&cfg),
        Role::decl(&cfg),
        Palette::decl(&cfg),
        StepLen::decl(&cfg),
        Step::decl(&cfg),
        Sequence::decl(&cfg),
        Piece::decl(&cfg),
        Shape::decl(&cfg),
        Order::decl(&cfg),
        Interval::decl(&cfg),
        SeqRef::decl(&cfg),
        PaletteChange::decl(&cfg),
        MomentSet::decl(&cfg),
        Set::decl(&cfg),
        Library::decl(&cfg),
    ];
    let body: Vec<String> = decls.iter().map(|d| format!("export {d}")).collect();
    format!("{HEADER}\n{}\n\n{}\n", body.join("\n\n"), patterns_ts())
}

/// The 33 patterns by moment, in declaration order, with their UI labels. Names come from serde.
fn patterns_ts() -> String {
    fn json<T: serde::Serialize>(v: &T) -> String {
        serde_json::to_string(v).expect("serialize wire value")
    }
    let groups: Vec<String> = [Moment::Rhythm, Moment::Calm, Moment::BuildUp]
        .into_iter()
        .map(|m| {
            let items: Vec<String> = for_moment(m)
                .iter()
                .map(|p| format!("[{}, {}]", json(p), json(&p.label())))
                .collect();
            format!("  {}: [{}],", json(&m).trim_matches('"'), items.join(", "))
        })
        .collect();
    format!(
        "export const PATTERNS = {{\n{}\n}} as const satisfies Record<MomentName, readonly (readonly [PatternName, string])[]>;",
        groups.join("\n")
    )
}

/// With `UPDATE_FIXTURES=1` writes `text` to `path`; otherwise fails when the file differs.
pub fn check_or_update(path: &str, text: &str) {
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(path, text).expect("write wire file");
    }
    let committed =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("could not read {path}: {e}"));
    assert_eq!(
        committed, text,
        "{path} is stale: run UPDATE_FIXTURES=1 cargo test -p deeboo-lighting wire (in Docker) and commit it"
    );
}

#[test]
fn wire_ts_matches_the_rust_types() {
    check_or_update(WIRE_TS, &wire_ts());
}

#[test]
fn wire_ts_has_no_bigint() {
    assert!(!wire_ts().contains("bigint"));
}

#[test]
fn wire_ts_names_no_secret() {
    // `keyinvalid` (a status string) and `[key in string]` (a mapped type) are the only legitimate hits.
    let t = wire_ts()
        .to_lowercase()
        .replace("keyinvalid", "")
        .replace("[key in string]", "");
    for word in [
        "key",
        "token",
        "secret",
        "password",
        "usercode",
        "user_code",
    ] {
        assert!(!t.contains(word), "{word} in wire.ts");
    }
}

#[test]
fn every_pattern_name_is_in_patterns_exactly_once() {
    let decl = Pattern::decl(&Config::new());
    let names: Vec<&str> = decl.split('"').skip(1).step_by(2).collect();
    let patterns = patterns_ts();
    for name in &names {
        assert_eq!(
            patterns.matches(&format!("[\"{name}\", ")).count(),
            1,
            "{name} must be in PATTERNS exactly once"
        );
    }
    assert_eq!(patterns.matches("[\"").count(), names.len());
}

#[test]
fn moment_dto_is_the_same_wire_type_as_moment() {
    let cfg = Config::new();
    assert_eq!(MomentDto::decl(&cfg), Moment::decl(&cfg));
}

const BEHAVIOUR_FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../ui/src/fake/behaviour-fixture.json"
);

/// A small valid library: two palettes, the Auto set, one Rhythm sequence, a two-piece strip.
fn fixture_library() -> Library {
    let mut lib = Library::builtin(2);
    lib.palettes.truncate(2);
    lib.sets[0].palettes = vec![1, 2];
    lib.sequences = vec![(
        1,
        light_core::patterns::build(for_moment(Moment::Rhythm)[0], 2),
    )];
    lib
}

/// What the real `AppState::save_library` returns for `sent` over a state that holds `stored`.
fn library_case(name: &str, stored: &Library, sent: &Library) -> serde_json::Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    crate::library_store::save(&path, stored, true).unwrap();
    let state = crate::commands::AppState::default();
    state.init_library(path, 2);
    let saved = state.save_library(sent.clone()).unwrap();
    serde_json::json!({ "name": name, "stored": stored, "sent": sent, "saved": saved })
}

/// What the real `AppState::patch_settings` returns for `patch` over a state that holds `stored`.
fn settings_case(name: &str, stored: &Settings, change: &serde_json::Value) -> serde_json::Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    crate::settings::save(&path, stored).unwrap();
    let state = crate::commands::AppState::default();
    state.init_settings(path);
    let saved = state
        .patch_settings(change.as_object().unwrap().clone())
        .unwrap();
    serde_json::json!({ "name": name, "stored": stored, "patch": change, "saved": saved })
}

fn library_cases() -> [serde_json::Value; 5] {
    let base = fixture_library();
    let with_set = |id: u32, palette: u32, seq: u32| {
        let mut lib = base.clone();
        let mut pal = lib.palettes[0].1.clone();
        pal.name = "New palette".into();
        lib.palettes.push((palette, pal));
        let mut seq_copy = lib.sequences[0].1.clone();
        seq_copy.name = "New sequence".into();
        lib.sequences.push((seq, seq_copy));
        let mut set = lib.sets[0].clone();
        set.id = id;
        set.name = "New set".into();
        set.palettes = vec![palette];
        set.rhythm.sequences = vec![SeqRef::Id(seq)];
        lib.sets.push(set);
        lib
    };
    let mut renamed = base.clone();
    renamed.sets[0].name = "Renamed".into();
    renamed.palettes[1].1.name = "Also renamed".into();
    let mut two_sets = with_set(2, 3, 2);
    two_sets.active_set = 2;
    two_sets.active_palette = Some(3);
    let mut moved = two_sets.clone();
    moved.active_set = 1;
    moved.active_palette = None;
    moved.sets[1].name = "Edited".into();
    let mut live_removed = two_sets.clone();
    live_removed.sets.pop();
    let mut provisional_live = with_set(1_000_000, 1_000_001, 1_000_002);
    provisional_live.active_set = 1_000_000;
    provisional_live.active_palette = Some(1_000_001);
    [
        library_case(
            "new_set_and_palette_get_the_next_ids",
            &base,
            &with_set(1_000_000, 1_000_001, 1_000_002),
        ),
        library_case("known_ids_are_untouched", &base, &renamed),
        library_case(
            "the_live_selection_is_not_the_editors_to_move",
            &two_sets,
            &moved,
        ),
        library_case(
            "the_live_set_deleted_falls_back_to_the_first_and_drops_the_pin",
            &two_sets,
            &live_removed,
        ),
        library_case(
            "the_editors_provisional_live_ids_do_not_become_the_live_selection",
            &base,
            &provisional_live,
        ),
    ]
}

fn settings_cases() -> [serde_json::Value; 6] {
    let sys = Settings {
        sensitivity: 7,
        calm_kick_db: 20.5,
        calm_high_db: 10.5,
        riser_db: 8.5,
        ..Settings::default()
    };
    let mic = Settings {
        audio_input: Some("Mic".into()),
        sensitivity: 3,
        calm_kick_db: 12.5,
        calm_high_db: 15.5,
        riser_db: 3.5,
        ..Settings::default()
    };
    let remembered = |key: &str, of: &Settings| {
        std::collections::BTreeMap::from([(key.to_string(), of.detector())])
    };
    let mic_with_sys_remembered = Settings {
        detector_by_input: remembered("", &sys),
        ..mic.clone()
    };
    let with_source = Settings {
        midi_source: Some("IAC".into()),
        ..mic.clone()
    };
    [
        settings_case(
            "same_input_keeps_the_values",
            &mic,
            &serde_json::json!({ "sensitivity": 9, "brightnessPct": 50 }),
        ),
        settings_case(
            "a_patch_keeps_the_fields_it_does_not_name",
            &with_source,
            &serde_json::json!({ "leadMs": 50 }),
        ),
        settings_case(
            "a_new_input_gets_the_defaults_and_the_old_one_is_remembered",
            &sys,
            &serde_json::json!({ "audioInput": "Mic" }),
        ),
        settings_case(
            "going_back_restores_the_remembered_values",
            &mic_with_sys_remembered,
            &serde_json::json!({ "audioInput": null }),
        ),
        settings_case(
            "the_uis_map_is_ignored",
            &mic_with_sys_remembered,
            &serde_json::json!({ "detectorByInput": serde_json::to_value(remembered("Other", &mic)).unwrap() }),
        ),
        settings_case(
            "a_malformed_map_does_not_refuse_the_other_fields",
            &mic_with_sys_remembered,
            &serde_json::json!({ "leadMs": 50, "detectorByInput": { "X": { "sensitivity": 99 } } }),
        ),
    ]
}

fn behaviour_fixture() -> String {
    let mut text = serde_json::to_string_pretty(
        &serde_json::json!({ "saveLibrary": library_cases(), "patchSettings": settings_cases() }),
    )
    .expect("serialize behaviour fixture");
    text.push('\n');
    text
}

#[test]
fn behaviour_fixture_matches_the_commands() {
    check_or_update(BEHAVIOUR_FIXTURE, &behaviour_fixture());
}

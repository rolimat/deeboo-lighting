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

//! Generates `ui/src/wire.ts` from the Rust wire types (ts-rs is a dev-dependency: nothing here
//! ships). The test fails when the committed file differs; regenerate it with `UPDATE_FIXTURES=1`.
use ts_rs::{Config, TS};

use crate::commands::{
    AudioStatus, ClipDto, MidiStatus, PaletteView, Selection, Status, StripStatus, Thresholds,
    UiCommandDto,
};
use crate::editor_window::Section;
use crate::settings::{DetectorConfig, Settings, ShowInDock};
use light_core::detect::Moment;
use light_core::paint::Hsv;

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
    ];
    let body: Vec<String> = decls.iter().map(|d| format!("export {d}")).collect();
    format!("{HEADER}\n{}\n", body.join("\n\n"))
}

/// With `UPDATE_FIXTURES=1` writes `text` to `path`; otherwise fails when the file differs.
pub fn check_or_update(path: &str, text: &str) {
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(path, text).expect("write wire file");
    }
    let committed = std::fs::read_to_string(path).unwrap_or_default();
    assert_eq!(
        committed, text,
        "ui/src/wire.ts is stale: run UPDATE_FIXTURES=1 cargo test -p deeboo-lighting wire (in Docker) and commit it"
    );
}

#[test]
fn wire_ts_matches_the_rust_types() {
    check_or_update(WIRE_TS, &wire_ts());
}

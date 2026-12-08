// Generated from the Rust wire types by src-tauri/src/wire.rs. Do not edit.

export type StripStatus = { "kind": "notConfigured" } | { "kind": "connecting" } | { "kind": "connected", name: string, 
/**
 * Wired segments.
 */
segments: number, 
/**
 * What the controller reports (at least `segments`).
 */
reported: number, 
/**
 * The strip's LAN address (private ranges only), when known.
 */
ip?: string, } | { "kind": "error" } | { "kind": "keyInvalid" } | { "kind": "notFound" };

export type MidiStatus = { source: string | null, ok: boolean, };

export type AudioStatus = { ok: boolean, 
/**
 * The capture could not open or died; retried on the next play.
 */
failed?: boolean, device?: string, 
/**
 * Peak of the last beat in dBFS.
 */
levelDb?: number, };

export type Hsv = { 
/**
 * 0 to 360.
 */
h: number, 
/**
 * 0 to 1000.
 */
s: number, 
/**
 * 0 to 1000.
 */
v: number, };

export type PaletteView = { name: string, 
/**
 * Principal, Contraste, Suave.
 */
colours: [Hsv, Hsv, Hsv], };

export type Selection = { set: string, setId: number, 
/**
 * The palette follows the set's rotation (nothing pinned).
 */
paletteAuto: boolean, palette: PaletteView, };

export type MomentName = "rhythm" | "calm" | "buildUp";

export type ClipDto = { moment: MomentName, index: number, elapsed: number, total: number, };

export type Status = { strip: StripStatus, bpm: number | null, playing: boolean, beatInBar: number | null, barInPhrase: number | null, phraseBars: number, moment: MomentName, auto: boolean, predicted: boolean, lightsOn: boolean, midi: MidiStatus, audio: AudioStatus, selection: Selection, 
/**
 * Which entry of the live set's list plays now (the Sets tab highlights it).
 */
clip: ClipDto | null, };

export type UiCommand = { "kind": "lights", on: boolean, } | { "kind": "force", moment: MomentName, } | { "kind": "auto" };

export type Thresholds = { calmKickDb: number, calmHighDb: number, riserDb: number, };

export type ShowInDock = "editor" | "always";

export type DetectorConfig = { sensitivity: number, calmKickDb: number, calmHighDb: number, riserDb: number, };

export type Settings = { midiSource: string | null, audioInput: string | null, 
/**
 * 4, 8 or 16.
 */
phraseBars: number, 
/**
 * 1..=10.
 */
sensitivity: number, 
/**
 * 10..=100.
 */
brightnessPct: number, 
/**
 * 0..=500.
 */
leadMs: number, lightsOn: boolean, 
/**
 * Detection panel: dB under the learned level that count as quiet. 8..=30.
 */
calmKickDb: number, 
/**
 * 6..=24.
 */
calmHighDb: number, 
/**
 * Rise of the bar means of highs that makes a riser. 2..=15.
 */
riserDb: number, 
/**
 * Show the `?` help tooltips in the editor.
 */
helpTooltips: boolean, showInDock: ShowInDock, 
/**
 * Detector settings of the inputs that are not active (the active input's live in the
 * top-level fields above). Owned by Rust: `switch_input` rewrites it on every save.
 */
detectorByInput: { [key in string]: DetectorConfig }, };

export type Section = "sets" | "sequences" | "palettes" | "strip" | "detection" | "setup";

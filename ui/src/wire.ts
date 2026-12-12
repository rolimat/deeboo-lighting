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

export type QrMatrix = { size: number, 
/**
 * Encodes the login; never logged.
 */
modules: Array<boolean>, };

export type WizardStep = "login" | "devices" | "search" | "segments" | "save";

export type DeviceDto = { id: string, name: string, product: string, online: boolean, 
/**
 * Category `dd` (light strip).
 */
supported: boolean, 
/**
 * Why the device can't be chosen, when the cause is its data (missing or unusable credentials).
 */
reason: string | null, };

export type WizardState = { "kind": "idle" } | { "kind": "waitingScan", qr: QrMatrix, expiresAtUs: number, } | { "kind": "chooseStrip", devices: Array<DeviceDto>, } | { "kind": "searching", device: DeviceDto, sinceUs: number, help: boolean, } | { "kind": "listening", device: DeviceDto, sinceUs: number, } | { "kind": "identify", device: DeviceDto, segments: number, } | { "kind": "saved", device: DeviceDto, segments: number, } | { "kind": "failed", step: WizardStep, message: string, };

export type DetectorEvent = { kickDb: number, subDb: number, highDb: number, kickRefDb: number, subRefDb: number, highRefDb: number, moment: MomentName, 
/**
 * Why the moment last changed (`None` before any change).
 */
cause: Cause | null, progress: Progress, };

export type Cause = "riser" | "approach" | "attacks" | "hits" | "quiet" | "teaser" | "groove" | "kickDrop" | "hatsDrop" | "slowReturn" | "collapse" | "timeout" | "softBreak" | "phraseStart" | "undo";

export type Progress = { 
/**
 * Mean highs of the last closed bar.
 */
highBarDb: number | null, 
/**
 * Bars at the end of the history that do not fall (within the tolerance), of the `riser_need_bars` needed.
 */
riserBars: number, riserNeedBars: number, 
/**
 * Rise over those bars, of `riser_need_db` needed.
 */
riserRiseDb: number, riserNeedDb: number, riserNearRef: boolean, 
/**
 * Bars of Calm so far (0 outside Calm), of `approach_need_bars`.
 */
approachCalmBars: number, approachNeedBars: number, 
/**
 * 4-beat highs over their reference (needs `approach_need_above_db`: the param) and their rise.
 */
approachAboveDb: number, approachNeedAboveDb: number, approachRiseDb: number, approachNeedRiseDb: number, };

export type PatternName = "crossPairs" | "colourAndDark" | "whiteBackbeat" | "outsideIn" | "halvesBlink" | "crossPairsWhiteBackbeat" | "colourDarkWhite" | "outsideInWithDark" | "mirrorWithWhite" | "colourAndDarkTwoBars" | "everyOtherBeat" | "halvesWhiteBackbeat" | "outsideInTwoBars" | "crossPairsWhiteTurnaround" | "endsCentreAllDark" | "washAndSoften" | "endsWhiteThenWash" | "slowFadeToDark" | "colourAndWhite" | "centreToEnds" | "colourCycle" | "fadeAndReturn" | "slowWhiteBreath" | "longWash" | "whiteEndsSlowly" | "strobe" | "converge" | "colourStrobe" | "oddEvenStrobe" | "convergeThenStrobe" | "halves" | "oddEvenThenStrobe" | "fourPartChase";

export type Role = "principal" | "contraste" | "suave" | "white" | "off";

export type Palette = { name: string, principal: Hsv, contraste: Hsv, suave: Hsv, };

export type StepLen = "half" | "one" | "two" | "four";

export type Step = { len: StepLen, roles: Array<Role>, };

export type Sequence = { name: string, moment: MomentName, steps: Array<Step>, 
/**
 * Calm only: cross-fade between its steps.
 */
fade: boolean, };

export type Piece = { x: number, y: number, 
/**
 * Degrees, a multiple of 15 below 360.
 */
angle: number, 
/**
 * Length, 1 to 4.
 */
len: number, };

export type Shape = { pieces: Array<Piece>, };

export type Order = "inOrder" | "random" | "fixed";

export type Interval = { "bars": number } | "oncePerBreak";

export type SeqRef = { "id": number } | "generated" | { "pattern": PatternName };

export type PaletteChange = "atDrop" | { "bars": number };

export type MomentSet = { sequences: Array<SeqRef>, order: Order, interval: Interval, };

export type LibrarySet = { id: number, name: string, rhythm: MomentSet, calm: MomentSet, buildup: MomentSet, palettes: Array<number>, paletteOrder: Order, paletteChange: PaletteChange, };

export type Library = { schemaVersion: number, shape: Shape, 
/**
 * `(id, palette)`. An id the backend does not know is a client-side handle; Rust assigns the real id on save.
 */
palettes: Array<[number, Palette]>, 
/**
 * `(id, sequence)`. An id the backend does not know is a client-side handle; Rust assigns the real id on save.
 */
sequences: Array<[number, Sequence]>, sets: Array<LibrarySet>, activeSet: number, 
/**
 * `None` = Auto: follow the active set's palette rotation.
 */
activePalette: number | null, };

export const PATTERNS = {
  rhythm: [["crossPairs", "Cross pairs"], ["colourAndDark", "Colour and dark"], ["whiteBackbeat", "White backbeat"], ["outsideIn", "Outside in"], ["halvesBlink", "Halves blink"], ["crossPairsWhiteBackbeat", "Cross pairs + white backbeat"], ["colourDarkWhite", "Colour, dark, white"], ["outsideInWithDark", "Outside in, with dark"], ["mirrorWithWhite", "Mirror with white"], ["colourAndDarkTwoBars", "Colour and dark, two bars"], ["everyOtherBeat", "Every other beat"], ["halvesWhiteBackbeat", "Halves + white backbeat"], ["outsideInTwoBars", "Outside in, two bars"], ["crossPairsWhiteTurnaround", "Cross pairs, white turnaround"], ["endsCentreAllDark", "Ends, centre, all, dark"]],
  calm: [["washAndSoften", "Wash and soften"], ["endsWhiteThenWash", "Ends white, then wash"], ["slowFadeToDark", "Slow fade to dark"], ["colourAndWhite", "Colour and white"], ["centreToEnds", "Centre to ends"], ["colourCycle", "Colour cycle"], ["fadeAndReturn", "Fade and return"], ["slowWhiteBreath", "Slow white breath"], ["longWash", "Long wash"], ["whiteEndsSlowly", "White ends, slowly"]],
  buildUp: [["strobe", "Strobe"], ["converge", "Converge"], ["colourStrobe", "Colour strobe"], ["oddEvenStrobe", "Odd / even strobe"], ["convergeThenStrobe", "Converge, then strobe"], ["halves", "Halves"], ["oddEvenThenStrobe", "Odd / even, then strobe"], ["fourPartChase", "Four-part chase"]],
} as const satisfies Record<MomentName, readonly (readonly [PatternName, string])[]>;

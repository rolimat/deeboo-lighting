import type { Backend, Commands, Events } from "../ipc";
import { remapLibrary, type IdMap } from "../editor/state/ids";
import { PATTERNS } from "../wire";
import type {
  DetectorConfig,
  Library,
  MomentName,
  Piece,
  Selection,
  Settings,
  Status,
  WizardState,
} from "../wire";
import {
  defaultAudioInputs,
  defaultLibrary,
  defaultMidiSources,
  defaultSettings,
  defaultStatus,
  defaultWizard,
  gen,
} from "./defaults";

/** Carried by every fake as `marker`, so a build check can grep `ui/dist` for it like the mocks' markers. */
export const FAKE_MARKER = "__DEEBOO_FAKE_BACKEND__";

export interface FakeState {
  settings: Settings;
  library: Library;
  status: Status;
  wizard: WizardState;
  midiSources: string[];
  audioInputs: string[];
}

type Handler<K extends keyof Commands> = (
  args: Commands[K]["args"],
  state: FakeState,
) => Commands[K]["result"] | Promise<Commands[K]["result"]>;

export interface FakeBackend extends Backend {
  readonly marker: typeof FAKE_MARKER;
  state: FakeState;
  /** Arguments of every call of `cmd`, oldest first. `wizard_start` is stored without its code. */
  calls<K extends keyof Commands>(cmd: K): Commands[K]["args"][];
  /** Replaces one handler for this fake only. */
  on<K extends keyof Commands>(cmd: K, handler: Handler<K>): void;
  emit<E extends keyof Events>(event: E, payload: Events[E]): void;
  /**
   * The user clicks the window's close button. Like Rust: when something listens for `editor-flush` the
   * editor is asked to save and must answer `editor_flushed` (the fake has no 2 s limit); then the window closes.
   */
  requestClose(): Promise<void>;
  /** What Rust would have done, in order: `close` (editor destroyed) or `exit` (app exited). */
  readonly performed: ("close" | "exit")[];
}

const none = () => undefined;

/** What the popover shows for the library's live set and pin (the first palette stands in for Auto). */
function selectionOf(lib: Library): Selection {
  const set = lib.sets.find((s) => s.id === lib.activeSet);
  const id = lib.activePalette ?? set?.palettes[0];
  const palette = lib.palettes.find(([p]) => p === id)?.[1] ?? lib.palettes[0]?.[1];
  return {
    set: set?.name ?? "",
    setId: lib.activeSet,
    paletteAuto: lib.activePalette === null,
    palette: {
      name: palette?.name ?? "",
      colours: palette
        ? [palette.principal, palette.contraste, palette.suave]
        : [
            { h: 0, s: 0, v: 0 },
            { h: 0, s: 0, v: 0 },
            { h: 0, s: 0, v: 0 },
          ],
    },
  };
}

/** The live selection moved: the library's pin must belong to the live set, and the status follows. */
function reselect(s: FakeState): Selection {
  const set = s.library.sets.find((x) => x.id === s.library.activeSet);
  const pin = s.library.activePalette;
  if (pin !== null && !set?.palettes.includes(pin)) s.library.activePalette = null;
  s.status.selection = selectionOf(s.library);
  return structuredClone(s.status.selection);
}

/** Rust's `assign_ids`: an id the stored library lacks is the editor's handle for a new entry and becomes max+1 per kind. */
export function assignIds(stored: Library, sent: Library): Library {
  const assign = <T>(known: number[], items: T[], id: (t: T) => number) => {
    let next = Math.max(0, ...known) + 1;
    const m = new Map<number, number>();
    for (const t of items) if (!known.includes(id(t))) m.set(id(t), next++);
    return m;
  };
  const map: IdMap = {
    sets: assign(
      stored.sets.map((x) => x.id),
      sent.sets,
      (x) => x.id,
    ),
    palettes: assign(
      stored.palettes.map((x) => x[0]),
      sent.palettes,
      (x) => x[0],
    ),
    sequences: assign(
      stored.sequences.map((x) => x[0]),
      sent.sequences,
      (x) => x[0],
    ),
  };
  return remapLibrary(sent, map);
}

/** Rust's `save_library`: the live selection is the stored one (the popover moves it), made valid again. */
function saveLibrary(stored: Library, sent: Library): Library {
  const lib = { ...sent, activeSet: stored.activeSet, activePalette: stored.activePalette };
  const first = lib.sets[0];
  if (!lib.sets.some((x) => x.id === lib.activeSet) && first) lib.activeSet = first.id;
  const pin = lib.activePalette;
  if (pin !== null && !lib.sets.find((x) => x.id === lib.activeSet)?.palettes.includes(pin))
    lib.activePalette = null;
  return assignIds(stored, lib);
}

/** Rust's `DetectorConfig::default`, pinned by the behaviour fixture. */
const DETECTOR_DEFAULTS: DetectorConfig = {
  sensitivity: 5,
  calmKickDb: 16,
  calmHighDb: 12,
  riserDb: 5,
};

const detectorOf = (v: Settings): DetectorConfig => ({
  sensitivity: v.sensitivity,
  calmKickDb: v.calmKickDb,
  calmHighDb: v.calmHighDb,
  riserDb: v.riserDb,
});

/** Rust's `switch_input` (without its 16-input cap, which no fixture case reaches). */
function saveSettings(stored: Settings, sent: Settings): Settings {
  const map = { ...stored.detectorByInput };
  if (sent.audioInput === stored.audioInput) return { ...sent, detectorByInput: map };
  map[stored.audioInput ?? ""] = detectorOf(stored);
  const key = sent.audioInput ?? "";
  const back = map[key] ?? DETECTOR_DEFAULTS;
  const rest = Object.fromEntries(Object.entries(map).filter(([k]) => k !== key));
  return { ...sent, ...back, detectorByInput: rest };
}

const wrap = (n: number, len: number) => ((n % len) + len) % len;

/** Sequence of a moment's flavour for the canned previews and patterns. */
const cannedSequence = (name: string, moment: MomentName) =>
  gen(name, moment, 2, (s, h) =>
    moment === "buildUp"
      ? h % 2 === 0
        ? "white"
        : "off"
      : s === Math.floor(h / 2) % 8
        ? "principal"
        : "off",
  );

const table: { [K in keyof Commands]: Handler<K> } = {
  get_status: (_, s) => s.status,
  popover_visible: none,
  get_settings: (_, s) => s.settings,
  get_library: (_, s) => s.library,
  save_library: ({ library }, s) => (s.library = saveLibrary(s.library, library)),
  select_set: ({ delta }, s) => {
    const at = Math.max(
      0,
      s.library.sets.findIndex((x) => x.id === s.library.activeSet),
    );
    const next = s.library.sets[wrap(at + delta, s.library.sets.length)];
    if (next) s.library.activeSet = next.id;
    return reselect(s);
  },
  select_palette: ({ delta }, s) => {
    // Auto sits at both ends of the wrap: Auto, p1 .. pn, Auto.
    const set = s.library.sets.find((x) => x.id === s.library.activeSet);
    const ring = [null, ...(set?.palettes ?? [])];
    const at = Math.max(0, ring.indexOf(s.library.activePalette));
    s.library.activePalette = ring[wrap(at + delta, ring.length)] ?? null;
    return reselect(s);
  },
  set_live_set: ({ id }, s) => {
    if (!s.library.sets.some((x) => x.id === id)) throw "No such set.";
    s.library.activeSet = id;
    return reselect(s);
  },
  pattern_sequence: ({ pattern }) => {
    const moment = (Object.keys(PATTERNS) as MomentName[]).find((m) =>
      PATTERNS[m].some(([p]) => p === pattern),
    );
    return cannedSequence(pattern, moment ?? "rhythm");
  },
  patch_settings: ({ patch }, s) =>
    (s.settings = saveSettings(s.settings, { ...s.settings, ...patch })),
  list_midi_sources: (_, s) => s.midiSources,
  list_audio_inputs: (_, s) => s.audioInputs,
  ui_command: ({ cmd }, s) => {
    if (cmd.kind === "lights") [s.status.lightsOn, s.settings.lightsOn] = [cmd.on, cmd.on];
    else if (cmd.kind === "force") [s.status.moment, s.status.auto] = [cmd.moment, false];
    else s.status.auto = true;
  },
  quit: none,
  editor_flushed: none,
  open_editor: none,
  wizard_start: none,
  wizard_choose: none,
  wizard_retry: none,
  wizard_state: (_, s) => s.wizard,
  wizard_cancel: none,
  strip_identify: none,
  identify_segment: none,
  wizard_save: none,
  set_wired_segments: ({ n }, s) => {
    const pieces = s.library.shape.pieces;
    pieces.length = Math.min(pieces.length, n);
    while (pieces.length < n) {
      // Approximation of Rust's with_wired (only the piece geometry; the sequences are resized exactly below): continues the row after the last piece, but with rounded directions, no upper clamp and no range error.
      const last: Piece = pieces.at(-1) ?? { x: 0, y: 0, angle: 0, len: 1 };
      const rad = (last.angle * Math.PI) / 180;
      const step = Math.max(1, last.len);
      pieces.push({
        ...last,
        x: Math.max(0, last.x + Math.round(Math.cos(rad)) * step),
        y: Math.max(0, last.y + Math.round(Math.sin(rad)) * step),
      });
    }
    // Rust's `resize_segments` (via `save_into`): every step has exactly n roles, padded with "off".
    for (const [, seq] of s.library.sequences)
      for (const st of seq.steps) {
        st.roles.length = Math.min(st.roles.length, n);
        while (st.roles.length < n) st.roles.push("off");
      }
    return s.library;
  },
  message_counts: ({ sequence }) => sequence.steps.map(() => 1),
  preview_generated: ({ moment }) => cannedSequence("Generated", moment),
  preview_palette: none,
  preview_sequence: none,
  calibrate_latency: none,
  detection_watch: none,
  set_detection_thresholds: ({ thresholds }, s) => (s.settings = { ...s.settings, ...thresholds }),
};

export const COMMAND_NAMES = Object.keys(table) as (keyof Commands)[];

/** A fresh, independent in-memory backend; `seed` fields replace the defaults (all deep-copied). */
export function createFakeBackend(seed: Partial<FakeState> = {}): FakeBackend {
  const state: FakeState = structuredClone({
    settings: defaultSettings(),
    library: defaultLibrary(),
    status: defaultStatus(),
    wizard: defaultWizard(),
    midiSources: defaultMidiSources(),
    audioInputs: defaultAudioInputs(),
    ...seed,
  });
  const overrides: { [K in keyof Commands]?: Handler<K> } = {};
  const log = new Map<string, unknown[]>();
  const listeners = new Map<string, Set<(p: never) => void>>();
  const performed: ("close" | "exit")[] = [];
  // The flush round trip: Rust's `editor_flush.rs`. No listener = no editor window = the action is immediate.
  let answer: (() => void) | null = null;
  let round: Promise<void> | null = null;
  // One held action, as in Rust: a quit upgrades a held close, and it is performed once.
  let held: "close" | "exit" | null = null;
  const flushRound = (after: "close" | "exit"): Promise<void> => {
    if (round) {
      if (after === "exit") held = "exit";
      return round;
    }
    if (!listeners.get("editor-flush")?.size) {
      performed.push(after);
      return Promise.resolve();
    }
    held = after;
    round = new Promise<void>((done) => {
      answer = done;
      emit("editor-flush", null);
    }).then(() => {
      if (held) performed.push(held);
      round = null;
      answer = null;
      held = null;
    });
    return round;
  };
  const own: { [K in keyof Commands]?: Handler<K> } = {
    quit: () => flushRound("exit"),
    editor_flushed: () => answer?.(),
  };
  const emit: FakeBackend["emit"] = (event, payload) => {
    for (const cb of [...(listeners.get(event) ?? [])]) cb(structuredClone(payload) as never);
  };

  return {
    marker: FAKE_MARKER,
    state,
    async invoke(cmd, args) {
      if (!Object.hasOwn(table, cmd)) return Promise.reject(`unknown command: ${String(cmd)}`);
      // The User Code is a secret: it is never stored, so no test output or snapshot can show it.
      const kept = cmd === "wizard_start" ? { userCode: "" } : structuredClone(args);
      log.set(cmd, [...(log.get(cmd) ?? []), kept]);
      const handler: Handler<typeof cmd> = overrides[cmd] ?? own[cmd] ?? table[cmd];
      // The handler gets its own copy: a caller mutating `args` later must not reach `state`.
      return structuredClone(await handler(structuredClone(args), state));
    },
    listen(event, cb) {
      const set = listeners.get(event) ?? new Set();
      listeners.set(event, set);
      set.add(cb);
      return Promise.resolve(() => void set.delete(cb));
    },
    resizeWindow: () => Promise.resolve(),
    performed,
    requestClose: () => flushRound("close"),
    calls: (cmd) => (log.get(cmd) ?? []) as never,
    on(cmd, handler) {
      // The one cast: TS cannot correlate a generic K across the mapped type when writing.
      (overrides as Record<string, unknown>)[cmd] = handler;
    },
    emit,
  };
}

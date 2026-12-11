import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import type {
  DetectorEvent,
  Library,
  MomentName,
  Palette,
  PatternName,
  Section,
  Selection,
  SeqRef,
  Sequence,
  Settings,
  Status,
  Thresholds,
  UiCommand,
  WizardState,
} from "./wire";

type NoArgs = Record<string, never>;
/** `void` result; spelled through a generic because the lint rule rejects a bare `void` here. */
type Unit = Awaited<Promise<void>>;

/** One row per Rust command (`src-tauri/build.rs` COMMANDS); keys are the camelCase argument names. */
export interface Commands {
  get_status: { args: NoArgs; result: Status };
  popover_visible: { args: { visible: boolean }; result: Unit };
  get_settings: { args: NoArgs; result: Settings };
  get_library: { args: NoArgs; result: Library };
  save_library: { args: { library: Library }; result: Library };
  select_set: { args: { delta: -1 | 1 }; result: Selection };
  select_palette: { args: { delta: -1 | 1 }; result: Selection };
  set_live_set: { args: { id: number }; result: Selection };
  pattern_sequence: { args: { pattern: PatternName }; result: Sequence };
  patch_settings: { args: { patch: Partial<Settings> }; result: Settings };
  list_midi_sources: { args: NoArgs; result: string[] };
  list_audio_inputs: { args: NoArgs; result: string[] };
  ui_command: { args: { cmd: UiCommand }; result: Unit };
  quit: { args: NoArgs; result: Unit };
  open_editor: { args: { section: Section }; result: Unit };
  wizard_start: { args: { userCode: string }; result: Unit };
  wizard_choose: { args: { deviceId: string }; result: Unit };
  wizard_retry: { args: NoArgs; result: Unit };
  wizard_state: { args: NoArgs; result: WizardState };
  wizard_cancel: { args: NoArgs; result: Unit };
  strip_identify: { args: { segment: number }; result: Unit };
  identify_segment: { args: { segment: number }; result: Unit };
  wizard_save: { args: { wired: number }; result: Unit };
  set_wired_segments: { args: { n: number }; result: Library };
  message_counts: { args: { sequence: Sequence; paletteId: number }; result: number[] };
  preview_generated: { args: { moment: MomentName }; result: Sequence };
  preview_palette: { args: { on: boolean; palette: Palette; sequence: number }; result: Unit };
  preview_sequence: {
    args: { on: boolean; palette: Palette; sequence: SeqRef; moment: MomentName };
    result: Unit;
  };
  calibrate_latency: { args: { on: boolean }; result: Unit };
  detection_watch: { args: { on: boolean }; result: Unit };
  set_detection_thresholds: { args: { thresholds: Thresholds }; result: Settings };
}

/** Event name to payload. */
export interface Events {
  status: Status;
  detector: DetectorEvent;
  "midi-sources": string[];
  "editor-section": Section;
  wizard: WizardState;
}

export interface Backend {
  invoke<K extends keyof Commands>(
    cmd: K,
    args: Commands[K]["args"],
  ): Promise<Commands[K]["result"]>;
  listen<E extends keyof Events>(event: E, cb: (payload: Events[E]) => void): Promise<() => void>;
  resizeWindow(height: number): Promise<void>;
  /** The window is asked to close; it closes once `cb` settles (a rejection does not keep it open). */
  onCloseRequested(cb: () => Promise<void>): Promise<() => void>;
}

const CLOSE_FLUSH_MS = 2000;

/** Resolves when `work` settles (success or failure) or after `ms`, whichever comes first. */
export function settleWithin(work: Promise<unknown>, ms: number): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const limit = new Promise<void>((r) => (timer = setTimeout(r, ms)));
  return Promise.race([
    work.then(
      () => {},
      () => {},
    ),
    limit,
  ]).finally(() => clearTimeout(timer));
}

/** Mutable on purpose: the dev mocks and tests `Object.assign` a fake over it. Facades look it up per call. */
export const backend: Backend = {
  invoke: (cmd, args) => invoke(cmd, args),
  listen: (event, cb) => listen<Events[typeof event]>(event, (e) => cb(e.payload)),
  resizeWindow: (height) => getCurrentWindow().setSize(new LogicalSize(340, height)),
  // Tauri destroys the window after this handler unless it calls preventDefault(); a save that never settles must not keep it open.
  onCloseRequested: (cb) =>
    getCurrentWindow().onCloseRequested(() => settleWithin(cb(), CLOSE_FLUSH_MS)),
};

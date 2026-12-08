import { fromCells } from "../editor/sequences/cells";
import type {
  Hsv,
  Library,
  MomentName,
  Role,
  Sequence,
  Settings,
  Status,
  WizardState,
} from "../wire";

// Seed data of the fake backend. TEMPORARY DUPLICATION: library and settings are copied from
// editor/mock.ts, which keeps its own copy until the mock-migration task deletes it.

const hsv = (h: number, s = 1000, v = 1000): Hsv => ({ h, s, v });
const SEGS = 8;

/** A sequence of `bars` bars from a (segment, half-beat) -> role rule. */
export function gen(
  name: string,
  moment: MomentName,
  bars: number,
  role: (s: number, h: number) => Role,
): Sequence {
  const cols = Array.from({ length: bars * 8 }, (_, h) =>
    Array.from({ length: SEGS }, (_, s) => role(s, h)),
  );
  return { name, moment, fade: true, steps: fromCells(cols) };
}

const strobe = (_: number, h: number): Role => (h % 2 === 0 ? "white" : "off");

export const defaultLibrary = (): Library => ({
  schemaVersion: 3,
  shape: {
    pieces: [
      ...[0, 1, 2, 3].map((i) => ({ x: i * 2, y: 3, angle: 0, len: 2 })),
      { x: 8, y: 3, angle: 270, len: 2 },
      { x: 8, y: 1, angle: 0, len: 2 },
      { x: 10, y: 1, angle: 0, len: 2 },
      { x: 12, y: 1, angle: 0, len: 2 },
    ],
  },
  palettes: [
    [1, { name: "Ocean", principal: hsv(190), contraste: hsv(320, 900), suave: hsv(190, 300) }],
    [2, { name: "Laser", principal: hsv(125), contraste: hsv(325), suave: hsv(160, 600) }],
    [3, { name: "UV", principal: hsv(257), contraste: hsv(177), suave: hsv(282, 500) }],
    [4, { name: "Deep sea", principal: hsv(197), contraste: hsv(157), suave: hsv(182, 400) }],
    [5, { name: "Ember", principal: hsv(28), contraste: hsv(53), suave: hsv(43, 500) }],
    [
      6,
      { name: "Green", principal: hsv(130, 1000, 550), contraste: hsv(130), suave: hsv(130, 450) },
    ],
    [
      7,
      {
        name: "Lavender",
        principal: hsv(270, 550),
        contraste: hsv(220, 450),
        suave: hsv(220, 250),
      },
    ],
    [
      8,
      { name: "Sorbet", principal: hsv(45, 650), contraste: hsv(350, 650), suave: hsv(350, 300) },
    ],
    [
      9,
      {
        name: "Peach and mint",
        principal: hsv(20, 550),
        contraste: hsv(150, 550),
        suave: hsv(40, 250),
      },
    ],
  ],
  sequences: [
    [
      1,
      gen("Pulse", "rhythm", 2, (s, h) => (s % 2 === Math.floor(h / 2) % 2 ? "principal" : "off")),
    ],
    [
      2,
      gen("Chase", "rhythm", 2, (s, h) => (s === Math.floor(h / 2) % SEGS ? "contraste" : "off")),
    ],
    [3, gen("Strobe", "rhythm", 1, strobe)],
    [4, gen("Breathe", "calm", 2, (s, h) => (h < 8 ? "suave" : s % 2 ? "off" : "suave"))],
    [5, gen("Glow", "calm", 1, (s) => (s % 3 === 0 ? "suave" : "off"))],
    [6, gen("Riser", "buildUp", 2, (s, h) => (s <= h / 2 ? "principal" : "off"))],
    [7, gen("Sparkle", "buildUp", 1, (s, h) => ((s * 3 + h) % 5 === 0 ? "white" : "off"))],
  ],
  sets: [
    {
      id: 1,
      name: "Warm-up",
      rhythm: {
        sequences: [{ id: 1 }, { id: 2 }, { pattern: "crossPairs" }],
        order: "inOrder",
        interval: { bars: 8 },
      },
      calm: { sequences: [{ id: 4 }, "generated"], order: "random", interval: "oncePerBreak" },
      buildup: { sequences: [{ id: 6 }, { id: 7 }], order: "inOrder", interval: { bars: 2 } },
      palettes: [1, 2, 3, 4],
      paletteOrder: "inOrder",
      paletteChange: "atDrop",
    },
    {
      id: 2,
      name: "Peak time",
      rhythm: { sequences: [{ id: 3 }, "generated"], order: "random", interval: { bars: 4 } },
      calm: { sequences: [{ id: 5 }], order: "inOrder", interval: { bars: 8 } },
      buildup: { sequences: ["generated"], order: "fixed", interval: { bars: 1 } },
      palettes: [1, 2],
      paletteOrder: "random",
      paletteChange: { bars: 8 },
    },
  ],
  activeSet: 1,
  activePalette: null,
});

export const defaultSettings = (): Settings => ({
  midiSource: null,
  audioInput: null,
  phraseBars: 8,
  sensitivity: 5,
  brightnessPct: 100,
  leadMs: 120,
  lightsOn: true,
  calmKickDb: 15,
  calmHighDb: 12,
  riserDb: 6,
  helpTooltips: true,
  showInDock: "editor",
  detectorByInput: {},
});

/** Neutral: no strip, not playing. The selection matches `defaultLibrary` (set 1, Auto, its first palette). */
export const defaultStatus = (): Status => ({
  strip: { kind: "notConfigured" },
  bpm: null,
  playing: false,
  beatInBar: null,
  barInPhrase: null,
  phraseBars: 8,
  moment: "calm",
  auto: true,
  predicted: false,
  lightsOn: true,
  midi: { source: null, ok: true },
  audio: { ok: true },
  selection: {
    set: "Warm-up",
    setId: 1,
    paletteAuto: true,
    palette: { name: "Ocean", colours: [hsv(190), hsv(320, 900), hsv(190, 300)] },
  },
  clip: null,
});

export const defaultWizard = (): WizardState => ({ kind: "idle" });
export const defaultMidiSources = (): string[] => ["Fake clock", "Fake IAC Bus"];
export const defaultAudioInputs = (): string[] => ["Fake microphone", "Fake interface"];

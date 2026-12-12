import { backend } from "../ipc";
import { createFakeBackend, type FakeBackend } from "../fake/backend";
import { defaultStatus, gen } from "../fake/defaults";
import { PATTERNS as PATTERN_LISTS, type DetectorEvent, type MomentName, type Role } from "../wire";

/** Dev-only (`npm run dev`, open `editor.html?mock`); the marker lets the build check prove it is gone from dist. */
export const MOCK_MARKER = "__DEEBOO_EDITOR_MOCK_HARNESS__";

const SHAPES: Record<"snake" | "drift" | "strobe", (s: number, h: number) => Role> = {
  snake: (s, h) => (s === Math.floor(h / 2) % 8 ? "principal" : "off"),
  drift: (s, h) => (s === Math.floor(h / 4) % 8 ? "suave" : "off"),
  strobe: (_, h) => (h % 2 === 0 ? "white" : "off"),
};
const shapeOf = (m: MomentName) =>
  SHAPES[m === "calm" ? "drift" : m === "buildUp" ? "strobe" : "snake"];

/** Fake detector beat on a 64-beat loop: Rhythm, a break (Calm), a riser (Build-up), then the drop. */
function detectorBeat(b: number): DetectorEvent {
  const p = ((b % 64) + 64) % 64;
  const wob = (k: number) => Math.sin(b * 1.7 + k) * 1.5;
  const calm = p >= 24 && p < 40;
  const rise = p >= 40 && p < 56;
  const kickRefDb = -20;
  const subRefDb = -26;
  const highRefDb = -30;
  return {
    kickDb: kickRefDb + wob(0) - (calm ? 28 : rise ? 6 : 0),
    subDb: subRefDb + wob(1) - (calm ? 24 : rise ? 4 : 0),
    highDb: highRefDb + wob(2) - (calm ? 16 : 0) + (rise ? (p - 40) * 0.8 : 0),
    kickRefDb,
    subRefDb,
    highRefDb,
    moment: calm ? "calm" : rise ? "buildUp" : "rhythm",
    cause: p === 24 ? "quiet" : p === 40 ? "riser" : p === 56 ? "kickDrop" : null,
    progress: {
      // Always mid-climb in the mock: the start sits 3 dB under the reference, the bar mean 4 dB above it.
      highBarDb: highRefDb - 3 + (rise ? (p - 40) * 0.8 : 4),
      riserBars: rise ? Math.min(4, Math.floor((p - 40) / 4) + 1) : 0,
      riserNeedBars: 4,
      riserRiseDb: rise ? (p - 40) * 0.8 : 4,
      riserNeedDb: 6,
      riserNearRef: true,
      approachCalmBars: calm ? Math.floor((p - 24) / 4) : 0,
      approachNeedBars: 4,
      approachAboveDb: 0,
      approachNeedAboveDb: 2,
      approachRiseDb: 0,
      approachNeedRiseDb: 2,
    },
  };
}

export function installMock(): FakeBackend {
  console.info(MOCK_MARKER);
  const noClock = new URLSearchParams(location.search).has("noclock");
  const fake = createFakeBackend({
    midiSources: ["Mock clock", "IAC Driver Bus 1"],
    audioInputs: ["MacBook Microphone", "Mock interface"],
    status: {
      ...defaultStatus(),
      strip: {
        kind: "connected",
        name: "dj lights",
        segments: 8,
        reported: 10,
        ip: "192.168.1.42",
      },
      bpm: noClock ? null : 122,
      playing: !noClock,
      beatInBar: 1,
      barInPhrase: 1,
      phraseBars: 8,
      moment: "rhythm",
      auto: true,
      predicted: false,
      lightsOn: true,
      midi: { source: "Mock clock", ok: true },
      audio: { ok: true, device: "MacBook Pro Microphone", levelDb: -18 },
      clip: null,
    },
  });
  // Late subscribers get the last 8 bars so the timeline is not empty while it fills.
  const listen = fake.listen;
  let beat = 0;
  fake.listen = async (event, cb) => {
    const off = await listen(event, cb);
    if (event === "detector" && !noClock)
      for (let b = beat - 31; b <= beat; b++) fake.emit("detector", detectorBeat(b));
    return off;
  };
  Object.assign(backend, fake);

  // One step of "Strobe" costs two messages, to show the warning.
  fake.on("message_counts", ({ sequence: s }) =>
    s.steps.map((_, i) => (s.name === "Strobe" && i === 1 ? 2 : 1)),
  );
  fake.on("preview_generated", ({ moment }) => gen("Generated", moment, 2, shapeOf(moment)));
  fake.on("pattern_sequence", ({ pattern }) => {
    const m = (Object.keys(PATTERN_LISTS) as MomentName[]).find((k) =>
      PATTERN_LISTS[k].some(([n]) => n === pattern),
    );
    const label = PATTERN_LISTS[m ?? "rhythm"].find(([n]) => n === pattern)?.[1] ?? pattern;
    return gen(label, m ?? "rhythm", 2, shapeOf(m ?? "rhythm"));
  });

  // A source that starts after the app: it appears on its own, with no refresh.
  setTimeout(() => {
    fake.state.midiSources.push("Late Source");
    fake.emit("midi-sources", fake.state.midiSources);
  }, 4000);
  setInterval(() => {
    beat += 1;
    const { status, library } = fake.state;
    if (status.strip.kind === "connected") status.strip.segments = library.shape.pieces.length;
    status.beatInBar = (beat % 4) + 1;
    status.barInPhrase = (Math.floor(beat / 4) % 8) + 1;
    const n = library.sets.find((x) => x.id === library.activeSet)?.rhythm.sequences.length ?? 1;
    status.clip = {
      moment: "rhythm",
      index: Math.floor(beat / 8) % n,
      elapsed: (beat * 2) % 16,
      total: 16,
    };
    fake.emit("status", status);
    if (!noClock) fake.emit("detector", detectorBeat(beat));
  }, 500);
  return fake;
}

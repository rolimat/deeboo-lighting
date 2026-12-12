import { backend } from "./ipc";
import { createFakeBackend, type FakeBackend } from "./fake/backend";
import { defaultLibrary, defaultSettings } from "./fake/defaults";
import type { Hsv, MomentName, Selection } from "./wire";

/** Dev-only (`npm run dev`, open `index.html?mock`); the marker lets the build check prove it is gone from dist. */
export const MOCK_MARKER = "__DEEBOO_POPOVER_MOCK_HARNESS__";

const hsv = (h: number, s = 1000, v = 1000): Hsv => ({ h, s, v });
const PALETTES = [
  { name: "Neon", principal: hsv(300), contraste: hsv(180), suave: hsv(260, 600, 700) },
  { name: "Sunset", principal: hsv(20), contraste: hsv(340), suave: hsv(45, 700, 800) },
  { name: "Ice", principal: hsv(200), contraste: hsv(0, 0), suave: hsv(220, 500, 600) },
];
const colours = (p: (typeof PALETTES)[number]): Selection["palette"] => ({
  name: p.name,
  colours: [p.principal, p.contraste, p.suave],
});
const nth = (i: number) => colours(PALETTES[i % PALETTES.length] as (typeof PALETTES)[number]);
const SETS = ["Club night", "Warm-up", "After hours"];

/** The default library cut down to the popover's three sets and three palettes. */
function seedLibrary() {
  const lib = defaultLibrary();
  const [base] = lib.sets;
  if (!base) throw new Error("default library has no set");
  lib.palettes = PALETTES.map((p, i) => [i + 1, p]);
  lib.sets = SETS.map((name, i) => ({ ...base, id: i + 1, name, palettes: [1, 2, 3] }));
  lib.activeSet = 1;
  return lib;
}

export function installMock(): FakeBackend {
  console.info(MOCK_MARKER);
  const flags = new URLSearchParams(location.search);
  const noClock = flags.has("noclock");
  const fake = createFakeBackend({
    library: seedLibrary(),
    settings: { ...defaultSettings(), brightnessPct: 80, leadMs: 0 },
    status: {
      strip: flags.has("nostrip")
        ? { kind: "notConfigured" }
        : flags.has("striplost")
          ? { kind: "error" }
          : { kind: "connected", name: "dj lights", segments: 8, reported: 8 },
      bpm: noClock ? null : 122,
      playing: !noClock,
      beatInBar: noClock ? null : 1,
      barInPhrase: noClock ? null : 1,
      phraseBars: 8,
      moment: "rhythm",
      auto: true,
      predicted: false,
      lightsOn: true,
      midi: { source: null, ok: true },
      audio: flags.has("audiofail")
        ? { ok: false, failed: true }
        : { ok: !noClock, device: "Loopback", levelDb: -24 },
      selection: { set: SETS[0] ?? "", setId: 1, paletteAuto: true, palette: nth(0) },
      clip: null,
    },
  });
  Object.assign(backend, fake);

  // The fake forces a moment but keeps it on "Auto"; the popover goes back to Rhythm, and every change is pushed.
  fake.on("ui_command", ({ cmd }, s) => {
    if (cmd.kind === "lights") [s.status.lightsOn, s.settings.lightsOn] = [cmd.on, cmd.on];
    else
      [s.status.moment, s.status.auto] = [
        cmd.kind === "force" ? cmd.moment : ("rhythm" as MomentName),
        cmd.kind !== "force",
      ];
    fake.emit("status", s.status);
  });
  let tick = 0;
  setInterval(() => {
    tick++;
    const { status } = fake.state;
    if (!noClock) {
      status.beatInBar = (tick % 4) + 1;
      status.barInPhrase = (Math.floor(tick / 4) % 8) + 1;
    }
    // Under Auto the palette in force rotates every 8 bars.
    if (status.selection.paletteAuto) status.selection.palette = nth(Math.floor(tick / 32));
    fake.emit("status", status);
  }, 492);
  return fake;
}

import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act } from "preact/test-utils";
import { render } from "preact";
import type { Settings, Status } from "../../api";
import { api } from "../api";
import { defaultSettings, defaultStatus } from "../../fake/defaults";
import { settle, useFake } from "../../fake/vitest";
import { SetupTab } from "./SetupTab";

const settings = (over: Partial<Settings> = {}): Settings => ({ ...defaultSettings(), ...over });
const status = (over: Partial<Status> = {}): Status => ({
  ...defaultStatus(),
  strip: { kind: "notFound" },
  bpm: 122,
  playing: true,
  beatInBar: 1,
  barInPhrase: 1,
  moment: "rhythm",
  midi: { source: "Clock A", ok: true },
  audio: { ok: true, device: "Mic B", levelDb: -20 },
  ...over,
});

const h = useFake(api, () => ({ midiSources: ["Clock A"], audioInputs: ["Mic B"] }));

let root: HTMLElement;
const mount = async (st: Status = status(), s: Settings = settings()) => {
  h.fake.state.status = st;
  h.fake.state.settings = s;
  await act(async () => {
    render(<SetupTab beforeQuit={() => Promise.resolve()} />, root);
    await new Promise((r) => setTimeout(r));
  });
  await settle();
};
const q = <T extends HTMLElement>(sel: string) => {
  const el = root.querySelector<T>(sel);
  if (!el) throw new Error(`missing ${sel}`);
  return el;
};
const click = (el: HTMLElement) => act(async () => void el.click());
const saved = () => h.fake.calls("patch_settings").at(-1)?.patch;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});
afterEach(async () => {
  await act(async () => render(null, root));
  root.remove();
});

it("midi_list_updates_on_sources_event", async () => {
  await mount();
  const names = () => [...q("select[aria-label='MIDI input']").querySelectorAll("option")];
  expect(names().map((o) => o.textContent)).toEqual([
    "Virtual port (Deeboo Lighting In)",
    "Clock A",
  ]);
  await act(async () => h.fake.emit("midi-sources", ["Clock A", "Late Source"]));
  expect(names().map((o) => o.textContent)).toContain("Late Source");
  expect(api.listMidiSources).toHaveBeenCalledTimes(1); // no polling
  expect(root.textContent).toContain("● Receiving · 122.0 BPM");
  q<HTMLSelectElement>("select[aria-label='MIDI input']").value = "Late Source";
  await act(
    async () =>
      void q("select[aria-label='MIDI input']").dispatchEvent(
        new Event("change", { bubbles: true }),
      ),
  );
  expect(saved()?.midiSource).toBe("Late Source");
});

it("a_failed_capture_is_named_in_setup", async () => {
  await mount();
  await act(async () => h.fake.emit("status", status({ audio: { ok: false, failed: true } })));
  expect(root.textContent).toContain("Capture failed");
});

it("audio_level_and_permission_status", async () => {
  await mount();
  expect(q("[role=meter]").getAttribute("aria-valuenow")).toBe("-20");
  expect(root.textContent).toContain("Level OK");
  expect(root.textContent).toContain("Microphone access: allowed");
  await act(async () => h.fake.emit("status", status({ audio: { ok: false } })));
  expect(root.querySelector("[role=meter]")).toBeNull();
  expect(root.textContent).toContain("System Settings");
  expect(root.textContent).toContain("Privacy & Security");
  expect(root.textContent).not.toContain("Microphone access: allowed");
  expect(root.querySelector("a, [aria-label='Open System Settings']")).toBeNull();
});

it("lead_input_carries_its_help_text", async () => {
  await mount();
  expect(q("input[aria-label='Send early by (ms)']").getAttribute("data-help")).toBe(
    "How much earlier the app sends light, in milliseconds; values below about one MIDI clock tick (20 ms at fast tempos, 50 ms or more at slow ones) all behave the same.",
  );
});

it("latency_stepper_10ms_within_range", async () => {
  await mount();
  await click(q("button[aria-label='Send earlier by 10 ms more']"));
  expect(saved()?.leadMs).toBe(110);
  await click(q("button[aria-label='Send 10 ms later']"));
  await click(q("button[aria-label='Send 10 ms later']"));
  expect(saved()?.leadMs).toBe(90);
  const input = q<HTMLInputElement>("input[aria-label='Send early by (ms)']");
  input.value = "9999";
  await act(async () => void input.dispatchEvent(new Event("change", { bubbles: true })));
  await settle();
  expect(saved()?.leadMs).toBe(500);
  expect(q<HTMLButtonElement>("button[aria-label='Send earlier by 10 ms more']").disabled).toBe(
    true,
  );
  input.value = "abc";
  await act(async () => void input.dispatchEvent(new Event("change", { bubbles: true })));
  await settle();
  expect(saved()?.leadMs).toBe(500);
  expect(input.value).toBe("500");
});

const connected = { kind: "connected", name: "Strip", segments: 4, reported: 4 } as const;

it("calibrate_toggles_and_stops_on_leave", async () => {
  await mount(status({ strip: connected }));
  expect(root.textContent).not.toContain("the strip flashes");
  await click(q("button[aria-label='Calibrate']"));
  expect(api.calibrateLatency).toHaveBeenLastCalledWith(true);
  expect(root.textContent).toContain(
    "the strip flashes on every beat while the clock plays. Use − / + until the flash lands on the kick you hear. 10 ms per click.",
  );
  vi.mocked(api.calibrateLatency).mockClear();
  await act(async () => void window.dispatchEvent(new Event("blur")));
  expect(api.calibrateLatency).not.toHaveBeenCalled(); // looking at the strip or the DJ app keeps it on
  await act(async () => render(null, root));
  expect(api.calibrateLatency).toHaveBeenCalledWith(false);
});

it("calibrate_without_a_clock_says_it_flashes_at_120", async () => {
  await mount(status({ strip: connected, playing: false, bpm: null }));
  const btn = q<HTMLButtonElement>("button[aria-label='Calibrate']");
  expect(btn.disabled).toBe(false);
  await click(btn);
  expect(api.calibrateLatency).toHaveBeenLastCalledWith(true);
  expect(root.textContent).toContain("flashes at 120 BPM until a MIDI clock plays");
  await act(async () => h.fake.emit("status", status({ strip: connected })));
  expect(api.calibrateLatency).toHaveBeenLastCalledWith(true); // a clock arriving keeps it on
});

it("calibrate_explains_what_is_missing", async () => {
  await mount(status({ strip: { kind: "notFound" } }));
  expect(q<HTMLButtonElement>("button[aria-label='Calibrate']").disabled).toBe(true);
  expect(root.textContent).toContain("Connect the strip first.");
  await act(async () => h.fake.emit("status", status({ strip: connected, lightsOn: false })));
  expect(q<HTMLButtonElement>("button[aria-label='Calibrate']").disabled).toBe(true);
  expect(root.textContent).toContain("Turn the lights on to calibrate.");
});

it("calibrate_stops_when_the_lights_go_off", async () => {
  await mount(status({ strip: connected }));
  await click(q("button[aria-label='Calibrate']"));
  await act(async () => h.fake.emit("status", status({ strip: connected, lightsOn: false })));
  expect(api.calibrateLatency).toHaveBeenLastCalledWith(false);
});

it("phrase_bars_4_8_16", async () => {
  await mount();
  const radios = [...root.querySelectorAll<HTMLElement>("[role=radio]")];
  expect(radios.map((r) => r.textContent)).toEqual(["4", "8", "16"]);
  expect(radios.map((r) => r.getAttribute("aria-checked"))).toEqual(["false", "true", "false"]);
  await click(radios[2] as HTMLElement);
  expect(saved()?.phraseBars).toBe(16);
});

it("show_in_dock_offers_editor_or_always_and_saves", async () => {
  await mount();
  const sel = q<HTMLSelectElement>("select[aria-label='Show in Dock']");
  expect([...sel.options].map((o) => o.textContent)).toEqual([
    "While the editor is open",
    "Always",
  ]);
  expect(sel.value).toBe("editor");
  sel.value = "always";
  await act(async () => void sel.dispatchEvent(new Event("change", { bubbles: true })));
  expect(saved()?.showInDock).toBe("always");
});

it("moment_changes_slider_saves_sensitivity", async () => {
  await mount();
  const r = q<HTMLInputElement>("input[aria-label='Moment changes']");
  r.value = "4";
  await act(async () => void r.dispatchEvent(new Event("input", { bubbles: true })));
  expect(saved()?.sensitivity).toBe(9);
});

it("picking_another_input_shows_that_inputs_sensitivity", async () => {
  // Like the backend: another input brings its own stored detector values.
  const detector = { sensitivity: 9, calmKickDb: 14, calmHighDb: 10, riserDb: 6 };
  await mount(status(), settings({ detectorByInput: { "Mic B": detector } }));
  const sel = q<HTMLSelectElement>("select[aria-label='Audio input']");
  sel.value = "Mic B";
  await act(async () => void sel.dispatchEvent(new Event("change", { bubbles: true })));
  await settle();
  expect(q<HTMLInputElement>("input[aria-label='Moment changes']").value).toBe("4");
});

it("quit_button_calls_quit", async () => {
  await mount();
  await click(q("button[aria-label='Quit Deeboo Lighting']"));
  expect(api.quit).toHaveBeenCalledTimes(1);
});

it("copy_never_names_midi_sync", async () => {
  await mount();
  await settle();
  const all =
    (root.textContent ?? "") +
    [...root.querySelectorAll("[data-help]")].map((e) => e.getAttribute("data-help")).join();
  expect(all).not.toMatch(/midi sync/i);
  for (const t of [
    "Where the tempo comes from. Deeboo Lighting listens; it never sends.",
    "What the detector listens to. Only levels per beat are measured; nothing is recorded.",
    "The strip reacts a bit late over Wi-Fi. The app sends this much earlier so light lands on the beat.",
    'How many bars count as one phrase. The counter "phrase: bar x of N" uses it.',
    "Any MIDI clock works. The last input used is remembered; new sources appear on their own, and if the source goes away it reconnects when it comes back.",
  ])
    expect(root.textContent).toContain(t);
});

it("a_settings_change_does_not_revert_a_midi_source_picked_meanwhile", async () => {
  await mount();
  // The engine picked the clock source by itself after the tab opened.
  h.fake.state.settings = settings({ midiSource: "Clock A", brightnessPct: 40 });
  await click(q("button[aria-label='Send earlier by 10 ms more']"));
  expect(saved()).toEqual({ leadMs: 110 });
  expect(h.fake.state.settings.midiSource).toBe("Clock A");
  expect(h.fake.state.settings.brightnessPct).toBe(40);
});

it("virtual_port_is_saved_as_an_explicit_choice", async () => {
  await mount();
  q<HTMLSelectElement>("select[aria-label='MIDI input']").value = "Deeboo Lighting In";
  await act(
    async () =>
      void q("select[aria-label='MIDI input']").dispatchEvent(
        new Event("change", { bubbles: true }),
      ),
  );
  expect(saved()?.midiSource).toBe("Deeboo Lighting In");
});

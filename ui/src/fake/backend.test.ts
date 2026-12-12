import { describe, expect, it } from "vitest";
import type { Library, Settings, Status } from "../wire";
import { COMMAND_NAMES, createFakeBackend, FAKE_MARKER } from "./backend";
import fixture from "./behaviour-fixture.json";

describe("fake backend", () => {
  it("an_unknown_command_rejects", async () => {
    await expect(createFakeBackend().invoke("nope" as never, {} as never)).rejects.toMatch(/nope/);
  });

  it("a_saved_setting_is_what_the_next_read_returns", async () => {
    const f = createFakeBackend();
    expect((await f.invoke("patch_settings", { patch: { brightnessPct: 42 } })).brightnessPct).toBe(
      42,
    );
    expect((await f.invoke("get_settings", {})).brightnessPct).toBe(42);
  });

  it("emit_reaches_listeners_until_they_unsubscribe", async () => {
    const f = createFakeBackend();
    const seen: string[][] = [];
    const off = await f.listen("midi-sources", (l) => seen.push(l));
    f.emit("midi-sources", ["a"]);
    off();
    f.emit("midi-sources", ["b"]);
    expect(seen).toEqual([["a"]]);
  });

  it("select_palette_cycles_auto_then_each_palette_of_the_live_set", async () => {
    const f = createFakeBackend();
    const seen: (string | null)[] = [];
    for (let i = 0; i < 6; i++) {
      const sel = await f.invoke("select_palette", { delta: 1 });
      seen.push(sel.paletteAuto ? null : sel.palette.name);
    }
    // Set 1 holds Ocean, Laser, UV, Deep sea; Auto sits at both ends of the wrap.
    expect(seen).toEqual(["Ocean", "Laser", "UV", "Deep sea", null, "Ocean"]);
    expect(f.state.status.selection.palette.name).toBe("Ocean");
    expect(f.state.library.activePalette).toBe(1);
    const back = await f.invoke("select_palette", { delta: -1 });
    expect(back.paletteAuto).toBe(true);
  });

  it("select_set_and_set_live_set_move_the_selection", async () => {
    const f = createFakeBackend();
    expect((await f.invoke("select_set", { delta: 1 })).set).toBe("Peak time");
    expect((await f.invoke("select_set", { delta: 1 })).setId).toBe(1);
    const sel = await f.invoke("set_live_set", { id: 2 });
    expect(sel.set).toBe("Peak time");
    expect(f.state.status.selection).toEqual(sel);
    expect(f.state.library.activeSet).toBe(2);
  });

  it("set_live_set_rejects_an_unknown_set", async () => {
    const f = createFakeBackend();
    const before = f.state.library.activeSet;
    await expect(f.invoke("set_live_set", { id: 999 })).rejects.toBe("No such set.");
    expect(f.state.library.activeSet).toBe(before);
  });

  it("ui_command_lights_off_shows_in_status", async () => {
    const f = createFakeBackend();
    await f.invoke("ui_command", { cmd: { kind: "lights", on: false } });
    expect(f.state.status.lightsOn).toBe(false);
    expect((await f.invoke("get_settings", {})).lightsOn).toBe(false);
    await f.invoke("ui_command", { cmd: { kind: "force", moment: "buildUp" } });
    expect(f.state.status).toMatchObject({ moment: "buildUp", auto: false });
    await f.invoke("ui_command", { cmd: { kind: "auto" } });
    expect(f.state.status.auto).toBe(true);
  });

  it("set_detection_thresholds_merges_into_the_settings", async () => {
    const f = createFakeBackend();
    const out = await f.invoke("set_detection_thresholds", {
      thresholds: { calmKickDb: 1, calmHighDb: 2, riserDb: 3 },
    });
    expect(out).toMatchObject({ calmKickDb: 1, calmHighDb: 2, riserDb: 3, phraseBars: 8 });
    expect(f.state.settings).toEqual(out);
  });

  it("set_wired_segments_resizes_the_shape", async () => {
    const f = createFakeBackend();
    const before = f.state.library.shape.pieces.map((p) => ({ ...p }));
    const small = await f.invoke("set_wired_segments", { n: 5 });
    expect(small.shape.pieces).toEqual(before.slice(0, 5));
    const big = await f.invoke("set_wired_segments", { n: 7 });
    expect(big.shape.pieces).toHaveLength(7);
    expect(big.shape.pieces.slice(0, 5)).toEqual(before.slice(0, 5));
    expect(f.state.library).toEqual(big);
  });

  it("set_wired_segments_resizes_every_steps_roles", async () => {
    const f = createFakeBackend();
    for (const n of [3, 12]) {
      const lib = await f.invoke("set_wired_segments", { n });
      const steps = lib.sequences.flatMap(([, s]) => s.steps);
      expect(steps.length).toBeGreaterThan(0);
      for (const st of steps) expect(st.roles).toHaveLength(n);
    }
    const last = (await f.invoke("set_wired_segments", { n: 12 })).sequences[0]?.[1].steps[0];
    expect(last?.roles.slice(3)).toEqual(Array(9).fill("off"));
  });

  it("the_call_log_never_holds_the_user_code", async () => {
    const f = createFakeBackend();
    await f.invoke("wizard_start", { userCode: "ABC123" });
    expect(JSON.stringify(f.calls("wizard_start"))).not.toContain("ABC123");
    expect(f.calls("wizard_start")).toHaveLength(1);
  });

  it("two_fakes_do_not_share_state", async () => {
    const a = createFakeBackend();
    const b = createFakeBackend();
    a.state.settings.phraseBars = 16;
    await a.invoke("set_wired_segments", { n: 2 });
    expect(b.state.settings.phraseBars).toBe(8);
    expect(b.state.library.shape.pieces).toHaveLength(8);
    expect(createFakeBackend().state.settings.phraseBars).toBe(8);
  });

  it("a_seed_is_copied_not_shared", () => {
    const status: Status = createFakeBackend().state.status;
    const f = createFakeBackend({ status });
    f.state.status.bpm = 99;
    expect(status.bpm).toBeNull();
  });

  it("on_replaces_one_handler_and_a_throwing_handler_rejects", async () => {
    const f = createFakeBackend();
    f.on("list_midi_sources", () => ["x"]);
    expect(await f.invoke("list_midi_sources", {})).toEqual(["x"]);
    expect(await createFakeBackend().invoke("list_midi_sources", {})).not.toEqual(["x"]);
    f.on("get_settings", () => {
      throw "No settings.";
    });
    await expect(f.invoke("get_settings", {})).rejects.toBe("No settings.");
    expect(await f.invoke("get_library", {})).toEqual(f.state.library);
  });

  it("calls_lists_the_arguments_oldest_first", async () => {
    const f = createFakeBackend();
    await f.invoke("select_set", { delta: 1 });
    await f.invoke("select_set", { delta: -1 });
    expect(f.calls("select_set")).toEqual([{ delta: 1 }, { delta: -1 }]);
    expect(f.calls("quit")).toEqual([]);
  });

  it("the_marker_and_command_names_are_exposed", async () => {
    const f = createFakeBackend();
    expect(f.marker).toBe(FAKE_MARKER);
    expect(COMMAND_NAMES).toContain("get_status");
    await expect(f.resizeWindow(100)).resolves.toBeUndefined();
  });

  it("mutating_a_sent_object_afterwards_does_not_change_the_fake", async () => {
    const f = createFakeBackend();
    const patch = { brightnessPct: 42 };
    await f.invoke("patch_settings", { patch });
    patch.brightnessPct = 1;
    expect((await f.invoke("get_settings", {})).brightnessPct).toBe(42);
    const library = structuredClone(f.state.library);
    await f.invoke("save_library", { library });
    await f.invoke("set_wired_segments", { n: 2 });
    expect(library.shape.pieces).toHaveLength(8);
  });

  it("quit_and_close_with_no_editor_listening_happen_at_once", async () => {
    const f = createFakeBackend();
    await f.invoke("quit", {});
    await f.requestClose();
    expect(f.performed).toEqual(["exit", "close"]);
  });

  it("quit_waits_for_the_editors_answer_like_the_rust_round_trip", async () => {
    const f = createFakeBackend();
    const asked: unknown[] = [];
    await f.listen("editor-flush", (p) => asked.push(p));
    let done = false;
    const q = f.invoke("quit", {}).then(() => (done = true));
    await Promise.resolve();
    expect(asked).toEqual([null]);
    expect(done).toBe(false);
    expect(f.performed).toEqual([]);
    await f.invoke("editor_flushed", {});
    await q;
    expect(f.performed).toEqual(["exit"]);
  });

  it("a_close_during_a_pending_round_trip_asks_the_editor_only_once", async () => {
    const f = createFakeBackend();
    const asked: unknown[] = [];
    await f.listen("editor-flush", (p) => asked.push(p));
    const both = Promise.all([f.requestClose(), f.invoke("quit", {})]);
    await f.invoke("editor_flushed", {});
    await both;
    expect(asked).toHaveLength(1);
    // Like Rust: the quit upgrades the held close, and one action runs.
    expect(f.performed).toEqual(["exit"]);
  });

  it("emit_delivers_a_copy_of_the_payload", async () => {
    const f = createFakeBackend();
    const got: string[][] = [];
    await f.listen("midi-sources", (l) => got.push(l));
    const sent = ["a"];
    f.emit("midi-sources", sent);
    expect(got[0]).not.toBe(sent);
  });
});

// behaviour-fixture.json is written by Rust (wire.rs) from the real commands; the fake must agree.
describe("fake backend behaves like the Rust commands", () => {
  for (const c of fixture.saveLibrary)
    it(`save_library_${c.name}`, async () => {
      const f = createFakeBackend({ library: c.stored as unknown as Library });
      expect(await f.invoke("save_library", { library: c.sent as unknown as Library })).toEqual(
        c.saved,
      );
    });

  for (const c of fixture.patchSettings)
    it(`patch_settings_${c.name}`, async () => {
      const f = createFakeBackend({ settings: c.stored as unknown as Settings });
      expect(await f.invoke("patch_settings", { patch: c.patch as Partial<Settings> })).toEqual(
        c.saved,
      );
      expect(await f.invoke("get_settings", {})).toEqual(c.saved);
    });
});

import { afterEach, expect, it, vi } from "vitest";
import { act } from "preact/test-utils";
import { options, render } from "preact";
import { api, type Library, type Section } from "./api";
import { App } from "./App";
import { defaultStatus } from "../fake/defaults";
import { settle, useFake } from "../fake/vitest";

const h = useFake(api);

const strip = (s: ReturnType<typeof defaultStatus>["strip"]) => {
  h.fake.state.status = { ...defaultStatus(), strip: s };
};

let roots: HTMLElement[] = [];
async function mount(root: HTMLElement) {
  roots.push(root);
  await act(async () => {
    render(<App />, root);
    await new Promise((r) => setTimeout(r));
  });
  await settle();
}

// Registered after useFake's, so it runs first: no late call from a leftover App reaches the next fake.
afterEach(async () => {
  await act(async () => roots.forEach((r) => render(null, r)));
  roots = [];
  history.replaceState(null, "", "/");
});

it("renders_strip_tab_by_default", async () => {
  strip({
    kind: "connected",
    name: "dj lights",
    segments: 10,
    reported: 10,
  });
  const root = document.createElement("div");
  await mount(root);
  const tab = root.querySelector("[role=tab][aria-selected=true]");
  expect(tab?.textContent).toBe("Strip");
  expect(root.querySelector("section")?.textContent).toContain("dj lights");
  expect(root.querySelector("section")?.textContent).toContain("Connected");
});

it("shows_not_connected_when_no_strip", async () => {
  const root = document.createElement("div");
  await mount(root);
  expect(root.querySelector("section")?.textContent).toContain("not connected");
});

it("strip_tab_stays_on_the_strip_after_a_wired_count_change", async () => {
  strip({
    kind: "connected",
    name: "dj lights",
    segments: 4,
    reported: 6,
  });
  const root = document.createElement("div");
  await mount(root);
  // The strip reconnects after the change: any status read now says "connecting".
  strip({ kind: "connecting" });
  const more = root.querySelector<HTMLButtonElement>("[aria-label='More segments']");
  await act(async () => {
    more?.click();
    await new Promise((r) => setTimeout(r, 50));
  });
  expect(api.setWiredSegments).toHaveBeenCalledWith(5);
  const text = root.querySelector("section")?.textContent ?? "";
  expect(text).toContain("dj lights");
  expect(text).not.toContain("Smart Life");
});

it("a_configured_strip_that_is_connecting_does_not_show_the_pairing_form", async () => {
  strip({ kind: "connecting" });
  const root = document.createElement("div");
  await mount(root);
  const text = root.querySelector("section")?.textContent ?? "";
  expect(root.querySelector("[aria-label='User Code']")).toBeNull();
  expect(text).toContain("Connecting to the strip");
});

it("a_status_push_updates_the_strip_tab_without_switching_tabs", async () => {
  strip({ kind: "connecting" });
  const root = document.createElement("div");
  await mount(root);
  const status = {
    ...defaultStatus(),
    strip: { kind: "connected" as const, name: "dj lights", segments: 4, reported: 6 },
  };
  await act(async () => h.fake.emit("status", status));
  const text = root.querySelector("section")?.textContent ?? "";
  expect(text).toContain("dj lights");
  expect(text).toContain("Connected");
  expect(root.querySelector("[aria-label='User Code']")).toBeNull();
});

const connectedStatus = (segments = 4) => ({
  ...defaultStatus(),
  strip: { kind: "connected" as const, name: "dj lights", segments, reported: 6 },
});

it("a_connecting_push_keeps_the_strip_tab_mounted", async () => {
  strip({ kind: "connected", name: "dj lights", segments: 4, reported: 6 });
  const root = document.createElement("div");
  await mount(root);
  await act(async () =>
    root.querySelector<HTMLButtonElement>("[aria-label='Fewer segments']")?.click(),
  );
  expect(root.textContent).toContain("Reduce to 3 segments?");
  await act(async () =>
    h.fake.emit("status", { ...defaultStatus(), strip: { kind: "connecting" } }),
  );
  expect(root.textContent).toContain("Reduce to 3 segments?"); // same StripTab, state kept
  expect(root.textContent).toContain("Connecting to the strip");
  await act(async () => h.fake.emit("status", connectedStatus()));
  expect(root.textContent).toContain("Reduce to 3 segments?");
  expect(root.textContent).not.toContain("Connecting to the strip");
});

it("an_unchanged_status_push_does_not_rerender_the_app", async () => {
  strip({ kind: "connected", name: "dj lights", segments: 4, reported: 6 });
  const root = document.createElement("div");
  await mount(root);
  let renders = 0;
  const prev = options.diffed;
  options.diffed = (v) => {
    if (v.type === App) renders++;
    prev?.(v);
  };
  try {
    await act(async () => h.fake.emit("status", { ...connectedStatus(), bpm: 120 }));
    await act(async () => h.fake.emit("status", { ...connectedStatus(), bpm: 121 }));
  } finally {
    options.diffed = prev;
  }
  expect(renders).toBe(0);
});

it("a_stale_get_status_reply_does_not_overwrite_a_newer_push", async () => {
  strip({ kind: "connected", name: "dj lights", segments: 4, reported: 6 });
  const root = document.createElement("div");
  await mount(root);
  let reply!: (s: ReturnType<typeof defaultStatus>) => void;
  h.fake.on("get_status", () => new Promise((r) => (reply = r)));
  const tab = [...root.querySelectorAll("[role=tab]")].find((b) => b.textContent === "Sequences");
  await act(async () => (tab as HTMLElement).click());
  const strip_ = [...root.querySelectorAll("[role=tab]")].find((b) => b.textContent === "Strip");
  await act(async () => (strip_ as HTMLElement).click());
  await act(async () => h.fake.emit("status", connectedStatus(9)));
  await act(async () => reply(connectedStatus(4))); // the older answer arrives last
  expect(root.textContent).toContain("9");
  expect(root.querySelector("[aria-label='Fewer segments']")).not.toBeNull();
  await act(async () =>
    root.querySelector<HTMLButtonElement>("[aria-label='Fewer segments']")?.click(),
  );
  expect(root.textContent).toContain("Reduce to 8 segments?");
});

it("connecting_offers_a_way_to_re_pair", async () => {
  strip({ kind: "connecting" });
  const root = document.createElement("div");
  await mount(root);
  const b = [...root.querySelectorAll("button")].find((x) => x.textContent === "Reconnect…");
  await act(async () => b?.click());
  expect(root.querySelector("[aria-label='User Code']")).not.toBeNull();
});

it("switches_to_sequences", async () => {
  const root = document.createElement("div");
  await mount(root);
  const tab = [...root.querySelectorAll("[role=tab]")].find((b) => b.textContent === "Sequences");
  await act(async () => (tab as HTMLElement).click());
  expect(root.querySelector("section")?.getAttribute("aria-label")).toBe("Sequences");
  expect(tab?.getAttribute("aria-selected")).toBe("true");
});

it("opens_on_the_section_in_the_url", async () => {
  history.replaceState(null, "", "/?section=palettes");
  const root = document.createElement("div");
  await mount(root);
  expect(root.querySelector("section")?.getAttribute("aria-label")).toBe("Palettes");
});

it("switches_tab_when_the_open_editor_is_told_a_section", async () => {
  const root = document.createElement("div");
  await mount(root);
  await act(async () => h.fake.emit("editor-section", "setup"));
  expect(root.querySelector("section")?.getAttribute("aria-label")).toBe("Setup");
  // a bad value coming over IPC, outside the wire type
  const nonsense: string = "nonsense";
  await act(async () => h.fake.emit("editor-section", nonsense as Section));
  expect(root.querySelector("section")?.getAttribute("aria-label")).toBe("Setup");
});

it("wizard_shows_its_own_state_not_runtime_not_connected", async () => {
  const root = document.createElement("div");
  await mount(root);
  expect(root.querySelector("section")?.textContent).toContain("not connected");
  const device = {
    id: "a",
    name: "dj lights",
    product: "P",
    online: true,
    supported: true,
    reason: null,
  };
  await act(async () => h.fake.emit("wizard", { kind: "listening", device, sinceUs: 1 }));
  const text = root.querySelector("section")?.textContent ?? "";
  expect(text).toContain("Connected to dj lights — waiting for paint data");
  expect(text).not.toContain("not connected");
  await act(async () => h.fake.emit("wizard", { kind: "identify", device, segments: 10 }));
  expect(root.querySelector("section")?.textContent).toContain("Connected to dj lights");
  expect(root.querySelector("section")?.textContent).not.toContain("not connected");
});

it("setup_tab_undo_hint_does_not_mention_reset", async () => {
  history.replaceState(null, "", "/?section=setup");
  const root = document.createElement("div");
  await mount(root);
  const undo = root.querySelector("button[aria-label=Undo]");
  expect(undo?.getAttribute("data-help")).toBe("Settings apply at once.");
});

it("a_sequence_opened_from_sets_follows_its_renumbered_id", async () => {
  const color = { h: 0, s: 1000, v: 1000 };
  const ms = (sequences: Library["sets"][number]["rhythm"]["sequences"]) => ({
    sequences,
    order: "inOrder" as const,
    interval: { bars: 4 },
  });
  const seq = { name: "Fresh", moment: "rhythm", steps: [{ len: "four", roles: ["principal"] }] };
  const set = {
    id: 1,
    name: "Main",
    rhythm: ms([{ id: 1_000_001 }]),
    calm: ms(["generated"]),
    buildup: ms(["generated"]),
    palettes: [1],
    paletteOrder: "inOrder",
    paletteChange: "atDrop",
  };
  const lib = {
    schemaVersion: 3,
    shape: { pieces: [{ x: 0, y: 0, angle: 0, len: 1 }] },
    palettes: [[1, { name: "P", principal: color, contraste: color, suave: color }]],
    sequences: [[1_000_001, seq]],
    sets: [set],
    activeSet: 1,
    activePalette: null,
  } as unknown as Library;
  vi.mocked(api.getLibrary).mockResolvedValue(lib);
  h.fake.state.library = { ...lib, sequences: [] }; // what Rust stored: the sequence is still unsaved
  history.replaceState(null, "", "/?section=sets");
  const root = document.createElement("div");
  document.body.append(root);
  await mount(root);
  const click = (el?: Element) => act(async () => void (el as HTMLElement).click());
  await act(
    async () =>
      void root
        .querySelector("[data-clip='rhythm-0']")
        ?.dispatchEvent(new Event("dblclick", { bubbles: true })),
  );
  const goto = (name: string) =>
    click([...root.querySelectorAll("[role=tab]")].find((b) => b.textContent === name));
  await goto("Sets");
  const newSet = [...root.querySelectorAll("nav button")].find((b) =>
    b.textContent?.includes("New set"),
  );
  await click(newSet); // the save renumbers 1_000_001 to 1
  await act(async () => void (await new Promise((r) => setTimeout(r, 600))));
  await goto("Sequences");
  expect(root.querySelector<HTMLInputElement>("input#seq-name")?.value).toBe("Fresh");
});

it("a_library_edit_after_a_re_pair_keeps_the_new_segment_count", async () => {
  const piece = { x: 0, y: 0, angle: 0, len: 1 };
  const ms = {
    sequences: ["generated"],
    order: "inOrder" as const,
    interval: { bars: 4 },
  };
  const set = {
    id: 1,
    name: "Main",
    rhythm: ms,
    calm: ms,
    buildup: ms,
    palettes: [],
    paletteOrder: "inOrder",
    paletteChange: "atDrop",
  };
  const lib = (n: number) =>
    ({
      schemaVersion: 3,
      shape: { pieces: Array.from({ length: n }, () => piece) },
      palettes: [],
      sequences: [],
      sets: [set],
      activeSet: 1,
      activePalette: null,
    }) as unknown as Library;
  h.fake.state.library = lib(1);
  const root = document.createElement("div");
  document.body.append(root);
  await mount(root);
  h.fake.state.library = lib(3); // Rust rebuilt it for the new strip
  const device = { id: "a", name: "dj", product: "P", online: true, supported: true, reason: null };
  await act(async () => h.fake.emit("wizard", { kind: "saved", device, segments: 3 }));
  const click = (el?: Element) => act(async () => void (el as HTMLElement).click());
  await click([...root.querySelectorAll("[role=tab]")].find((b) => b.textContent === "Sets"));
  await click(
    [...root.querySelectorAll("nav button")].find((b) => b.textContent?.includes("New set")),
  );
  await act(async () => void (await new Promise((r) => setTimeout(r, 600))));
  const sent = h.fake.calls("save_library").at(-1)?.library;
  expect(sent?.shape.pieces).toHaveLength(3);
});

it("quit_saves_the_pending_edit_first", async () => {
  const root = document.createElement("div");
  document.body.append(root);
  await mount(root);
  const click = (el?: Element) => act(async () => void (el as HTMLElement).click());
  const tab = (name: string) =>
    click([...root.querySelectorAll("[role=tab]")].find((b) => b.textContent === name));
  await tab("Sets");
  await click(
    [...root.querySelectorAll("nav button")].find((b) => b.textContent?.includes("New set")),
  );
  await tab("Setup");
  await settle();
  // The save is held open: Rust (the fake) must not exit until it lands.
  let release: () => void = () => {};
  h.fake.on("save_library", ({ library }) => new Promise((r) => (release = () => r(library))));
  expect(api.saveLibrary).not.toHaveBeenCalled();
  await click(root.querySelector("button[aria-label='Quit Deeboo Lighting']") ?? undefined);
  await settle();
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
  expect(api.quit).toHaveBeenCalledTimes(1);
  expect(h.fake.performed).toEqual([]);
  await act(async () => release());
  await settle();
  expect(h.fake.performed).toEqual(["exit"]);
});

it("closing_the_window_with_nothing_pending_still_answers", async () => {
  const root = document.createElement("div");
  document.body.append(root);
  await mount(root);
  await act(async () => void (await h.fake.requestClose()));
  expect(h.fake.calls("editor_flushed")).toHaveLength(1);
  expect(h.fake.performed).toEqual(["close"]);
});

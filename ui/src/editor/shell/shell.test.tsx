import { afterEach, expect, it, vi } from "vitest";
import { act } from "preact/test-utils";
import { render } from "preact";

import { api, type Status } from "../api";
import { defaultStatus } from "../../fake/defaults";
import { settle, useFake } from "../../fake/vitest";
import { TopBar } from "./TopBar";
import { HelpProvider } from "./Help";

const h = useFake(api);
const save = { state: "saved" as const };

let roots: HTMLElement[] = [];
async function mount(ui: preact.ComponentChild) {
  const root = document.createElement("div");
  roots.push(root);
  document.body.append(root);
  await act(async () => {
    render(<HelpProvider>{ui}</HelpProvider>, root);
    await new Promise((r) => setTimeout(r));
  });
  await settle();
  return root;
}
// Registered after useFake's, so it runs first: no late call from a leftover component reaches the next fake.
afterEach(async () => {
  await act(async () => roots.forEach((r) => render(null, r)));
  roots = [];
  document.body.innerHTML = "";
});

const bar = (extra: Partial<Parameters<typeof TopBar>[0]> = {}) => (
  <TopBar
    tab="sets"
    onTab={() => {}}
    canUndo
    canRedo={false}
    onUndo={() => {}}
    onRedo={() => {}}
    save={save}
    {...extra}
  />
);

it("tabs_in_order", async () => {
  const root = await mount(bar());
  const tabs = [...root.querySelectorAll("[role=tab]")];
  expect(tabs.map((t) => t.textContent)).toEqual([
    "Sets",
    "Sequences",
    "Palettes",
    "Strip",
    "Detection",
    "Setup",
  ]);
  expect(tabs[0]?.getAttribute("aria-selected")).toBe("true");
  expect(tabs[0]?.querySelector("svg")).not.toBeNull();
});

it("help_toggle_persists", async () => {
  const root = await mount(bar());
  const help = root.querySelector<HTMLElement>("[aria-label='Help']");
  expect(help?.getAttribute("aria-pressed")).toBe("true");
  await act(async () => help?.click());
  expect(api.patchSettings).toHaveBeenCalledWith({ helpTooltips: false });
  expect(help?.getAttribute("aria-pressed")).toBe("false");
});

it("help_toggle_does_not_revert_a_midi_source_picked_meanwhile", async () => {
  const root = await mount(bar());
  h.fake.state.settings.midiSource = "IAC";
  await act(async () => root.querySelector<HTMLElement>("[aria-label='Help']")?.click());
  await settle();
  expect(h.fake.state.settings.midiSource).toBe("IAC");
  expect(h.fake.state.settings.helpTooltips).toBe(false);
});

it("delete_asks_for_confirmation", async () => {
  const onDelete = vi.fn();
  const root = await mount(bar({ onDelete, deleteLabel: "Strobe" }));
  await act(async () => root.querySelector<HTMLElement>("[aria-label='Delete']")?.click());
  expect(onDelete).not.toHaveBeenCalled();
  expect(root.querySelector("[role=dialog]")?.textContent).toContain(
    'Delete "Strobe"? You can undo this with ⌘Z.',
  );
  await act(async () =>
    [...root.querySelectorAll("button")].find((b) => b.textContent === "Cancel")?.click(),
  );
  expect(onDelete).not.toHaveBeenCalled();
  await act(async () => root.querySelector<HTMLElement>("[aria-label='Delete']")?.click());
  await act(async () =>
    [...root.querySelectorAll("button")].find((b) => b.textContent === "Delete")?.click(),
  );
  expect(onDelete).toHaveBeenCalledTimes(1);
  expect(root.querySelector("[role=dialog]")).toBeNull();
});

it("duplicate_and_delete_hidden_without_handlers", async () => {
  const root = await mount(bar());
  expect(root.querySelector("[aria-label='Delete']")).toBeNull();
  expect(root.querySelector("[aria-label='Duplicate']")).toBeNull();
});

it("save_error_is_shown_in_red", async () => {
  const root = await mount(bar({ save: { state: "error", reason: "bad palette" } }));
  const el = root.querySelector("[role=status]");
  expect(el?.textContent).toBe("Not saved — bad palette");
  expect(el?.className).toContain("text-red");
});

/** Delivers a status the way Rust does: pushed over the `status` event, after the mount's own read. */
const push = (s: Status) => act(async () => h.fake.emit("status", s));

it("a_pushed_status_beats_a_late_first_read", async () => {
  let resolveRead: (s: Status) => void = () => {};
  h.fake.on("get_status", () => new Promise<Status>((r) => (resolveRead = r)));
  const root = await mount(bar());
  await push({
    ...defaultStatus(),
    bpm: 122,
    playing: true,
    beatInBar: 2,
    barInPhrase: 3,
    moment: "rhythm",
  });
  await act(async () => resolveRead(defaultStatus())); // the stale read: no clock
  await settle(); // let it travel back through the fake
  expect(root.querySelector("[aria-label='Live']")?.textContent).toBe(
    "● 122.0 BPM · beat 2 · phrase: bar 3 of 8 · Rhythm",
  );
});

it("live_readout_formats_status", async () => {
  const root = await mount(bar());
  await push({
    ...defaultStatus(),
    bpm: 122,
    playing: true,
    beatInBar: 2,
    barInPhrase: 3,
    moment: "rhythm",
  });
  expect(root.querySelector("[aria-label='Live']")?.textContent).toBe(
    "● 122.0 BPM · beat 2 · phrase: bar 3 of 8 · Rhythm",
  );
});

it("live_readout_never_truncates_the_moment", async () => {
  const root = await mount(bar());
  await push({
    ...defaultStatus(),
    bpm: 122,
    playing: true,
    beatInBar: 2,
    barInPhrase: 3,
    moment: "calm",
  });
  const live = root.querySelector("[aria-label='Live']");
  const moment = live?.querySelector("[data-moment]");
  expect(moment?.textContent).toBe("Calm");
  expect(moment?.classList.contains("shrink-0")).toBe(true);
  const mid = live?.querySelector("[data-live-text]");
  expect(mid?.classList.contains("truncate")).toBe(true);
  expect(mid?.contains(moment ?? null)).toBe(false);
  expect(mid?.querySelector("[data-beat]")?.className).toContain("max-[1100px]:hidden");
});

it("top_bar_is_a_single_row_of_bordered_icon_buttons", async () => {
  const root = await mount(bar({ onDelete: () => {}, onDuplicate: () => {} }));
  const has = (el: Element | null | undefined, ...cls: string[]) =>
    cls.forEach((c) => expect(el?.classList.contains(c), c).toBe(true));
  for (const name of ["Undo", "Redo", "Duplicate", "Delete", "Help"])
    has(root.querySelector(`[aria-label='${name}']`), "h-7", "w-7", "border", "rounded-lg");
  has(root.querySelector("[aria-label='Delete']"), "text-red", "border-red-dark");
  has(root.querySelector("[aria-label='Help']"), "text-accent", "border-accent");
  has(root.querySelector("[aria-label='Undo']"), "text-dim");
  has(root.querySelector("[role=separator]"), "w-px");
  expect(
    root.querySelector("[role=separator]")?.nextElementSibling?.getAttribute("aria-label"),
  ).toBe("Duplicate");
  has(root.querySelector("[role=status]"), "whitespace-nowrap");
  has(root.querySelector("[aria-label='Live']"), "min-w-0", "bg-card", "rounded-full");
  has(root.querySelector("[role=tab]"), "whitespace-nowrap");
});

it("live_readout_has_a_teal_dot_and_a_bold_moment", async () => {
  const root = await mount(bar());
  await push({
    ...defaultStatus(),
    bpm: 90,
    playing: true,
    beatInBar: 1,
    barInPhrase: 1,
    phraseBars: 4,
    moment: "calm",
  });
  const live = root.querySelector("[aria-label='Live']");
  expect(live?.classList.contains("text-accent")).toBe(false);
  expect(live?.querySelector(".text-accent")?.textContent).toBe("●");
  const moment = live?.querySelector(".font-bold");
  expect(moment?.textContent).toBe("Calm");
  expect(moment?.querySelector("svg")).not.toBeNull();
  expect(live?.textContent).toBe("● 90.0 BPM · beat 1 · phrase: bar 1 of 4 · Calm");
});

it("no_emoji_in_rendered_shell", async () => {
  const root = await mount(bar({ onDelete: () => {}, onDuplicate: () => {} }));
  // ⌘ is the key symbol, ● ○ ✓ — are text glyphs the spec asks for; pictographs are not allowed.
  expect(root.textContent).not.toMatch(/\p{Extended_Pictographic}/u);
});

it("delete_guard_can_answer_before_the_confirmation", async () => {
  const onDelete = vi.fn();
  const root = await mount(bar({ onDelete, deleteLabel: "Neon", deleteGuard: () => true }));
  await act(() => void (root.querySelector("button[aria-label='Delete']") as HTMLElement).click());
  expect(root.querySelector("[role=dialog]")).toBeNull();
  expect(onDelete).not.toHaveBeenCalled();
});

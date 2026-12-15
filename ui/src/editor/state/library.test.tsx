import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act } from "preact/test-utils";
import { render } from "preact";
import { api, type Library } from "../api";
import { useFake } from "../../fake/vitest";
import { answerFlushRequests } from "./flush";
import { useLibrary } from "./library";

const lib0: Library = {
  schemaVersion: 3,
  shape: { pieces: [] },
  palettes: [],
  sequences: [],
  sets: [],
  activeSet: 1,
  activePalette: null,
};
const piece = (x: number) => ({ x, y: 0, angle: 0 as const, len: 1 as const });

const f = useFake(api, () => ({ library: lib0 }));

let h: ReturnType<typeof useLibrary>;
let keys = true;
function Probe() {
  h = useLibrary(keys);
  return null;
}
const tick = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

let roots: HTMLElement[] = [];
let stopAnswering: () => void;
beforeEach(async () => {
  vi.useFakeTimers();
  stopAnswering = answerFlushRequests();
  const root = document.createElement("div");
  roots.push(root);
  await act(async () => render(<Probe />, root));
  await tick(0);
});
afterEach(async () => {
  stopAnswering();
  await act(async () => roots.forEach((r) => render(null, r)));
  roots = [];
  keys = true;
  vi.useRealTimers();
});

const addPiece = (x: number) => () =>
  h.edit((l) => ({ ...l, shape: { pieces: [...l.shape.pieces, piece(x)] } }));

it("edits_debounce_into_one_save", async () => {
  for (const x of [1, 2, 3]) {
    await act(async () => addPiece(x)());
    await tick(100);
  }
  expect(h.save.state).toBe("saving");
  await tick(299);
  expect(api.saveLibrary).not.toHaveBeenCalled();
  await tick(1);
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
  expect(vi.mocked(api.saveLibrary).mock.calls[0]?.[0].shape.pieces).toHaveLength(3);
  expect(h.save.state).toBe("saved");
});

it("drag_gesture_is_one_undo_step", async () => {
  for (const x of [1, 2, 3, 4, 5]) {
    await act(async () =>
      h.edit((l) => ({ ...l, shape: { pieces: [piece(x)] } }), { coalesce: "drag" }),
    );
    await tick(20);
  }
  expect(h.lib?.shape.pieces[0]?.x).toBe(5);
  await act(async () => h.undo());
  expect(h.lib?.shape.pieces).toHaveLength(0);
  expect(h.canUndo).toBe(false);
  expect(h.canRedo).toBe(true);
});

it("undo_never_sends_selection", async () => {
  // The live set changed (play button) while editing: saves answer with the live selection.
  vi.mocked(api.saveLibrary).mockImplementation(async (l) => ({ ...l, activeSet: 5 }));
  await act(async () => addPiece(1)());
  await tick(400);
  await act(async () => addPiece(2)());
  await tick(400);
  await act(async () => h.undo());
  await tick(400);
  const last = vi.mocked(api.saveLibrary).mock.calls.at(-1)?.[0];
  expect(last?.shape.pieces).toHaveLength(1);
  expect(last?.activeSet).toBe(5);
});

it("rejected_save_keeps_state", async () => {
  vi.mocked(api.saveLibrary).mockRejectedValueOnce("sets references an unknown palette");
  await act(async () => addPiece(1)());
  await tick(400);
  expect(h.save).toEqual({ state: "error", reason: "sets references an unknown palette" });
  expect(h.lib?.shape.pieces).toHaveLength(1);
  await act(async () => addPiece(2)());
  await tick(400);
  expect(h.save.state).toBe("saved");
  expect(vi.mocked(api.saveLibrary).mock.calls.at(-1)?.[0].shape.pieces).toHaveLength(2);
});

it("reset_adopts_a_library_and_clears_undo", async () => {
  await act(async () => addPiece(1)());
  expect(h.canUndo).toBe(true);
  await act(async () => h.reset({ ...lib0, shape: { pieces: [piece(7), piece(8)] } }));
  expect(h.lib?.shape.pieces).toHaveLength(2);
  expect(h.canUndo).toBe(false);
  await tick(500);
  expect(api.saveLibrary).not.toHaveBeenCalled();
  expect(h.save.state).toBe("saved");
});

it("undo_after_a_save_resends_saved_ids_not_temporary_ones", async () => {
  const pal = {
    name: "N",
    principal: { h: 0, s: 0, v: 0 },
    contraste: { h: 0, s: 0, v: 0 },
    suave: { h: 0, s: 0, v: 0 },
  };
  f.fake.state.library = { ...lib0, palettes: [[1, pal]] };
  const second = document.createElement("div");
  roots.push(second); // unmounted in afterEach: a leaked hook would keep its key listener
  await act(async () => render(<Probe />, second));
  await tick(0);
  await act(async () => h.edit((l) => ({ ...l, palettes: [...l.palettes, [1_000_001, pal]] })));
  await act(async () => h.edit((l) => ({ ...l, shape: { pieces: [piece(1)] } })));
  await tick(400); // saved: the new palette is now id 2
  await act(async () => h.undo());
  expect(h.lib?.palettes.map(([i]) => i)).toEqual([1, 2]);
  await tick(400);
  expect(
    vi
      .mocked(api.saveLibrary)
      .mock.calls.at(-1)?.[0]
      .palettes.map(([i]) => i),
  ).toEqual([1, 2]);
});

it("a_save_that_loses_an_entry_is_not_adopted", async () => {
  const pal = {
    name: "N",
    principal: { h: 0, s: 0, v: 0 },
    contraste: { h: 0, s: 0, v: 0 },
    suave: { h: 0, s: 0, v: 0 },
  };
  vi.mocked(api.saveLibrary).mockImplementation(async (l) => ({ ...l, palettes: [] }));
  await act(async () => h.edit((l) => ({ ...l, palettes: [[1_000_001, pal]] })));
  await tick(400);
  expect(h.lib?.palettes.map(([i]) => i)).toEqual([1_000_001]); // temp id kept, never swapped away
});

it("pending_edit_is_saved_on_beforeunload", async () => {
  await act(async () => addPiece(1)());
  expect(api.saveLibrary).not.toHaveBeenCalled();
  await act(async () => void window.dispatchEvent(new Event("beforeunload")));
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
});

it("pending_edit_is_saved_on_unmount", async () => {
  const root = document.createElement("div");
  await act(async () => render(<Probe />, root));
  await tick(0);
  await act(async () => addPiece(1)());
  await act(async () => render(null, root));
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
});

it("closing_the_window_saves_the_pending_edit", async () => {
  await act(async () => addPiece(1)());
  expect(api.saveLibrary).not.toHaveBeenCalled();
  await act(async () => void (await f.fake.requestClose()));
  expect(f.fake.calls("save_library")).toHaveLength(1);
  expect(f.fake.calls("save_library")[0]?.library.shape.pieces).toHaveLength(1);
});

it("a_quit_from_the_popover_saves_the_edit_pending_in_the_editor", async () => {
  await act(async () => addPiece(1)());
  expect(api.saveLibrary).not.toHaveBeenCalled();
  await act(async () => void (await f.fake.invoke("quit", {})));
  expect(f.fake.calls("save_library")).toHaveLength(1);
  expect(f.fake.performed).toEqual(["exit"]);
});

it("the_quit_is_held_until_the_save_in_flight_lands", async () => {
  let release: () => void = () => {};
  f.fake.on("save_library", ({ library }) => new Promise((r) => (release = () => r(library))));
  await act(async () => addPiece(1)());
  void f.fake.invoke("quit", {});
  await tick(0);
  expect(f.fake.performed).toEqual([]);
  await act(async () => release());
  await tick(0);
  expect(f.fake.performed).toEqual(["exit"]);
});

it("losing_focus_saves_the_pending_edit", async () => {
  await act(async () => addPiece(1)());
  await act(async () => void window.dispatchEvent(new Event("blur")));
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
});

it("blur_with_nothing_pending_or_after_the_save_sends_nothing", async () => {
  await act(async () => void window.dispatchEvent(new Event("blur")));
  await act(async () => addPiece(1)());
  await tick(400);
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
  await act(async () => void window.dispatchEvent(new Event("blur")));
  await act(async () => void (await f.fake.requestClose()));
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
});

it("a_close_still_resolves_when_the_save_fails", async () => {
  f.fake.on("save_library", () => Promise.reject("disk full"));
  await act(async () => addPiece(1)());
  await act(async () => void (await f.fake.requestClose()));
  expect(h.save.state).toBe("error");
});

it("close_and_blur_listeners_are_removed_on_unmount", async () => {
  await act(async () => roots.forEach((r) => render(null, r)));
  await act(async () => void window.dispatchEvent(new Event("blur")));
  await act(async () => void (await f.fake.requestClose()));
  expect(api.saveLibrary).not.toHaveBeenCalled();
});

it("a_blur_while_a_save_is_in_flight_sends_no_second_save", async () => {
  let release: () => void = () => {};
  f.fake.on("save_library", ({ library }) => new Promise((r) => (release = () => r(library))));
  await act(async () => addPiece(1)());
  await act(async () => void window.dispatchEvent(new Event("blur")));
  await act(async () => void window.dispatchEvent(new Event("blur")));
  expect(api.saveLibrary).toHaveBeenCalledTimes(1);
  await act(async () => release());
});

it("close_waits_for_a_save_already_in_flight", async () => {
  let release: () => void = () => {};
  f.fake.on("save_library", ({ library }) => new Promise((r) => (release = () => r(library))));
  await act(async () => addPiece(1)());
  await tick(400); // the debounced save starts and is held open
  let closed = false;
  void f.fake.requestClose().then(() => (closed = true));
  await tick(0);
  expect(closed).toBe(false);
  await act(async () => release());
  await tick(0);
  expect(closed).toBe(true);
  expect(f.fake.calls("save_library")).toHaveLength(1);
});

it("a_failed_save_is_retried_by_the_next_flush", async () => {
  let fail = true;
  f.fake.on("save_library", ({ library }) =>
    fail ? Promise.reject("disk full") : Promise.resolve(library),
  );
  await act(async () => addPiece(1)());
  await tick(400);
  expect(h.save.state).toBe("error");
  fail = false;
  await act(async () => void (await f.fake.requestClose()));
  expect(f.fake.calls("save_library")).toHaveLength(2);
  expect(f.fake.calls("save_library")[1]?.library.shape.pieces).toHaveLength(1);
  expect(h.save.state).toBe("saved");
});

it("cmd_z_does_nothing_when_the_tab_has_no_undo", async () => {
  await act(async () => addPiece(1)());
  keys = false; // the Setup tab: undo is disabled in the top bar
  await act(async () => render(<Probe />, roots[0] as HTMLElement));
  await act(async () => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "z", metaKey: true }));
  });
  expect(h.lib?.shape.pieces).toHaveLength(1);
  await act(async () => {
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "z", metaKey: true, shiftKey: true }));
  });
  expect(h.canRedo).toBe(false);
});

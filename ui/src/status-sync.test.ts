import { beforeEach, expect, it, vi } from "vitest";

import { api, type Status } from "./api";
import { defaultStatus } from "./fake/defaults";
import { useFake } from "./fake/vitest";
import { syncStatus } from "./status-sync";

const h = useFake(api);
let resolveGet: ((s: Status) => void) | undefined;

const connecting: Status = { ...defaultStatus(), strip: { kind: "connecting" } };
const connected: Status = {
  ...defaultStatus(),
  strip: { kind: "connected", name: "dj lights", segments: 10, reported: 10 },
};

// The initial read stays pending until the test resolves it, to order it against pushes.
beforeEach(() => {
  resolveGet = undefined;
  h.fake.on(
    "get_status",
    () =>
      new Promise<Status>((r) => {
        resolveGet = r;
      }),
  );
});

it("applies_the_initial_status", async () => {
  const update = vi.fn();
  const done = syncStatus(update);
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  resolveGet?.(connecting);
  await done;
  expect(update).toHaveBeenLastCalledWith(connecting);
});

it("applies_pushed_status_changes", async () => {
  const update = vi.fn();
  const done = syncStatus(update);
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  resolveGet?.(connecting);
  await done;
  h.fake.emit("status", connected);
  expect(update).toHaveBeenLastCalledWith(connected);
});

it("a_push_before_the_initial_read_returns_wins", async () => {
  const update = vi.fn();
  const done = syncStatus(update);
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  h.fake.emit("status", connected);
  resolveGet?.(connecting);
  await done;
  expect(update).toHaveBeenLastCalledWith(connected);
});

function setVisibility(state: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
}

it("reports_its_own_visibility_to_the_backend", async () => {
  vi.mocked(api.popoverVisible).mockClear();
  const done = syncStatus(vi.fn());
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  resolveGet?.(connecting);
  await done;
  setVisibility("visible");
  expect(api.popoverVisible).toHaveBeenLastCalledWith(true);
  setVisibility("hidden");
  expect(api.popoverVisible).toHaveBeenLastCalledWith(false);
});

it("focus_and_blur_never_report_visibility", async () => {
  const done = syncStatus(vi.fn());
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  resolveGet?.(connecting);
  await done;
  setVisibility("visible");
  vi.mocked(api.popoverVisible).mockClear();
  // The tray hid the popover on blur; the page may still say "visible" for a moment.
  window.dispatchEvent(new Event("blur"));
  window.dispatchEvent(new Event("focus"));
  expect(api.popoverVisible).not.toHaveBeenCalled();
});

it("rereads_the_status_each_time_it_becomes_visible", async () => {
  const update = vi.fn();
  const done = syncStatus(update);
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  resolveGet?.(connecting);
  await done;
  resolveGet = undefined;
  setVisibility("visible");
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  (resolveGet as ((s: Status) => void) | undefined)?.(connected);
  await vi.waitFor(() => expect(update).toHaveBeenLastCalledWith(connected));
});

it("a_push_during_a_visibility_reread_wins", async () => {
  const update = vi.fn();
  const done = syncStatus(update);
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  resolveGet?.(connecting);
  await done;
  resolveGet = undefined;
  setVisibility("visible");
  await vi.waitFor(() => expect(resolveGet).toBeDefined());
  h.fake.emit("status", connected);
  (resolveGet as ((s: Status) => void) | undefined)?.(connecting);
  await Promise.resolve();
  await Promise.resolve();
  expect(update).toHaveBeenLastCalledWith(connected);
});

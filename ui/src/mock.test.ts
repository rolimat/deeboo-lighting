import { afterEach, expect, it, vi } from "vitest";
import { api } from "./api";
import { backend } from "./ipc";
import { installMock } from "./mock";
import type { Status } from "./wire";

const real = { ...backend };
afterEach(() => {
  // installMock assigns every member of the fake (marker, state, ...): drop what the real backend lacks.
  for (const k of Object.keys(backend)) if (!(k in real)) Reflect.deleteProperty(backend, k);
  Object.assign(backend, real);
  vi.useRealTimers();
  history.replaceState(null, "", "/");
});

it("the_popover_mock_answers_through_the_seam", async () => {
  vi.useFakeTimers();
  history.replaceState(null, "", "/?mock&nostrip");
  installMock();
  const seen: Status[] = [];
  await api.onStatus((s) => seen.push(s));
  const status = await api.getStatus();
  expect(status.strip.kind).toBe("notConfigured");
  expect(status.selection.set).toBe("Club night");
  expect((await api.selectSet(1)).set).toBe("Warm-up");
  expect((await api.getSettings()).brightnessPct).toBe(80);
  vi.advanceTimersByTime(500);
  expect(seen.length).toBe(1);
  expect(seen[0]?.beatInBar).toBe(2);
});

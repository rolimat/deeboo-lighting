import { afterEach, beforeEach, vi, type MockInstance } from "vitest";

import { backend, type Backend } from "../ipc";
import { createFakeBackend, type FakeBackend, type FakeState } from "./backend";

/**
 * Call at the top of a test file, before any other hook. Before each test: a fresh fake behind the seam
 * (only `invoke`, `listen`, `resizeWindow` are replaced) and a pass-through `vi.spyOn` on every function
 * of `api`, so the real facade runs while `vi.mocked(api.x)` overrides and call assertions still work.
 * After each test: the spies are restored and the real backend is back, completely.
 * The only file under `fake/` that may import `vitest`.
 */
export function useFake<A extends object>(
  api: A,
  seed?: () => Partial<FakeState>,
): { readonly fake: FakeBackend } {
  let current: FakeBackend | undefined;
  let spies: MockInstance[] = [];
  let real: Backend | undefined;
  beforeEach(() => {
    const fake = createFakeBackend(seed?.());
    current = fake;
    real = { invoke: backend.invoke, listen: backend.listen, resizeWindow: backend.resizeWindow };
    backend.invoke = fake.invoke.bind(fake);
    backend.listen = fake.listen.bind(fake);
    backend.resizeWindow = fake.resizeWindow.bind(fake);
    const loose = api as Record<string, unknown>;
    spies = Object.keys(loose)
      .filter((k) => typeof loose[k] === "function")
      .map((k) => vi.spyOn(loose as Record<string, () => unknown>, k));
  });
  afterEach(() => {
    spies.forEach((s) => s.mockRestore());
    spies = [];
    if (real) Object.assign(backend, real);
    real = undefined;
    current = undefined;
  });
  return {
    get fake() {
      if (!current) throw new Error("useFake: `fake` is only available inside a test");
      return current;
    },
  };
}

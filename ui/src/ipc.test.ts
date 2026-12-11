import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";
import { api as popoverApi } from "./api";
import { api as editorApi } from "./editor/api";
import { COMMAND_NAMES } from "./fake/backend";
import { backend, settleWithin } from "./ipc";

// Not `new URL(.., import.meta.url)` inline: Vite would rewrite that into an asset import.
const here = import.meta.url;

/** The `allow-*` app permissions of a capability, as snake_case command names. */
function allowed(file: string): string[] {
  const cap = JSON.parse(
    readFileSync(new URL(`../../src-tauri/capabilities/${file}`, here), "utf8"),
  ) as {
    permissions: string[];
  };
  return cap.permissions
    .filter((p) => p.startsWith("allow-") && !p.includes(":"))
    .map((p) => p.slice("allow-".length).replaceAll("-", "_"));
}

/** Calls every member of `api` against a recording backend; returns the command names seen. */
async function commandsCalledBy(api: Record<string, unknown>): Promise<string[]> {
  const seen: string[] = [];
  const real = { ...backend };
  backend.invoke = (cmd) => {
    seen.push(cmd);
    return Promise.resolve(undefined as never);
  };
  backend.listen = () => Promise.resolve(() => {});
  backend.resizeWindow = () => Promise.resolve();
  try {
    const dummy: unknown = {};
    const calls = Object.values(api)
      .filter((f): f is (...a: unknown[]) => unknown => typeof f === "function")
      .map(async (f) => f(dummy, dummy, dummy, dummy));
    await Promise.allSettled(calls);
  } finally {
    Object.assign(backend, real);
  }
  return seen;
}

describe("ipc", () => {
  it("each_facade_calls_only_commands_its_window_is_allowed", async () => {
    for (const [api, cap] of [
      [popoverApi, "popover.json"],
      [editorApi, "editor.json"],
    ] as const) {
      const seen = await commandsCalledBy(api);
      expect(seen.length).toBeGreaterThan(0);
      expect(seen.filter((c) => !allowed(cap).includes(c))).toEqual([]);
    }
  });

  it("only_ipc_imports_tauri", () => {
    const sources = import.meta.glob(["./**/*.{ts,tsx}", "!./**/*.test.{ts,tsx}"], {
      query: "?raw",
      import: "default",
      eager: true,
    });
    const found = Object.entries(sources)
      .filter(([, src]) => String(src).includes("@tauri-apps/api"))
      .map(([path]) => path.replace("./", ""));
    expect(found).toEqual(["ipc.ts"]);
  });

  it("only_the_dev_mocks_import_the_fake", () => {
    const sources = import.meta.glob(["./**/*.{ts,tsx}", "!./**/*.test.{ts,tsx}"], {
      query: "?raw",
      import: "default",
      eager: true,
    });
    const found = Object.entries(sources)
      .filter(([, src]) => /from\s+["'][^"']*\/fake\//.test(String(src)))
      .map(([path]) => path.replace("./", ""))
      .filter((path) => !path.startsWith("fake/"));
    expect(found.sort()).toEqual(["editor/mock.ts", "mock.ts"]);
  });

  it("no_test_file_mocks_an_api_module", () => {
    const sources = import.meta.glob(["./**/*.test.{ts,tsx}", "!./ipc.test.ts"], {
      query: "?raw",
      import: "default",
      eager: true,
    });
    expect(Object.keys(sources).length).toBeGreaterThan(10);
    // vi.mock / vi.doMock of ".../api" or ".../api.ts", any quote, plain or `import(...)` form.
    const mocksApi = /vi\.(?:do)?[mM]ock\(\s*(?:import\()?\s*["'`][^"'`]*\/api(?:\.ts)?["'`]/;
    const found = Object.entries(sources)
      .filter(([, src]) => mocksApi.test(String(src)))
      .map(([path]) => path.replace("./", ""));
    expect(found).toEqual([]);
  });

  it("the_command_table_is_exactly_the_two_capabilities", () => {
    expect([...COMMAND_NAMES].sort()).toEqual(
      [...new Set([...allowed("popover.json"), ...allowed("editor.json")])].sort(),
    );
  });
});

describe("settleWithin", () => {
  it("resolves_when_the_work_settles", async () => {
    vi.useFakeTimers();
    let done = false;
    const p = settleWithin(Promise.resolve(), 2000).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(0);
    expect(done).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
    await p;
    vi.useRealTimers();
  });

  it("resolves_after_the_limit_when_the_work_hangs", async () => {
    vi.useFakeTimers();
    let done = false;
    void settleWithin(new Promise<void>(() => {}), 2000).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(1999);
    expect(done).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(done).toBe(true);
    vi.useRealTimers();
  });

  it("resolves_when_the_work_rejects", async () => {
    vi.useFakeTimers();
    let done = false;
    void settleWithin(Promise.reject(new Error("x")), 2000).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(0);
    expect(done).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
    vi.useRealTimers();
  });
});

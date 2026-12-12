# UI tests (Vitest + jsdom)

- All UI tests run the REAL facade over the shared fake backend: call `const h = useFake(api)` (from `ui/src/fake/vitest.ts`) at the top of the file, before other hooks. Each test gets a fresh fake behind `backend` and a pass-through `vi.spyOn` on every `api` member, so `expect(api.x).toHaveBeenCalledWith(...)` and `vi.mocked(api.x).mockRejectedValue(...)` work. Seed state with `useFake(api, () => ({ settings: {...} }))` or `h.fake.state`; change one command with `h.fake.on("cmd", ...)`; push events with `h.fake.emit("status", s)`; read what was sent with `h.fake.calls("cmd")`. `vi.resetAllMocks()`/`clearAllMocks()` keep the pass-through; `vi.restoreAllMocks()` removes the spies, so do not call it in such files (`useFake` restores after each test).
- No test file mocks an api module: `ipc.test.ts` (`no_test_file_mocks_an_api_module`) fails on `vi.mock("./api")`. The real facade over the fake takes a few more promise hops than a canned mock: after mounting, settle once more before asserting (`settle()` from `ui/src/fake/vitest.ts`).
- Mount into a fresh `<div id="app">` per test and call the returned `update(state)` with a full state object.
- Query by `aria-label` and by class, not by position.
- Errors from a command: `mockRejectedValue("message")`, await, assert the text is visible.
- Clean up listeners between tests (unmount in `afterEach`; `vi.restoreAllMocks()` only there, and never in a `useFake` file that asserts on `api`).
- The editor simulation animates with `requestAnimationFrame`: fake it and step frames by hand.

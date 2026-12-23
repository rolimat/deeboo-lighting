---
name: ui-code
description: Use when editing anything in ui/: TypeScript views, api.ts, styles.css, index.html, or any user-visible text in the popover and editor window.
---

# UI code

Two entry points: the popover (`ui/index.html`, `ui/src/*.ts`, plain TS and CSS) and the editor window
(`ui/editor.html`, `ui/src/editor/`: Preact + Tailwind 4 via `@tailwindcss/vite`, tokens in `editor.css` `@theme`).

## Rules
- TypeScript `strict: true`; no `any`. ESLint, Prettier and `tsc` are gates in `just lint` / `fmt-check`.
- Popover: no framework, plain TS modules and DOM APIs. Editor: Preact (`.tsx`, automatic JSX runtime) is the only framework; no other runtime dependency beyond `@tauri-apps/api` and `preact`. Pin exact versions of preact/tailwind. Plain CSS with custom properties (tokens, same as Deeboo MIDI Sync) in `ui/src/styles.css`; no hard-coded colours or radii outside the token block.
- All text is English. "Smart Life" appears only in the connection flows; never name other third-party software.
- Icon-only buttons need an `aria-label`.
- The UI only talks to Rust through `ui/src/api.ts` (editor: `ui/src/editor/api.ts`); views never import `@tauri-apps/api` directly.
- `ui/src/ipc.ts` is the only file that imports `@tauri-apps/api`; the two `api.ts` facades call `backend` (looked up per call, never captured); a new command gets a row in `Commands`.
- Webview loads only bundled files: strict CSP, no inline scripts or styles, no remote origins. The QR is rendered locally.
- Never show a secret. The key is shown masked; nothing secret enters the DOM, console or state objects.
- The popover may call only `select_set`, `select_palette` (both return the new `Selection`: set name, `paletteAuto`, palette name, its three colours; the palette cycle is Auto, p1 .. pn, Auto over the live set) and `open_editor` besides the status, settings, `ui_command` and `quit` commands (`src-tauri/capabilities/popover.json`); `status.selection` carries the same for rendering.
- Status events arrive only while the popover is visible (max 30 Hz). Write to the DOM only when a value changed (never rewrite text under the pointer; WebKit drops the click).
- The editor window is created on open and destroyed on close. Its simulation animates with `requestAnimationFrame` only while visible; no timers or polling.
- Editor components are tested by mounting with `preact` `render` inside `act` from `preact/test-utils`, with `useFake(api)` (shared fake backend; no test mocks `./api`, `ipc.test.ts` checks) (`await act(async () => { render(<App/>, root); await new Promise(r => setTimeout(r)) })` lets effects settle). The editor opens through the Rust `open_editor` command, has its own capability file (`src-tauri/capabilities/editor.json`) listing exactly its commands, and its window is never pre-declared in `tauri.conf.json`.
- Editor: `useLibrary()` is the one library store and library edits go through its `edit`. Every interactive element carries `{...help(H.key)}`, with its text in `ui/src/editor/help-texts.ts` (`help-coverage.test.tsx` fails without it).
- Before editing the editor shell or a tab, read its section in [references/editor-tabs.md](references/editor-tabs.md): save and flush, undo, ids, drag and drop, previews, thresholds.
- Settings are written only through `api.patchSettings(patch)`: send just the field(s) the control edits, never a whole `Settings` read earlier, and keep the returned `Settings` as the new state.
- Visual review without Tauri: `npm --prefix ui run dev`, open http://localhost:5173/editor.html?mock (`editor/mock.ts` drives the shared fake backend `ui/src/fake/backend.ts` behind `ui/src/ipc.ts`, DEV only; `scripts/check-mock-treeshake.sh` in `just lint` fails if the mock or the fake's marker reaches `ui/dist`).
- Popover visual review: http://localhost:5173/index.html?mock (`src/mock.ts`, a driver of the same shared fake, DEV only; flags `&noclock`, `&nostrip`, `&striplost`, `&audiofail`); the same tree-shake check covers it. Status carries the palette in force (`selection.palette`, also under Auto: Rust `Selection::in_force`). Settings live in the editor's Setup tab; the popover has none. Status dots: Clock is red when `midi.ok` is false (chosen source missing), Audio is red when `audio.failed` (capture could not open or died; it reopens on the next play, Setup and Detection say "Capture failed"), and the Strip dot opens the Strip tab (its help texts say "Strip tab", never Setup).
- Tests are Vitest + jsdom with `useFake(api)` over the shared fake (a test in `ipc.test.ts` forbids `vi.mock` of an api module); see the `writing-tests` skill.
- Menu bar item (`src-tauri/src/tray.rs`, frames from `just tray-frames`): one item, the glyph never blinks. Lights on: green glyph (accent `#2dd4bf`, names `tray-<moment|stopped>[-forced]-on[-lost]`, not a template); lights off: black template glyph. Lost (no clock or strip): red dot, coloured (grey when the lights are off). Template frames are set with `set_icon_templated`, coloured ones with `set_icon` (which clears the template flag on macOS). The BPM title and the moment icon stay.

## Details
Tokens, component classes and UI strings: [references/styles-and-copy.md](references/styles-and-copy.md) (read before changing styles or copy).

## Checklist
- [ ] New text is in English and listed in `styles-and-copy.md`.
- [ ] New colour or size is a token.
- [ ] Interactive control has an accessible name and a test.
- [ ] A new command or state field: change the Rust DTO, regenerate `ui/src/wire.ts`; never edit it by hand.

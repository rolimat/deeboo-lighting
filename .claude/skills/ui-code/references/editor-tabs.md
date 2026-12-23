# Editor shell and tabs

Read the shell section plus the tab you are editing. Paths are under `ui/src/editor/` unless they say otherwise.

## Editor shell (`ui/src/editor/shell/`, `state/`)
- `useLibrary()` is the one library store (edit/undo/redo, 400 ms debounced `saveLibrary` (flushed on `beforeunload`, unmount, window blur and the flush round trip: Rust holds a close or quit, emits `editor-flush`, and the editor saves then answers `editor_flushed`, waited at most 2 s. `useLibrary` registers `flushNow` with `onFlush` (`state/flush.ts`); `App` installs `answerFlushRequests()` once, which blurs the focused field (so a typed value fires its `change`), awaits every registered callback (a rejection stops no other) and always answers; `flushNow` also waits for a save in flight, and a failed save is retried by the next flush), `coalesce` key = one undo step per gesture); saves always carry the live `activeSet`/`activePalette`, never a history snapshot's.
- New entries use a temporary client id (counter from 1_000_000); when a save adopts Rust's ids, `diffIds` pairs sent vs saved by index, rewrites every undo/redo state (`remapStates`) and notifies `store.onRemap`, so each tab maps its selected id there (never keep a raw id in tab state without subscribing).
- The shared fake (`ui/src/fake/backend.ts`) renumbers like Rust (`assignIds`), so never test with an identity mock.
- Hover help: every interactive element (button, input, select, slider, toggle, drag handle, list item, SVG piece) carries `{...help(H.key)}` (`data-help`); all texts, one English sentence each, live in `ui/src/editor/help-texts.ts` (edit them there).
- `HelpProvider` renders the one app-styled tooltip (`role="tooltip"`, sets `aria-describedby` on the target) on mouseover and keyboard focus while the "?" toggle is on, fixed-position and clamped to the window; never the native `title`.
- `help-coverage.test.tsx` walks all six tabs (and the connection steps) with the dev mock over the shared fake and fails on any control without help, so a new control needs a text.
- Dev only: `?mock&tip=<css selector>` opens that control's tooltip for screenshots. icons are bundled SVGs from `ui/src/icons` (`<Icon name>`), never emoji.
- `open_editor(section)` (all six tabs) reaches the UI as `?section=` on create, or the `editor-section` event when already open.
- The editor receives `status` events while open.

## Sequences tab (`SequencesTab`)
- selection lives in the tab; it hands the top bar `onActions` (Duplicate/Delete for the selection, empty for generated entries).
- The Fade switch (Calm, editable only) toggles `Sequence.fade` through `editSeq`; the simulation draws a fade with an SVG `fill="color-mix(in srgb, ...)"` from `frameAt` (`player.ts`, checked against the engine by `player-fixture.json`).
- The simulation follows the status beat when the clock plays, else 120 BPM; no BPM control.
- The clock only gives the phrase position, so the simulation free-runs and each sync moves it to the nearest point with that phase (a 16-bar sequence shows all its bars).
- Length: `ClipBar` handle (drag or arrows) plus ÷2 / ×2 buttons (`halveBars` keeps the first half, `doubleBars` repeats; 1 to 16 bars, disabled at the limits, undoable); `ArrangementGrid` leaves one empty bar of room after the clip (up to 16) so the handle can lengthen it.

## Sets tab (`sets/SetsTab.tsx`, `Track.tsx`, `PaletteRow.tsx`, `dnd.ts`)
- Session view with native HTML5 drag and drop (the editor window keeps Tauri's native drop handler off, `editor_window.rs`, or WKWebView never fires `drop`); internal drags set only `DRAG_TYPE` (`editor/drag.ts`, never `text/plain`, so no input swallows the text) and `App` installs `installDropGuard()`, which cancels every dragover/drop no drop zone took (a dropped file or link must never load); `dnd.ts` `canDrop(item, target)` is the single drop rule (a sequence or clip only drops on its own moment's track, palettes only on the palette row) and `moveRef` reorders.
- All edits go through `useLibrary().edit`; "Play live" calls `api.setLiveSet(id)` then `store.syncLive()` (never `saveLibrary`; `store.liveSet` is the live set).
- Hold-to-preview on a clip calls `api.previewSequence(on, palette, ref, moment)` (Rust `preview_sequence`, validated like `preview_palette`) and stops on pointerup, leave, blur and unmount.
- A track keeps at least one sequence and a set at least one palette.
- Double-clicking a clip opens it in Sequences (`SequencesTab` `initial`).
- Layout: the tab fills the viewport; the browser column and the tracks area scroll on their own and the palette row is pinned at the bottom; each track's Order/Change every row never wraps (the "Order" word hides under 20rem via a container query).
- `status.clip` (`{moment, index, elapsed, total}`, from Rust `EngineStatus.clip` / `ClipDto`, pushed with the normal status events) makes the playing clip glow teal with a progress bar, only while the open set is the live one.

## Palettes tab (`PalettesTab`)
- all edits go through `useLibrary().edit` (wheel, slider and hex drags use `coalesce`).
- `Show on strip` calls `api.previewPalette(on, palette, sequenceId)` (Rust `preview_palette` validates the palette and that the sequence is in the library and fits the strip; the engine plays it over the show, on the beat when a clock runs, at 120 BPM otherwise); the UI switches it off on tab leave, window blur and `beforeunload`, and Rust switches it off when the editor closes.
- TopBar `deleteGuard()` lets a tab answer before the confirmation (true = handled).

## Strip tab (`strip/StripTab.tsx`, `SegmentsCard.tsx`, `ShapeCanvas.tsx`, `presets.ts`, `shape.ts`, `Guide.tsx`)
- shape edits go through `useLibrary().edit` (one undo step per gesture or key press; the canvas keeps a local draft while dragging).
- Pieces are one-cell-wide bars at any 15-degree angle (Rust validates multiples of 15 below 360); `normalise` moves every piece by whole cells so none is negative (the canvas grows to the top and left), endpoints hook onto a neighbour's end (`magnet`).
- `api.setWiredSegments(n)` is not undoable: the result goes to `useLibrary().reset` (history starts over).
- `StripStatus.connected` carries `segments` (wired) and `reported` (controller).
- Selecting a piece calls `api.identifySegment` after 150 ms (last wins).
- The wizard (`Wizard`, `onState`/`onDone`) shows its own state in the Strip header via `wizardLine`, asks `api.wizardState()` on mount (the Rust run outlives a tab switch) and offers Cancel on every step (Identify, Failed included; Identify times out after 2 min into Failed); the guide's dismissal is `localStorage` `deeboo.stripGuide` (try/catch), and it returns when help is switched on.

## Detection tab (`detection/DetectionTab.tsx`, `Timeline.tsx`, `ThresholdLine.tsx`, `ChangesSlider.tsx`, `history.ts`)
- history is a 32-beat ring (`pushBeat`) fed only by `detector` events; SVG lanes redraw per beat and not while the window is hidden.
- Lanes (`h-24`) have a zoom column (`+`, ×N, `−`, Fit; per-band state, never saved, maths in `zoom.ts`), the waveform with a dB scale (`data-scale`) and the green labels at the left end of their line (draggable; pinned with ▲/▼ and a click to zoom out when the line is outside the view), and a knob column (`Knob`, one per line, Shift = 0.1 dB).
- Spec: `docs/superpowers/specs/2026-11-15-detection-zoom-knobs-design.md`.
- The calm lines and labels show what the detector applies (stored value minus `sensitivity - 5`; the riser is not shifted) and drags save value plus that shift.
- Threshold lines drag (or arrows, 1 dB) within the Rust ranges and save via `setDetectionThresholds` (debounced 300 ms; a pending one is also sent on tab leave and by the `onFlush` registry, so close and quit keep it); `ChangesSlider` maps 5 steps to sensitivity `[1,3,5,7,9]`; "Reset to defaults" is one `patchSettings`.
- Sensitivity and thresholds belong to the active audio input: the top-level settings fields are the active input's, and a `patchSettings` that changes `audioInput` returns that input's stored values (or the defaults), so always take the saved value back into state.
- Mock: `?mock&noclock` shows the no-clock state.

## Setup tab (`setup/SetupTab.tsx`)
- every control saves at once through `api.patchSettings` (no undo; the top bar says so).
- A rejected `patchSettings` means nothing was saved; a busy engine never fails a save.
- MIDI list: `api.listMidiSources` once plus the `midi-sources` event (`api.onMidiSources`), never polling.
- Light latency steps 10 ms within 0..=500 (typed values clamp).
- "Calibrate" calls `api.calibrateLatency(true)` (Rust `calibrate_latency`: engine flashes all wired segments white on each beat, free-running at 120 BPM when there is no clock, never persisted); the UI switches it off on tab leave, `beforeunload` and unmount, and Rust on editor close or when the strip disconnects or the lights go off.
- Setup shows «Connect the strip first.» or «Turn the lights on to calibrate.» instead of the button.
- Microphone access reads "allowed" only from a working stream; there is no reliable denied signal and no opener permission, so no System Settings link.
- Quit is `api.quit` (`allow-quit`, both capabilities); Rust runs the flush round trip first, so no `beforeQuit`.

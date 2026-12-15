import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import { api, type Library } from "../api";
import { diffIds, isEmpty, remapLibrary, type IdMap } from "./ids";
import { onFlush } from "./flush";
import { createHistory, type History } from "./history";

export type SaveState =
  { state: "saving" } | { state: "saved" } | { state: "error"; reason: string };

const DEBOUNCE_MS = 400;
/** Edits with the same `coalesce` key closer than this are one gesture (one undo step). */
const GESTURE_MS = 1000;

/**
 * The editor's library: loads once, applies edits with undo/redo, and saves 400 ms after the last
 * change. The live selection (activeSet/activePalette) is never taken from history: every save
 * carries the selection the app last reported, so undo cannot change the set playing.
 */
export function useLibrary(keys = true) {
  /** Whether ⌘Z / ⇧⌘Z act: only on tabs where the top bar's undo is enabled. */
  const keysOn = useRef(keys);
  keysOn.current = keys;
  const hist = useRef<History<Library> | null>(null);
  const live = useRef<Pick<Library, "activeSet" | "activePalette"> | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const gesture = useRef<{ key: string; at: number } | null>(null);
  const rev = useRef(0);
  const remapFns = useRef(new Set<(m: IdMap) => void>());
  const [, render] = useState(0);
  const [save, setSave] = useState<SaveState>({ state: "saved" });
  const bump = () => render((n) => n + 1);

  const withLive = (l: Library): Library => ({ ...l, ...live.current });

  const dirty = useRef(false);
  /** The save request being awaited, so close and Quit can wait for it. */
  const inflight = useRef<Promise<void> | null>(null);
  const flush = useCallback(async () => {
    const h = hist.current;
    dirty.current = false;
    if (!h) return;
    const sent = rev.current;
    const done = run(h, sent);
    inflight.current = done;
    try {
      await done;
    } finally {
      if (inflight.current === done) inflight.current = null;
    }
  }, []);
  const run = async (h: History<Library>, sent: number) => {
    try {
      const sentLib = withLive(h.present);
      const saved = await api.saveLibrary(sentLib);
      live.current = { activeSet: saved.activeSet, activePalette: saved.activePalette };
      // Adopt server-assigned ids unless the user edited meanwhile.
      // Entries are paired by index: a save that lost or added any is not adopted (keeps the temp ids).
      const sameShape =
        sentLib.sets.length === saved.sets.length &&
        sentLib.palettes.length === saved.palettes.length &&
        sentLib.sequences.length === saved.sequences.length;
      if (rev.current === sent && sameShape) {
        // Temporary client ids became Rust's: undo/redo states and tab selections follow.
        const map = diffIds(sentLib, saved);
        if (!isEmpty(map)) {
          h.remapStates((l) => remapLibrary(l, map));
          remapFns.current.forEach((f) => f(map));
        }
        h.replace(saved);
      }
      if (rev.current === sent && sameShape) setSave({ state: "saved" });
      bump();
    } catch (e) {
      // Nothing newer was edited: the next blur, close, Quit or edit sends it again.
      if (rev.current === sent) dirty.current = true;
      setSave({ state: "error", reason: String(e) });
      throw e;
    }
  };

  const schedule = useCallback(() => {
    rev.current += 1;
    dirty.current = true;
    setSave({ state: "saving" });
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void flush().catch(() => {}), DEBOUNCE_MS); // failure shows in `save`
    bump();
  }, [flush]);

  /**
   * Saves an edit still waiting for its 400 ms timer (before a command that replaces the library).
   * Rejects when the save fails, so the caller aborts and the edits stay.
   */
  const flushNow = useCallback(async () => {
    clearTimeout(timer.current);
    await inflight.current?.catch(() => {}); // a failed save left `dirty` set: retried just below
    if (dirty.current) await flush();
  }, [flush]);

  useEffect(() => {
    let alive = true;
    api.getLibrary().then(
      (l) => {
        if (!alive) return;
        live.current = { activeSet: l.activeSet, activePalette: l.activePalette };
        hist.current = createHistory(l);
        bump();
      },
      (e) => alive && setSave({ state: "error", reason: String(e) }),
    );
    // An edit still on the 400 ms timer is saved when the window or the component goes away.
    const onUnload = () => void flushNow().catch(() => {});
    window.addEventListener("beforeunload", onUnload);
    // Switching away (the popover, another app) saves too; a no-op when nothing is pending.
    window.addEventListener("blur", onUnload);
    // Close and quit: Rust waits for this save (at most 2 s) before it closes the window or exits.
    const offFlush = onFlush(flushNow);
    return () => {
      alive = false;
      window.removeEventListener("beforeunload", onUnload);
      window.removeEventListener("blur", onUnload);
      offFlush();
      void flushNow().catch(() => {});
    };
  }, [flushNow]);

  const edit = useCallback(
    (fn: (l: Library) => Library, opts?: { coalesce?: string }) => {
      const h = hist.current;
      if (!h) return;
      const next = withLive(fn(h.present));
      const now = Date.now();
      const g = gesture.current;
      if (opts?.coalesce && g?.key === opts.coalesce && now - g.at < GESTURE_MS) h.replace(next);
      else h.push(next);
      gesture.current = opts?.coalesce ? { key: opts.coalesce, at: now } : null;
      schedule();
    },
    [schedule],
  );

  /** Re-reads which set and palette are live after a command changed them outside the library. */
  const syncLive = useCallback(async () => {
    const l = await api.getLibrary();
    live.current = { activeSet: l.activeSet, activePalette: l.activePalette };
    bump();
  }, []);

  /** Adopts a library Rust already saved (a command's result): no save, and the undo history starts over. */
  const reset = useCallback((l: Library) => {
    clearTimeout(timer.current);
    rev.current += 1;
    hist.current = createHistory({ ...l, ...live.current });
    gesture.current = null;
    setSave({ state: "saved" });
    bump();
  }, []);

  const undo = useCallback(() => {
    if (!hist.current?.canUndo) return;
    hist.current.undo();
    gesture.current = null;
    schedule();
  }, [schedule]);
  const redo = useCallback(() => {
    if (!hist.current?.canRedo) return;
    hist.current.redo();
    gesture.current = null;
    schedule();
  }, [schedule]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (!keysOn.current || !(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "z") return;
      if (t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName)) return; // native text undo
      e.preventDefault();
      if (e.shiftKey) redo();
      else undo();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [undo, redo]);

  /** Tabs subscribe to keep their selected id when a save renumbers new entries. */
  const onRemap = useCallback((fn: (m: IdMap) => void) => {
    remapFns.current.add(fn);
    return () => void remapFns.current.delete(fn);
  }, []);

  return {
    onRemap,
    lib: hist.current?.present ?? null,
    edit,
    reset,
    flushNow,
    undo,
    redo,
    canUndo: hist.current?.canUndo ?? false,
    canRedo: hist.current?.canRedo ?? false,
    save,
    liveSet: live.current?.activeSet ?? null,
    syncLive,
  };
}

import { api } from "../api";

type Pending = () => Promise<void> | void;
const callbacks = new Set<Pending>();

/** Registers what must be saved when Rust holds a close or a quit; returns the unregister function. */
export function onFlush(cb: Pending): () => void {
  callbacks.add(cb);
  return () => void callbacks.delete(cb);
}

/**
 * Installed once for the editor window. On each `editor-flush` it blurs the focused field, awaits every registered callback (a
 * rejection or throw does not stop the others) and then ALWAYS answers `editor_flushed`, even with
 * nothing registered. Rust stops waiting after 2 s anyway. Returns the unsubscribe function.
 */
export function answerFlushRequests(): () => void {
  let off: (() => void) | undefined;
  let alive = true;
  api
    .onFlushRequested(() => {
      // A value typed but not committed yet: leaving the field fires its `change` before the callbacks run.
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
      void Promise.allSettled([...callbacks].map((cb) => Promise.resolve().then(cb)))
        .then(() => api.editorFlushed())
        .catch(() => {});
    })
    .then(
      (u) => (alive ? (off = u) : u()),
      () => {},
    );
  return () => {
    alive = false;
    off?.();
  };
}

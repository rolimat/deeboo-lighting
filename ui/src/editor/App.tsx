import { useEffect, useRef, useState } from "preact/hooks";
import type { StripStatus } from "../api";
import { api, type WizardState } from "./api";
import { PalettesTab } from "./palettes/PalettesTab";
import { SetsTab } from "./sets/SetsTab";
import { SequencesTab, type BarActions, type Sel } from "./sequences/SequencesTab";
import { StripTab } from "./strip/StripTab";
import { DetectionTab } from "./detection/DetectionTab";
import { Wizard, wizardLine } from "./strip/Wizard";
import { SetupTab } from "./setup/SetupTab";
import { HelpProvider, help } from "./shell/Help";
import { H } from "./help-texts";
import { TopBar, TABS, type Tab } from "./shell/TopBar";
import { answerFlushRequests } from "./state/flush";
import { useLibrary } from "./state/library";
import { installDropGuard } from "./drag";

type Connected = Extract<StripStatus, { kind: "connected" }>;

/** The previous status object when nothing changed, so a push of the same strip does not re-render. */
function same(prev: StripStatus | null, next: StripStatus): StripStatus {
  return prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next;
}

function describe(s: StripStatus | null): string {
  switch (s?.kind) {
    case "connected":
      return `${s.name} (${s.segments} segments)`;
    case "connecting":
      return "connecting…";
    case "error":
      return "connection error";
    default:
      return "not connected";
  }
}

/** `open_editor`'s section arrives as `?section=` on the window URL; Strip is the default. */
function initialTab(): Tab {
  const q = new URLSearchParams(location.search).get("section")?.toLowerCase();
  return TABS.find(([id]) => id === q)?.[0] ?? "strip";
}

const NO_UNDO = "This tab applies changes at once, so there is nothing to undo.";
const NO_UNDO_SETUP = "Settings apply at once.";

export function App() {
  const [strip, setStrip] = useState<StripStatus | null>(null);
  const [repair, setRepair] = useState(false);
  const [wizard, setWizard] = useState<WizardState>({ kind: "idle" });
  /** Counts status pushes: a `getStatus` reply that started before a push is older and dropped. */
  const pushes = useRef(0);
  const refresh = () => {
    const seen = pushes.current;
    return api.getStatus().then(
      (s) => pushes.current === seen && setStrip((p) => same(p, s)),
      () => pushes.current === seen && setStrip({ kind: "error" }),
    );
  };
  /** The last connected strip of this session: StripTab stays up with it while the strip redials. */
  const [last, setLast] = useState<Connected | null>(null);
  const [tab, setTab] = useState<Tab>(initialTab);
  // Until each tab uses the shared store, undo/redo are only live on tabs that edit the library.
  const shown = strip?.kind === "connected" ? strip : strip?.kind === "connecting" ? last : null;
  const showStrip = !!shown && !repair;
  const libraryTab =
    tab === "sets" || tab === "sequences" || tab === "palettes" || (tab === "strip" && showStrip);
  const store = useLibrary(libraryTab); // ⌘Z follows the same condition as the undo buttons
  const [actions, setActions] = useState<BarActions | null>(null);
  const [openSeq, setOpenSeq] = useState<Sel | null>(null);
  useEffect(
    () =>
      store.onRemap((m) =>
        setOpenSeq((s) => (s?.k === "seq" ? { k: "seq", id: m.sequences.get(s.id) ?? s.id } : s)),
      ),
    [store.onRemap],
  );
  useEffect(installDropGuard, []);
  useEffect(answerFlushRequests, []);
  useEffect(() => {
    let off: (() => void) | undefined;
    let alive = true;
    api
      .onSection((id) => {
        const t = TABS.find(([name]) => name === id)?.[0];
        if (t) setTab(t);
      })
      .then(
        (u) => (alive ? (off = u) : u()),
        () => {},
      );
    return () => {
      alive = false;
      off?.();
    };
  }, []);
  useEffect(() => {
    let off: (() => void) | undefined;
    let alive = true;
    // Rust pushes every strip change (connecting, connected, ...): the tab follows without a switch.
    api
      .onStatus((st) => {
        pushes.current += 1;
        setStrip((p) => same(p, st.strip));
      })
      .then(
        (u) => (alive ? (off = u) : u()),
        () => {},
      );
    return () => {
      alive = false;
      off?.();
    };
  }, []);
  useEffect(() => {
    void refresh();
  }, [tab]); // current after a re-pair: the tab was left and re-entered
  useEffect(() => {
    if (strip?.kind === "connected") setLast(strip);
  }, [strip]);
  const label = TABS.find(([id]) => id === tab)?.[1] ?? "";
  return (
    <HelpProvider>
      <div class="flex h-screen flex-col">
        <TopBar
          tab={tab}
          onTab={setTab}
          canUndo={store.canUndo}
          canRedo={store.canRedo}
          onUndo={store.undo}
          onRedo={store.redo}
          {...(tab === "sets" || tab === "sequences" || tab === "palettes" ? actions : null)}
          save={store.save}
          undoDisabledHint={libraryTab ? undefined : tab === "setup" ? NO_UNDO_SETUP : NO_UNDO}
        />
        <section class="min-h-0 flex-1 overflow-auto p-6" aria-label={label}>
          {tab === "sets" && (
            <SetsTab
              store={store}
              onActions={setActions}
              onOpenSequence={(s) => {
                setOpenSeq(s);
                setTab("sequences");
              }}
            />
          )}
          {tab === "sequences" && (
            <SequencesTab
              store={store}
              onActions={setActions}
              initial={openSeq}
              stripSegments={strip?.kind === "connected" ? strip.segments : undefined}
            />
          )}
          {tab === "palettes" && (
            <PalettesTab store={store} onActions={setActions} onGoSets={() => setTab("sets")} />
          )}
          {tab === "detection" && <DetectionTab onGoSetup={() => setTab("setup")} />}
          {tab === "setup" && <SetupTab />}
          {tab === "strip" &&
            (showStrip && shown ? (
              <>
                {strip?.kind === "connecting" && (
                  <p class="mb-3 text-dim">Connecting to the strip…</p>
                )}
                <StripTab
                  store={store}
                  strip={shown}
                  onRepair={() => setRepair(true)}
                  onWired={(n) => {
                    // The strip reconnects after a wired change: status reads "connecting" for a while,
                    // which keeps this tab up with the new count.
                    setStrip((s) => (s?.kind === "connected" ? { ...s, segments: n } : s));
                    setLast((l) => (l ? { ...l, segments: n } : l));
                  }}
                />
              </>
            ) : strip?.kind === "connecting" && !repair && wizard.kind === "idle" ? (
              // Dialling in with no strip seen yet (the popover's dot): not the pairing form, but re-pairing stays open.
              <>
                <p class="mb-4 text-dim">Connecting to the strip…</p>
                <button
                  type="button"
                  onClick={() => setRepair(true)}
                  class="rounded-card border border-border px-4 py-2"
                >
                  Reconnect…
                </button>
              </>
            ) : (
              <>
                <p class="mb-4 text-dim">{wizardLine(wizard) ?? describe(strip)}</p>
                <Wizard
                  onState={(s) => {
                    setWizard(s);
                    // Rust rebuilt the library for the new strip: the editor's copy (and undo) is stale.
                    if (s.kind === "saved") void api.getLibrary().then(store.reset, () => {});
                  }}
                  beforeSave={store.flushNow}
                  onDone={() => {
                    setRepair(false);
                    setWizard({ kind: "idle" });
                    void refresh();
                  }}
                />
                {repair &&
                  (strip?.kind === "connected" || strip?.kind === "connecting") &&
                  wizard.kind === "idle" && (
                    <button
                      type="button"
                      onClick={() => setRepair(false)}
                      {...help(H.backToStrip)}
                      class="mt-4 rounded-card border border-border px-4 py-2"
                    >
                      Back to the strip
                    </button>
                  )}
              </>
            ))}
        </section>
      </div>
    </HelpProvider>
  );
}

//! MIDI input: the virtual destination `Deeboo Lighting In` plus the chosen source.
//! The callback only timestamps and `try_send`s a `Copy` event: no lock, no allocation, no log.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;

use midir::os::unix::VirtualInput;
use midir::{MidiInput, MidiInputConnection};

use crate::clock::MonoClock;
use crate::runtime::{Input, MidiPort};

pub const VIRTUAL_PORT: &str = "Deeboo Lighting In";
const CLIENT: &str = "Deeboo Lighting";
/// Bounded: a stalled engine drops MIDI instead of growing memory.
pub const QUEUE: usize = 1024;

/// One MIDI message as the engine needs it: when it arrived and its status byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiEvent {
    pub at_us: u64,
    pub status: u8,
}

/// The callback body. A full (or closed) queue only bumps `dropped`.
/// `newest` takes the stamp of the latest clock tick queued, so the engine can tell a stall
/// (ticks waiting) from a silent clock (nothing arrived).
pub fn forward(
    tx: &SyncSender<Input>,
    dropped: &AtomicU64,
    newest: &AtomicU64,
    clock: &MonoClock,
    msg: &[u8],
) {
    let Some(&status) = msg.first() else { return };
    // These are the only bytes `light_core::clock` uses.
    if !matches!(status, 0xF8 | 0xFA | 0xFB | 0xFC) {
        return;
    }
    let event = MidiEvent {
        at_us: clock.now_us(),
        status,
    };
    if tx.try_send(Input::Midi(event)).is_err() {
        dropped.fetch_add(1, Ordering::Relaxed);
    } else if status == 0xF8 {
        newest.store(event.at_us, Ordering::Relaxed);
    }
}

/// The OS list of MIDI sources (a fake in tests). Our own virtual port is never a source.
pub trait EndpointProvider {
    /// Each source's name and an identity that changes when the endpoint is recreated.
    fn sources(&self) -> Vec<(String, u64)>;
}

/// Re-lists and tells the engine only when the list differs from `last`. A source recreated under
/// the same name (same name, new identity) is reported gone and then back, so the engine rebuilds
/// its connection even when the name list never changed.
pub fn notify_if_changed(
    provider: &impl EndpointProvider,
    last: &mut Vec<(String, u64)>,
    tx: &SyncSender<Input>,
) {
    let now = provider.sources();
    if now == *last {
        return;
    }
    let names = |l: &[(String, u64)]| l.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    // Two sources may share a name: compare the exact pair.
    let recreated = |s: &&(String, u64)| last.iter().any(|(n, _)| *n == s.0) && !last.contains(s);
    if now.iter().any(|s| recreated(&s)) {
        let kept: Vec<_> = now.iter().filter(|s| !recreated(s)).cloned().collect();
        if tx.try_send(Input::SourcesChanged(names(&kept))).is_err() {
            return; // the next notification retries
        }
        *last = kept;
    }
    // A full queue keeps `last` stale so the next notification retries.
    if tx.try_send(Input::SourcesChanged(names(&now))).is_ok() {
        *last = now;
    }
}

/// The watcher's state: one `last` listing shared by the launch listing and every later
/// notification, so a source present at launch is compared against on its first removal.
#[cfg(any(target_os = "macos", test))]
pub struct SourceWatch<P> {
    provider: P,
    last: std::sync::Mutex<Vec<(String, u64)>>,
    tx: SyncSender<Input>,
}

#[cfg(any(target_os = "macos", test))]
impl<P: EndpointProvider> SourceWatch<P> {
    pub fn new(provider: P, tx: SyncSender<Input>) -> Self {
        Self {
            provider,
            last: std::sync::Mutex::new(Vec::new()),
            tx,
        }
    }

    pub fn notify(&self) {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        notify_if_changed(&self.provider, &mut last, &self.tx);
    }
}

#[cfg(target_os = "macos")]
mod watcher {
    use super::{EndpointProvider, SourceWatch, VIRTUAL_PORT};
    use crate::runtime::Input;
    use coremidi::{Client, Notification, Sources};
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::sync::Arc;
    use std::sync::mpsc::SyncSender;

    struct CoreMidi;

    impl EndpointProvider for CoreMidi {
        fn sources(&self) -> Vec<(String, u64)> {
            Sources
                .into_iter()
                .filter_map(|s| {
                    let name = s.display_name().filter(|n| n != VIRTUAL_PORT)?;
                    // Not `unique_id()`: apps may restore it when they recreate the endpoint. The
                    // object reference (hashed with the `Source`) changes.
                    let mut h = DefaultHasher::new();
                    s.hash(&mut h);
                    Some((name, h.finish()))
                })
                .collect()
        }
    }

    /// `CoreMIDI` refreshes its per-process endpoint cache only through notifications delivered on
    /// a run loop; midir's clients live on threads without one, so this thread runs one.
    pub fn start(tx: SyncSender<Input>) {
        let spawned = std::thread::Builder::new()
            .name("midi-watch".into())
            .spawn(move || {
                let watch = Arc::new(SourceWatch::new(CoreMidi, tx));
                let in_closure = Arc::clone(&watch);
                let client = Client::new_with_notifications(
                    "Deeboo Lighting watch",
                    move |n: &Notification| {
                        if matches!(
                            n,
                            Notification::ObjectAdded(_)
                                | Notification::ObjectRemoved(_)
                                | Notification::SetupChanged
                        ) {
                            in_closure.notify();
                        }
                    },
                );
                let Ok(_client) = client else {
                    log::warn!("MIDI watcher not started");
                    return;
                };
                // The first list, for sources that exist at launch.
                watch.notify();
                core_foundation::runloop::CFRunLoop::run_current();
            });
        if let Err(e) = spawned {
            log::warn!("MIDI watcher thread not started: {e}");
        }
    }
}

/// Starts the thread that reports sources appearing and disappearing (macOS only).
pub fn watch_sources(tx: &SyncSender<Input>) {
    #[cfg(target_os = "macos")]
    watcher::start(tx.clone());
    // Other hosts have no notification run loop: one listing at start.
    #[cfg(not(target_os = "macos"))]
    {
        struct Listing;
        impl EndpointProvider for Listing {
            fn sources(&self) -> Vec<(String, u64)> {
                // One listing, no later comparison: the identity is never used.
                crate::devices::midi_sources()
                    .into_iter()
                    .map(|n| (n, 0))
                    .collect()
            }
        }
        notify_if_changed(&Listing, &mut Vec::new(), tx);
    }
}

pub struct MidiIn {
    _virtual: Option<MidiInputConnection<()>>,
    source: Option<(String, MidiInputConnection<()>)>,
    tx: SyncSender<Input>,
    clock: MonoClock,
    dropped: Arc<AtomicU64>,
    newest: Arc<AtomicU64>,
}

impl MidiIn {
    /// Always creates the virtual destination; also connects `source` if it is present.
    #[must_use]
    pub fn start(source: Option<&str>, tx: SyncSender<Input>, clock: MonoClock) -> Self {
        let dropped = Arc::new(AtomicU64::new(0));
        let newest = Arc::new(AtomicU64::new(0));
        let virtual_in = MidiInput::new(CLIENT).ok().and_then(|input| {
            let (tx, dropped, newest) = (tx.clone(), Arc::clone(&dropped), Arc::clone(&newest));
            input
                .create_virtual(
                    VIRTUAL_PORT,
                    move |_, msg, ()| forward(&tx, &dropped, &newest, &clock, msg),
                    (),
                )
                .map_err(|e| log::warn!("virtual MIDI port not created: {e}"))
                .ok()
        });
        let mut me = Self {
            _virtual: virtual_in,
            source: None,
            tx,
            clock,
            dropped,
            newest,
        };
        me.reconnect(source);
        me
    }

    fn connect(&self, name: &str) -> Option<MidiInputConnection<()>> {
        let input = MidiInput::new(CLIENT).ok()?;
        let port = input
            .ports()
            .into_iter()
            .find(|p| input.port_name(p).is_ok_and(|n| n == name))?;
        let (tx, dropped, newest, clock) = (
            self.tx.clone(),
            Arc::clone(&self.dropped),
            Arc::clone(&self.newest),
            self.clock,
        );
        input
            .connect(
                &port,
                "Deeboo Lighting source",
                move |_, msg, ()| forward(&tx, &dropped, &newest, &clock, msg),
                (),
            )
            .map_err(|e| log::warn!("MIDI source not connected: {e}"))
            .ok()
    }
}

impl MidiPort for MidiIn {
    fn newest_tick_us(&self) -> u64 {
        self.newest.load(Ordering::Relaxed)
    }

    fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    fn connected_source(&self) -> Option<String> {
        self.source.as_ref().map(|(n, _)| n.clone())
    }

    fn source_available(&self, name: &str) -> bool {
        MidiInput::new(CLIENT).is_ok_and(|input| {
            input
                .ports()
                .iter()
                .any(|p| input.port_name(p).is_ok_and(|n| n == name))
        })
    }

    fn reconnect(&mut self, source: Option<&str>) {
        self.source = None;
        if let Some(name) = source {
            self.source = self.connect(name).map(|c| (name.to_string(), c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    fn assert_copy<T: Copy>() {}

    #[test]
    fn midi_callback_event_is_copy_and_timestamped() {
        assert_copy::<MidiEvent>();
        let (tx, rx) = sync_channel(4);
        let dropped = AtomicU64::new(0);
        let clock = MonoClock::new();
        forward(&tx, &dropped, &AtomicU64::new(0), &clock, &[0xF8]);
        forward(&tx, &dropped, &AtomicU64::new(0), &clock, &[]);
        let got = rx.try_recv().ok();
        assert!(
            matches!(got, Some(Input::Midi(e)) if e.status == 0xF8 && e.at_us <= clock.now_us())
        );
        assert!(rx.try_recv().is_err(), "an empty message sends nothing");
    }

    #[test]
    fn full_channel_drops_and_counts() {
        let (tx, rx) = sync_channel(2);
        let dropped = AtomicU64::new(0);
        let clock = MonoClock::new();
        for _ in 0..5 {
            forward(&tx, &dropped, &AtomicU64::new(0), &clock, &[0xF8]);
        }
        assert_eq!(dropped.load(Ordering::Relaxed), 3);
        assert_eq!(rx.try_iter().count(), 2);
    }

    #[test]
    fn only_clock_bytes_reach_the_engine_queue() {
        let (tx, rx) = sync_channel(16);
        let dropped = AtomicU64::new(0);
        let clock = MonoClock::new();
        let msgs: [&[u8]; 9] = [
            &[0x90, 60, 100],
            &[0xB0, 7, 127],
            &[0xF0, 1, 2, 0xF7],
            &[0xFE],
            &[],
            &[0xF8],
            &[0xFA],
            &[0xFB],
            &[0xFC],
        ];
        for m in msgs {
            forward(&tx, &dropped, &AtomicU64::new(0), &clock, m);
        }
        let got: Vec<u8> = rx
            .try_iter()
            .filter_map(|i| match i {
                Input::Midi(e) => Some(e.status),
                _ => None,
            })
            .collect();
        assert_eq!(got, [0xF8, 0xFA, 0xFB, 0xFC]);
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_full_queue_does_not_count_other_messages_as_dropped() {
        let (tx, _rx) = sync_channel(1);
        let dropped = AtomicU64::new(0);
        let clock = MonoClock::new();
        forward(&tx, &dropped, &AtomicU64::new(0), &clock, &[0xF8]);
        forward(&tx, &dropped, &AtomicU64::new(0), &clock, &[0xB0, 7, 127]);
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
        forward(&tx, &dropped, &AtomicU64::new(0), &clock, &[0xF8]);
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
    }

    type Listing = Vec<(String, u64)>;

    fn listing(l: &[(&str, u64)]) -> Listing {
        l.iter().map(|(n, id)| ((*n).to_string(), *id)).collect()
    }

    struct Fake(std::cell::RefCell<Listing>);
    impl EndpointProvider for Fake {
        fn sources(&self) -> Listing {
            self.0.borrow().clone()
        }
    }

    fn lists(rx: &std::sync::mpsc::Receiver<Input>) -> Vec<Vec<String>> {
        rx.try_iter()
            .map(|i| match i {
                Input::SourcesChanged(l) => l,
                _ => panic!("not a sources list"),
            })
            .collect()
    }

    #[test]
    fn watcher_emits_only_when_the_list_changes() {
        let (tx, rx) = sync_channel(8);
        let p = Fake(std::cell::RefCell::new(listing(&[("A", 1)])));
        let mut last = Vec::new();
        notify_if_changed(&p, &mut last, &tx);
        notify_if_changed(&p, &mut last, &tx);
        p.0.borrow_mut().push(("B".into(), 2));
        notify_if_changed(&p, &mut last, &tx);
        assert_eq!(lists(&rx), [["A"].as_slice(), ["A", "B"].as_slice()]);
    }

    #[test]
    fn a_source_removed_after_the_launch_listing_is_reported() {
        let (tx, rx) = sync_channel(8);
        let p = Fake(std::cell::RefCell::new(listing(&[("Deck", 1)])));
        let watch = SourceWatch::new(p, tx);
        watch.notify(); // the launch listing, as the watcher thread does
        watch.provider.0.borrow_mut().clear();
        watch.notify();
        assert_eq!(lists(&rx), [["Deck"].as_slice(), [].as_slice()]);
        *watch.provider.0.borrow_mut() = listing(&[("Deck", 2)]);
        watch.notify();
        assert_eq!(lists(&rx), [["Deck"].as_slice()]);
    }

    #[test]
    fn an_unchanged_listing_sends_nothing() {
        let (tx, rx) = sync_channel(8);
        let p = Fake(std::cell::RefCell::new(listing(&[("Deck", 1)])));
        let mut last = listing(&[("Deck", 1)]);
        notify_if_changed(&p, &mut last, &tx);
        assert_eq!(lists(&rx), Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_source_recreated_under_the_same_name_is_reported_gone_then_back() {
        let (tx, rx) = sync_channel(8);
        let p = Fake(std::cell::RefCell::new(listing(&[
            ("Deck", 2),
            ("Other", 7),
        ])));
        let mut last = listing(&[("Deck", 1), ("Other", 7)]);
        notify_if_changed(&p, &mut last, &tx);
        assert_eq!(
            lists(&rx),
            [["Other"].as_slice(), ["Deck", "Other"].as_slice()]
        );
        notify_if_changed(&p, &mut last, &tx);
        assert_eq!(lists(&rx), Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_full_queue_retries_the_recreated_source() {
        let (tx, rx) = sync_channel(1);
        tx.try_send(Input::SourcesChanged(vec![])).unwrap(); // already full
        let p = Fake(std::cell::RefCell::new(listing(&[("Deck", 2)])));
        let mut last = listing(&[("Deck", 1)]);
        notify_if_changed(&p, &mut last, &tx);
        assert_eq!(
            last,
            listing(&[("Deck", 1)]),
            "nothing sent, last untouched"
        );
        assert_eq!(lists(&rx), [Vec::<String>::new()], "only the filler");
        notify_if_changed(&p, &mut last, &tx); // sends "gone"; the queue is full for "back"
        assert_eq!(last, listing(&[]));
        assert_eq!(lists(&rx), [Vec::<String>::new()]);
        notify_if_changed(&p, &mut last, &tx); // sends "back"
        assert_eq!(last, listing(&[("Deck", 2)]));
        assert_eq!(lists(&rx), [["Deck"].as_slice()]);
    }

    #[test]
    fn two_sources_with_one_name_are_not_recreated() {
        let (tx, rx) = sync_channel(8);
        let p = Fake(std::cell::RefCell::new(listing(&[
            ("Deck", 1),
            ("Deck", 2),
            ("Other", 7),
        ])));
        let mut last = listing(&[("Deck", 1), ("Deck", 2)]);
        notify_if_changed(&p, &mut last, &tx);
        assert_eq!(lists(&rx), [["Deck", "Deck", "Other"].as_slice()]);
    }
}

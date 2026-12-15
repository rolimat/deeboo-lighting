//! Live audio capture. The cpal callback only downmixes to mono and pushes into a lock-free ring:
//! no lock, no allocation, no log (spec §13). The engine drains the ring once per beat.

use std::any::Any;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::runtime::{AudioInfo, AudioPort, Input, send_or_hand_off};

/// The 4 kHz high-pass of the detector needs at least this rate.
const MIN_RATE: u32 = 16_000;
/// Seconds of audio the ring (and the per-beat buffer) can hold.
pub const RING_SECONDS: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioError {
    NoDevice,
    Denied,
    Unsupported,
    Stream,
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoDevice => "no audio input device found",
            Self::Denied => "microphone access denied",
            Self::Unsupported => "audio input must be 32-bit float at 16 kHz or more",
            Self::Stream => "the audio stream could not start",
        })
    }
}

/// Rejects rates the detector cannot analyse.
fn check_rate(rate: u32) -> Result<u32, AudioError> {
    if rate < MIN_RATE {
        Err(AudioError::Unsupported)
    } else {
        Ok(rate)
    }
}

/// The system's microphone authorization for this app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // only macOS reads the real status
enum MicAccess {
    NotDetermined,
    Restricted,
    Denied,
    Authorized,
}

/// Denied or restricted access delivers silence without any error, so it must stop the open.
fn check_mic(access: MicAccess) -> Result<(), AudioError> {
    match access {
        MicAccess::Denied | MicAccess::Restricted => Err(AudioError::Denied),
        MicAccess::NotDetermined | MicAccess::Authorized => Ok(()),
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // the only unsafe in the app: objc2 marks every Objective-C call unsafe
fn mic_access() -> MicAccess {
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
    // SAFETY: reads the system constant, then a class method that only returns the status for it.
    let status = unsafe { AVMediaTypeAudio }
        .map(|audio| unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) });
    match status {
        Some(AVAuthorizationStatus::Denied) => MicAccess::Denied,
        Some(AVAuthorizationStatus::Restricted) => MicAccess::Restricted,
        Some(AVAuthorizationStatus::NotDetermined) | None => MicAccess::NotDetermined,
        Some(_) => MicAccess::Authorized,
    }
}

#[cfg(not(target_os = "macos"))]
fn mic_access() -> MicAccess {
    MicAccess::Authorized
}

/// Averages each interleaved frame to one sample and pushes it; stops when the ring is full.
/// Returns how many samples were pushed. Real-time safe.
#[allow(clippy::cast_precision_loss)] // channel counts are tiny
pub fn downmix_into(interleaved: &[f32], channels: usize, out: &mut Producer<f32>) -> usize {
    if channels == 0 {
        return 0;
    }
    let mut pushed = 0;
    for frame in interleaved.chunks_exact(channels) {
        let mono = frame.iter().sum::<f32>() / channels as f32;
        if out.push(mono).is_err() {
            break;
        }
        pushed += 1;
    }
    pushed
}

/// An open input stream; dropping it closes the device.
pub struct Capture {
    _stream: Stream,
    pub name: String,
    overflow: Arc<AtomicU64>,
    /// Set by the stream's error callback (an atomic store: nothing else runs on the audio thread).
    dead: Arc<AtomicBool>,
}

impl Capture {
    /// Opens `device` (or the default input) and starts feeding the returned ring.
    ///
    /// # Errors
    /// See [`AudioError`].
    pub fn open(device: Option<&str>) -> Result<(Capture, Consumer<f32>, u32), AudioError> {
        // Checked on every open (each play), so a change in System Settings is picked up next time.
        check_mic(mic_access())?;
        let host = cpal::default_host();
        let dev = match device {
            Some(n) => host
                .input_devices()
                .map_err(|_| AudioError::NoDevice)?
                .find(|d| d.description().is_ok_and(|x| x.name() == n)),
            None => host.default_input_device(),
        }
        .ok_or(AudioError::NoDevice)?;
        let cfg = dev
            .default_input_config()
            .map_err(|_| AudioError::NoDevice)?;
        if cfg.sample_format() != SampleFormat::F32 {
            return Err(AudioError::Unsupported);
        }
        let rate = check_rate(cfg.sample_rate())?;
        let channels = usize::from(cfg.channels());
        let (mut prod, cons) = RingBuffer::<f32>::new((rate * RING_SECONDS) as usize);
        let overflow = Arc::new(AtomicU64::new(0));
        let lost = Arc::clone(&overflow);
        let dead = Arc::new(AtomicBool::new(false));
        let died = Arc::clone(&dead);
        let stream = dev
            .build_input_stream(
                &cfg.into(),
                move |data: &[f32], _| {
                    let frames = data.len() / channels.max(1);
                    let n = downmix_into(data, channels, &mut prod);
                    lost.fetch_add((frames - n) as u64, Ordering::Relaxed);
                },
                move |_| died.store(true, Ordering::Relaxed), // no logging on the audio thread
                None,
            )
            .map_err(|_| AudioError::Stream)?;
        stream.play().map_err(|_| AudioError::Stream)?;
        let name = dev
            .description()
            .map_or_else(|_| "Audio input".into(), |d| d.name().to_owned());
        Ok((
            Capture {
                _stream: stream,
                name,
                overflow,
                dead,
            },
            cons,
            rate,
        ))
    }
}

/// What an opener hands back: whatever must stay alive on the audio thread (the `cpal` stream is not
/// `Send`, so it is created there and never leaves), the ring, and the capture's handles.
type Opened = (
    Box<dyn Any>,
    Consumer<f32>,
    AudioInfo,
    Arc<AtomicU64>,
    Arc<AtomicBool>,
);
type Reply = Result<(Consumer<f32>, AudioInfo, Arc<AtomicU64>, Arc<AtomicBool>), AudioError>;

enum Request {
    Open { id: u64, device: Option<String> },
    Close,
}

/// The audio thread: opens and holds the stream so the engine never waits for the device. Ends when
/// the request channel closes (the engine dropped its [`AudioIn`]), dropping the stream.
fn serve(
    requests: &Receiver<Request>,
    replies: &Sender<(u64, Reply)>,
    wake: &SyncSender<Input>,
    mut opener: impl FnMut(Option<&str>) -> Result<Opened, AudioError>,
) {
    let mut held: Option<Box<dyn Any>> = None;
    while let Ok(mut req) = requests.recv() {
        loop {
            // Only the newest request counts: a burst must not open devices nobody wants any more.
            while let Ok(newer) = requests.try_recv() {
                req = newer;
            }
            drop(held.take()); // the previous stream closes before the next open
            let Request::Open { id, device } = req else {
                break;
            };
            let began = Instant::now();
            // A panicking opener (cpal can, when a device vanishes mid-open) must still answer.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                opener(device.as_deref())
            }))
            .unwrap_or_else(|_| {
                log::error!("audio opener panicked");
                Err(AudioError::Stream)
            });
            log::debug!("audio input open took {} ms", began.elapsed().as_millis());
            if let Ok(newer) = requests.try_recv() {
                req = newer; // superseded while opening: `result` drops its stream here
                continue;
            }
            let reply = match result {
                Ok((stream, cons, info, overflow, dead)) => {
                    held = Some(stream);
                    Ok((cons, info, overflow, dead))
                }
                Err(e) => Err(e),
            };
            let _ = replies.send((id, reply));
            // Blocking is fine here; an error means the engine is gone and the next recv ends us.
            let _ = wake.send(Input::AudioOpened);
            break;
        }
    }
}

/// The real [`AudioPort`]: at most one capture, opened and held by its own thread.
pub struct AudioIn {
    /// `None` when the thread could not start.
    requests: Option<Sender<Request>>,
    replies: Receiver<(u64, Reply)>,
    wake: SyncSender<Input>,
    /// Id of the latest request; an answer for any other id is stale.
    id: u64,
    /// The thread is gone: what `opened` reports instead of an answer that will never come.
    unavailable: Option<AudioError>,
    live: Option<(Consumer<f32>, Arc<AtomicU64>, Arc<AtomicBool>)>,
}

impl AudioIn {
    /// Starts the audio thread; `tx` is the engine's queue, woken with `Input::AudioOpened`.
    #[must_use]
    pub fn start(tx: SyncSender<Input>) -> Self {
        Self::with_opener(tx, |device| {
            let (cap, cons, rate) = Capture::open(device)?;
            let info = AudioInfo {
                rate,
                name: cap.name.clone(),
            };
            let (overflow, dead) = (Arc::clone(&cap.overflow), Arc::clone(&cap.dead));
            Ok((Box::new(cap), cons, info, overflow, dead))
        })
    }

    /// `start` with the opener injected, so tests run without a sound device.
    pub(crate) fn with_opener(
        tx: SyncSender<Input>,
        opener: impl FnMut(Option<&str>) -> Result<Opened, AudioError> + Send + 'static,
    ) -> Self {
        let (req_tx, req_rx) = channel();
        let (rep_tx, replies) = channel();
        let wake = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || serve(&req_rx, &rep_tx, &tx, opener));
        if let Err(e) = &spawned {
            log::error!("audio thread not started: {e}");
        }
        Self {
            requests: spawned.ok().map(|_| req_tx),
            replies,
            wake,
            id: 0,
            unavailable: None,
            live: None,
        }
    }
}

impl AudioPort for AudioIn {
    fn open(&mut self, device: Option<&str>) {
        self.id += 1;
        self.live = None;
        let req = Request::Open {
            id: self.id,
            device: device.map(String::from),
        };
        if self.requests.as_ref().is_none_or(|r| r.send(req).is_err()) {
            self.unavailable = Some(AudioError::Stream);
            // The engine is the only reader of its queue: never block on it from here.
            send_or_hand_off(&self.wake, Input::AudioOpened, "audio-wake");
        }
    }

    fn opened(&mut self) -> Option<Result<AudioInfo, AudioError>> {
        if let Some(e) = self.unavailable.take() {
            return Some(Err(e));
        }
        while let Ok((id, reply)) = self.replies.try_recv() {
            if id != self.id {
                continue;
            }
            return Some(reply.map(|(cons, info, overflow, dead)| {
                self.live = Some((cons, overflow, dead));
                info
            }));
        }
        None
    }

    fn close(&mut self) {
        self.id += 1;
        self.live = None;
        self.unavailable = None;
        if let Some(r) = &self.requests {
            let _ = r.send(Request::Close);
        }
    }

    fn drain(&mut self, buf: &mut Vec<f32>) {
        let Some((cons, _, _)) = &mut self.live else {
            return;
        };
        while buf.len() < buf.capacity() {
            let Ok(s) = cons.pop() else { break };
            buf.push(s);
        }
    }

    fn overflow(&self) -> u64 {
        self.live
            .as_ref()
            .map_or(0, |(_, o, _)| o.load(Ordering::Relaxed))
    }

    fn errored(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|(_, _, d)| d.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assert_no_alloc::{AllocDisabler, assert_no_alloc};

    #[global_allocator]
    static A: AllocDisabler = AllocDisabler;

    #[test]
    fn mic_denied_and_restricted_are_denied_the_rest_may_open() {
        use MicAccess::*;
        assert_eq!(check_mic(Denied), Err(AudioError::Denied));
        assert_eq!(check_mic(Restricted), Err(AudioError::Denied));
        // NotDetermined: opening the stream is what makes macOS show its prompt.
        assert_eq!(check_mic(NotDetermined), Ok(()));
        assert_eq!(check_mic(Authorized), Ok(()));
    }

    #[test]
    fn downmix_averages_channels() {
        let (mut p, mut c) = RingBuffer::new(8);
        assert_eq!(downmix_into(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], 2, &mut p), 3);
        assert_eq!([c.pop(), c.pop(), c.pop()], [Ok(0.5), Ok(0.5), Ok(0.0)]);
    }

    #[test]
    fn downmix_does_not_allocate() {
        let (mut p, _c) = RingBuffer::new(64);
        let data = [0.25f32; 32];
        let n = assert_no_alloc(|| downmix_into(&data, 2, &mut p));
        assert_eq!(n, 16);
    }

    #[test]
    fn downmix_counts_overflow() {
        let (mut p, _c) = RingBuffer::new(8);
        assert_eq!(downmix_into(&[0.1; 20], 1, &mut p), 8);
    }

    #[test]
    fn rejects_rates_under_16_khz() {
        assert_eq!(check_rate(8_000), Err(AudioError::Unsupported));
        assert_eq!(check_rate(15_999), Err(AudioError::Unsupported));
        assert_eq!(check_rate(16_000), Ok(16_000));
        assert_eq!(check_rate(48_000), Ok(48_000));
    }

    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    const GUARD: Duration = Duration::from_secs(2);

    /// Tells the test when dropped: stands for the stream.
    struct Stream(Sender<()>);
    impl Drop for Stream {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    fn info() -> AudioInfo {
        AudioInfo {
            rate: 44_100,
            name: "Test mic".into(),
        }
    }

    /// What the test holds of a controlled opener.
    struct Rig {
        /// Lets the opener return.
        gate: Sender<()>,
        /// The opener has started.
        entered: Receiver<()>,
        /// The "stream" the opener returned was dropped.
        dropped: Receiver<()>,
        /// The ring's producer.
        prod: Producer<f32>,
    }

    /// An opener that announces itself, waits for the gate, then returns a ring and a "stream".
    fn gated() -> (
        impl FnMut(Option<&str>) -> Result<Opened, AudioError> + Send + 'static,
        Rig,
    ) {
        let (gate, hold) = channel();
        let (entered_tx, entered) = channel();
        let (dropped_tx, dropped) = channel();
        let (prod, cons) = RingBuffer::new(16);
        let mut cons = Some(cons);
        (
            move |_: Option<&str>| {
                entered_tx.send(()).unwrap();
                hold.recv().unwrap();
                Ok((
                    Box::new(Stream(dropped_tx.clone())) as Box<dyn Any>,
                    cons.take().unwrap_or_else(|| RingBuffer::new(1).1),
                    info(),
                    Arc::new(AtomicU64::new(0)),
                    Arc::new(AtomicBool::new(false)),
                ))
            },
            Rig {
                gate,
                entered,
                dropped,
                prod,
            },
        )
    }

    #[test]
    fn open_returns_before_a_slow_opener_finishes() {
        let (tx, engine) = sync_channel(4);
        let (opener, rig) = gated();
        let mut a = AudioIn::with_opener(tx, opener);
        a.open(None);
        rig.entered.recv_timeout(GUARD).unwrap();
        assert!(a.opened().is_none());
        assert!(engine.try_recv().is_err(), "nothing announced yet");
        rig.gate.send(()).unwrap();
        assert!(matches!(engine.recv_timeout(GUARD), Ok(Input::AudioOpened)));
        let got = a.opened().unwrap().unwrap();
        assert_eq!((got.rate, got.name.as_str()), (44_100, "Test mic"));
        assert!(a.opened().is_none(), "an answer is handed out once");
    }

    #[test]
    fn an_opener_that_panics_reports_a_failure() {
        // The harness prints the panic message of the first call: expected.
        let (tx, engine) = sync_channel(4);
        let mut calls = 0;
        let opener = move |_: Option<&str>| {
            calls += 1;
            assert!(calls > 1, "device vanished mid-open");
            Ok((
                Box::new(()) as Box<dyn Any>,
                RingBuffer::new(1).1,
                info(),
                Arc::new(AtomicU64::new(0)),
                Arc::new(AtomicBool::new(false)),
            ))
        };
        let mut a = AudioIn::with_opener(tx, opener);
        a.open(None);
        assert!(matches!(engine.recv_timeout(GUARD), Ok(Input::AudioOpened)));
        assert!(matches!(a.opened(), Some(Err(AudioError::Stream))));
        a.open(None); // the thread survived
        assert!(matches!(engine.recv_timeout(GUARD), Ok(Input::AudioOpened)));
        assert!(matches!(a.opened(), Some(Ok(_))));
    }

    #[test]
    fn a_reply_for_a_closed_request_is_dropped() {
        let (tx, engine) = sync_channel(4);
        let (opener, rig) = gated();
        let mut a = AudioIn::with_opener(tx, opener);
        a.open(None);
        rig.entered.recv_timeout(GUARD).unwrap();
        a.close(); // while the opener is still running
        rig.gate.send(()).unwrap();
        rig.dropped
            .recv_timeout(GUARD)
            .expect("the stale stream was closed");
        assert!(a.opened().is_none());
        assert!(
            engine.try_recv().is_err(),
            "a superseded open is not announced"
        );
    }

    #[test]
    fn a_second_open_replaces_the_first_while_it_runs() {
        let (tx, engine) = sync_channel(4);
        let (opener, rig) = gated();
        let mut a = AudioIn::with_opener(tx, opener);
        a.open(None);
        rig.entered.recv_timeout(GUARD).unwrap();
        a.open(Some("other"));
        rig.gate.send(()).unwrap();
        rig.dropped.recv_timeout(GUARD).unwrap(); // the first stream
        rig.entered.recv_timeout(GUARD).unwrap(); // the second open starts
        rig.gate.send(()).unwrap();
        engine.recv_timeout(GUARD).unwrap();
        assert!(a.opened().unwrap().is_ok());
    }

    #[test]
    fn an_answer_that_arrived_before_a_close_is_stale() {
        let (tx, engine) = sync_channel(4);
        let (gate, hold) = channel();
        let (entered_tx, entered) = channel();
        let (dropped_tx, dropped) = channel();
        let (prod1, cons1) = RingBuffer::new(16);
        let (mut prod2, cons2) = RingBuffer::new(16);
        let mut rings = vec![cons2, cons1];
        let opener = move |_: Option<&str>| {
            entered_tx.send(()).unwrap();
            hold.recv().unwrap();
            Ok((
                Box::new(Stream(dropped_tx.clone())) as Box<dyn Any>,
                rings.pop().unwrap(),
                info(),
                Arc::new(AtomicU64::new(0)),
                Arc::new(AtomicBool::new(false)),
            ))
        };
        let mut a = AudioIn::with_opener(tx, opener);
        a.open(None);
        gate.send(()).unwrap();
        engine.recv_timeout(GUARD).unwrap(); // reply 1 is queued; not collected
        a.close();
        dropped.recv_timeout(GUARD).unwrap(); // stream 1 closed by the Close
        a.open(None);
        entered.recv_timeout(GUARD).unwrap(); // first open's `entered`
        entered.recv_timeout(GUARD).unwrap(); // second open started
        assert!(a.opened().is_none(), "reply 1 belongs to a closed request");
        gate.send(()).unwrap();
        engine.recv_timeout(GUARD).unwrap();
        assert!(a.opened().unwrap().is_ok());
        prod2.push(0.75).unwrap();
        drop(prod1);
        let mut buf = Vec::with_capacity(8);
        a.drain(&mut buf);
        assert_eq!(buf, [0.75], "ring 2, not the stale ring 1");
    }

    #[test]
    fn a_dead_audio_thread_still_answers_with_a_failure() {
        let (tx, engine) = sync_channel(1);
        let mut a = AudioIn::with_opener(tx, |_| Err(AudioError::NoDevice));
        a.requests = None; // as when the thread could not start
        a.open(None);
        assert!(matches!(engine.recv_timeout(GUARD), Ok(Input::AudioOpened)));
        assert_eq!(a.opened().unwrap().err(), Some(AudioError::Stream));
        assert!(a.opened().is_none());
    }

    #[test]
    fn samples_from_the_opened_ring_reach_drain() {
        let (tx, engine) = sync_channel(4);
        let (opener, mut rig) = gated();
        let mut a = AudioIn::with_opener(tx, opener);
        a.open(None);
        rig.gate.send(()).unwrap();
        engine.recv_timeout(GUARD).unwrap();
        a.opened().unwrap().unwrap();
        rig.prod.push(0.25).unwrap();
        rig.prod.push(0.5).unwrap();
        let mut buf = Vec::with_capacity(8);
        a.drain(&mut buf);
        assert_eq!(buf, [0.25, 0.5]);
        a.close();
        a.drain(&mut buf);
        assert_eq!(buf.len(), 2, "a closed capture drains nothing");
    }

    #[test]
    fn an_opener_error_is_reported_once() {
        let (tx, engine) = sync_channel(4);
        let mut a = AudioIn::with_opener(tx, |_| Err(AudioError::NoDevice));
        a.open(Some("x"));
        assert!(matches!(engine.recv_timeout(GUARD), Ok(Input::AudioOpened)));
        assert_eq!(a.opened().unwrap().err(), Some(AudioError::NoDevice));
        assert!(a.opened().is_none());
    }

    #[test]
    fn dropping_the_audio_in_ends_the_thread_and_closes_the_stream() {
        let (tx, engine) = sync_channel(4);
        let (opener, rig) = gated();
        let mut a = AudioIn::with_opener(tx, opener);
        a.open(None);
        rig.gate.send(()).unwrap();
        engine.recv_timeout(GUARD).unwrap();
        assert!(rig.dropped.try_recv().is_err());
        drop(a);
        rig.dropped.recv_timeout(GUARD).unwrap();
        // The thread's clone of the queue goes with it: the channel reports disconnected.
        assert!(matches!(
            engine.recv_timeout(GUARD),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}

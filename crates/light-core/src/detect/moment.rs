//! Per-beat features and the Rhythm / Calm / Build-up state machine.

use super::bands::HopFrame;
use crate::clock::Position;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "MomentName"))]
pub enum Moment {
    Rhythm,
    Calm,
    BuildUp,
}

/// Why the moment last changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Cause {
    Riser,
    Approach,
    /// Attack energy of a mid band rose bar over bar (`mid_flux`).
    Attacks,
    /// The count of hits in a mid band rose (`mid_hits`).
    Hits,
    Quiet,
    Teaser,
    Groove,
    KickDrop,
    HatsDrop,
    SlowReturn,
    Collapse,
    Timeout,
    SoftBreak,
    PhraseStart,
    Undo,
}

/// How close the Build-up evidence is, as of the last `on_beat`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Progress {
    /// Mean highs of the last closed bar.
    pub high_bar_db: Option<f32>,
    /// Bars at the end of the history that do not fall (within the tolerance), of the `riser_need_bars` needed.
    pub riser_bars: u8,
    pub riser_need_bars: u8,
    /// Rise over those bars, of `riser_need_db` needed.
    pub riser_rise_db: f32,
    pub riser_need_db: f32,
    pub riser_near_ref: bool,
    /// Bars of Calm so far (0 outside Calm), of `approach_need_bars`.
    pub approach_calm_bars: u8,
    pub approach_need_bars: u8,
    /// 4-beat highs over their reference (needs `approach_need_above_db`: the param) and their rise.
    pub approach_above_db: f32,
    pub approach_need_above_db: f32,
    pub approach_rise_db: f32,
    pub approach_need_rise_db: f32,
}

/// Thresholds are dB relative to references (medians of the last `history_beats` groove beats
/// recorded in Rhythm). Tuned on a labelled session: see `docs/detector-tuning.md`.
#[derive(Clone, Copy, Debug)]
pub struct DetectorParams {
    pub history_beats: usize,
    /// A beat whose kick and highs are both within this of their references joins the references.
    pub learn_db: f32,
    /// Kick this far below its reference counts as gone.
    pub calm_kick_db: f32,
    /// Highs this far below their reference count as gone.
    pub calm_high_db: f32,
    /// Quiet beats in a row for Rhythm -> Calm.
    pub calm_after_quiet: u32,
    /// Full beat: kick within this of its reference...
    pub back_db: f32,
    /// ...and highs within this. Also the slow-return window (4-beat means of both).
    pub near_db: f32,
    /// Sudden return: a band at least this far above the minimum of the previous 4 beats.
    pub jump_db: f32,
    /// Full beats after a kick jump -> Rhythm (a drop).
    pub rhythm_after_full: u32,
    /// Full beats after a highs-only jump -> Rhythm (hats back for a whole bar).
    pub hats_after_full: u32,
    /// Near beats in a row -> Rhythm without a jump (fade-in, quieter track; after a long break the groove
    /// reference can be stale, so six bars of a steady near groove are enough).
    pub slow_return_beats: u32,
    /// Rhythm -> Build-up: kick at least this far below its reference...
    pub groove_buildup_kick_db: f32,
    /// ...and highs at least this far above theirs, for 2 beats.
    pub groove_buildup_high_db: f32,
    /// Build-up -> Calm when the 4-beat highs mean stays this far below its value at entry.
    pub collapse_db: f32,
    /// Quiet also when the 4-beat means of kick and highs are both this far below references.
    pub thin_kick_db: f32,
    pub thin_high_db: f32,
    /// No change within this many beats of the last one (except Build-up -> Rhythm and a quick move on a
    /// phrase's beat 1 and its beat-2 confirm/undo, which `phrase_quick` makes at once).
    pub min_state_beats: u32,
    /// A full or near beat also needs the sub band within this of its reference: a drop brings the
    /// bass back, a filtered kick inside a break without bass is not the groove.
    pub sub_back_db: f32,
    /// A return to Rhythm that falls back to Calm within this many beats (a one-bar tease)...
    pub teaser_beats: u32,
    /// ...when the 4-beat mean kick deficit reaches this.
    pub teaser_kick_db: f32,
    /// Riser: the last `riser_bars` bar means (4 beats; clock bars with positions and `aligned_bars`) of highs rise monotonically...
    pub riser_bars: usize,
    /// ...by at least this from first to last...
    pub riser_db: f32,
    /// ...and the last is at most this far below the highs reference.
    pub riser_level_db: f32,
    /// A riser bar may sit this far under the highest bar before it.
    pub riser_tol_db: f32,
    /// Approach: after this many beats of Calm, the 4-beat highs mean is at least `approach_above_db`
    /// over the highs reference and `approach_rise_db` over its value `4 * approach_bars` beats ago.
    pub approach_calm_beats: u32,
    pub approach_above_db: f32,
    pub approach_rise_db: f32,
    pub approach_bars: usize,
    /// Build-up -> Calm needs this many beats in a row below the collapse level (a riser that pauses or
    /// changes texture for a bar or two keeps the tension: only four bars well under the entry level end it)...
    pub collapse_beats: u32,
    /// ...and after a collapse there is no Calm -> Build-up for this many beats.
    pub refractory_beats: u32,
    /// A Build-up is the last bars before a drop: one that lasts this many beats without a drop was the
    /// break itself -> Calm (and the refractory starts, as for a collapse).
    pub buildup_max_beats: u32,
    /// Soft break (`rules.soft_break`): the bar's mean kick deficit is at least `soft_kick_db`, sub at least
    /// `soft_sub_db`, while the highs stay within `soft_high_db` of their reference.
    pub soft_kick_db: f32,
    pub soft_sub_db: f32,
    pub soft_high_db: f32,
    /// `mid_flux`: a mid band's attack bars rise this much (dB), dipping at most `flux_tol_db`, ending within
    /// `flux_level_db` of the band's reference.
    pub flux_rise_db: f32,
    pub flux_tol_db: f32,
    pub flux_level_db: f32,
    /// `mid_hits` (hit density): see the 2026-11-22 spec.
    pub hit_k: f32,
    pub hit_gap_ms: f32,
    pub hit_bars: usize,
    pub hit_ratio: f32,
    pub hit_min_per_beat: f32,
    pub hit_tol: f32,
    /// Which clock-position rules apply (they need a position from `on_beat`).
    pub rules: PositionRules,
}

/// Which rules use the clock position of the closed beat.
#[allow(clippy::struct_excessive_bools)] // independent switches, one per rule
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionRules {
    pub phrase_quick: bool,
    pub bar_drop: bool,
    pub late_riser: bool,
    /// Three rising bars count anywhere in the phrase, not only in its second half.
    pub riser_any_three: bool,
    pub aligned_bars: bool,
    /// A phrase's first bar with the kick and sub down but the highs up is a Calm (no slow return).
    pub soft_break: bool,
    /// Attack energy of a mid band rising over bars is Build-up evidence (off in `ALL`: tuned on recordings first).
    pub mid_flux: bool,
    /// Hit density of a mid band rising is Build-up evidence (off in `ALL`).
    pub mid_hits: bool,
}

impl PositionRules {
    pub const ALL: Self = Self {
        phrase_quick: true,
        bar_drop: true,
        late_riser: true,
        riser_any_three: true,
        aligned_bars: true,
        soft_break: true,
        mid_flux: false,
        mid_hits: false,
    };
    pub const NONE: Self = Self {
        phrase_quick: false,
        bar_drop: false,
        late_riser: false,
        riser_any_three: false,
        aligned_bars: false,
        soft_break: false,
        mid_flux: false,
        mid_hits: false,
    };
}

impl Default for DetectorParams {
    fn default() -> Self {
        DetectorParams {
            history_beats: 64,
            learn_db: 16.0,
            calm_kick_db: 16.0,
            calm_high_db: 12.0,
            calm_after_quiet: 2,
            back_db: 4.0,
            near_db: 8.0,
            jump_db: 10.0,
            rhythm_after_full: 2,
            hats_after_full: 4,
            slow_return_beats: 24,
            groove_buildup_kick_db: 6.0,
            groove_buildup_high_db: 8.0,
            collapse_db: 8.0,
            thin_kick_db: 5.0,
            thin_high_db: 8.0,
            min_state_beats: 4,
            sub_back_db: 10.0,
            teaser_beats: 16,
            teaser_kick_db: 6.0,
            riser_bars: 4,
            riser_db: 5.0,
            riser_level_db: 6.0,
            riser_tol_db: 0.5,
            approach_calm_beats: 32,
            approach_above_db: 2.0,
            approach_rise_db: 2.0,
            approach_bars: 8,
            collapse_beats: 16,
            refractory_beats: 16,
            buildup_max_beats: 96,
            soft_kick_db: 5.0,
            soft_sub_db: 3.0,
            soft_high_db: 2.0,
            flux_rise_db: 4.0,
            flux_tol_db: 1.0,
            flux_level_db: 6.0,
            hit_k: 2.0,
            hit_gap_ms: 40.0,
            hit_bars: 2,
            hit_ratio: 2.0,
            hit_min_per_beat: 2.0,
            hit_tol: 0.5,
            rules: PositionRules::ALL,
        }
    }
}

/// Per-band (low to high mid) attack energy of the last beat in dB, its learned reference, and hit counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MidBeat {
    pub attack_db: [f32; 3],
    pub attack_ref_db: [f32; 3],
    pub hits: [u16; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatFeatures {
    pub kick_db: f32,
    pub sub_db: f32,
    pub high_db: f32,
    pub kick_ref_db: f32,
    pub sub_ref_db: f32,
    pub high_ref_db: f32,
}

/// Fixed-capacity ring of the most recent values (capacity set in `new`, never grows).
struct Ring {
    buf: Vec<f32>,
    head: usize,
    /// Explicit: `Vec::with_capacity` may reserve more than asked.
    cap: usize,
}

impl Ring {
    fn new(cap: usize) -> Ring {
        let cap = cap.max(1);
        Ring {
            buf: Vec::with_capacity(cap),
            head: 0,
            cap,
        }
    }

    fn push(&mut self, v: f32) {
        if self.buf.len() < self.cap {
            self.buf.push(v);
        } else {
            self.buf[self.head] = v;
            self.head = (self.head + 1) % self.buf.len();
        }
    }

    fn len(&self) -> usize {
        self.buf.len()
    }

    fn is_full(&self) -> bool {
        self.buf.len() == self.cap
    }

    /// `i`-th stored value, oldest first.
    fn get(&self, i: usize) -> f32 {
        self.buf[(self.head + i) % self.buf.len()]
    }

    /// Pushes the newest `cap` finite values of `vals`, clamped to `REF_DB_RANGE`.
    fn fill(&mut self, vals: &[f32]) {
        let ok = vals.iter().filter(|v| v.is_finite());
        let skip = ok.clone().count().saturating_sub(self.cap);
        for v in ok.skip(skip) {
            self.push(v.clamp(*REF_DB_RANGE.start(), *REF_DB_RANGE.end()));
        }
    }

    /// Keeps only the newest `n` values.
    fn keep_newest(&mut self, n: usize) {
        if self.len() > n {
            let vals: Vec<f32> = (self.len() - n..self.len()).map(|i| self.get(i)).collect();
            self.buf.clear();
            self.head = 0;
            for v in vals {
                self.push(v);
            }
        }
    }

    /// Median of the stored values; `scratch` has the same capacity as the ring.
    fn median(&self, scratch: &mut Vec<f32>) -> f32 {
        scratch.clear();
        scratch.extend_from_slice(&self.buf);
        scratch.sort_unstable_by(f32::total_cmp);
        let n = scratch.len();
        scratch[(n - 1) / 2].midpoint(scratch[n / 2])
    }
}

/// `20*log10(x + 1e-6)`, with non-finite or negative input treated as silence.
fn db(x: f32) -> f32 {
    let x = if x.is_finite() { x.max(0.0) } else { 0.0 };
    20.0 * (x + 1e-6).log10()
}

const REF_MIN_BEATS: usize = 8;

/// dB range a stored reference value may take (`db()` floors at -120).
pub const REF_DB_RANGE: std::ops::RangeInclusive<f32> = -130.0..=20.0;

/// The learned level references of a detector as per-beat dB values, oldest first.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LearnedRefs {
    pub kick: Vec<f32>,
    pub sub: Vec<f32>,
    pub high: Vec<f32>,
}
/// Pushes `v` into a shifting window (oldest first).
fn shift<const N: usize>(w: &mut [f32; N], v: f32) {
    w.rotate_left(1);
    w[N - 1] = v;
}

#[allow(clippy::struct_excessive_bools)] // independent flags of the beat state machine
pub struct MomentDetector {
    p: DetectorParams,
    moment: Moment,
    cause: Option<Cause>,
    progress: Progress,
    /// The cause `next_moment` gives a change.
    why: Option<Cause>,
    /// Sums of dB (kick, sub, high) and hop count since the last `on_beat`.
    sum: [f32; 3],
    hops: u32,
    kick_hist: Ring,
    sub_hist: Ring,
    high_hist: Ring,
    /// 4-beat highs means (`4 * approach_bars + 1`) and bar means of highs (`riser_bars`).
    high4_hist: Ring,
    bars: Ring,
    /// Bar means of the attack dB per mid band, closed together with `bars`.
    mid_bars: [Ring; 3],
    /// Learned attack references per mid band (same gate and length as `kick_hist`).
    att_hist: [Ring; 3],
    /// Sum of mid attacks since the last `on_beat`.
    mid_sum: [f32; 3],
    mid_last: MidBeat,
    /// Highs dB, the three attack dB and the three hit counts, summed over the partial bar.
    bar_sum: [f32; 7],
    /// Bar means of hits per beat per mid band, closed together with `bars`.
    hit_bars: [Ring; 3],
    hop_seconds: f32,
    /// Moving average of each band's attack (time constant 1 s), its blend per hop.
    hit_avg: [f32; 3],
    hit_alpha: f32,
    /// Hops since each band's last hit, the minimum between hits, and the hits since the last `on_beat`.
    hit_since: [u32; 3],
    hit_gap_hops: u32,
    hit_count: [u16; 3],
    /// Whether each band's attack reference has `REF_MIN_BEATS` learned beats.
    att_warm: [bool; 3],
    /// Whether the last `close_bar` closed a bar.
    bar_closed: bool,
    bar_beats: u32,
    /// The partial bar began with a clock position (a bar never mixes clocked and unclocked beats).
    bar_clocked: bool,
    /// Clock beat of the last beat added to the partial bar.
    bar_last_beat: u64,
    /// Whether three rising bars count at the last beat (see `riser`).
    riser_late: bool,
    since_return: u32,
    since_collapse: u32,
    collapse_run: u32,
    scratch: Vec<f32>,
    /// Raw kick dB of the last 4 beats and highs dB of the last 16, deficits (vs refs) of the last 4;
    /// oldest first, valid only for the last `beats` entries.
    kick_prev: [f32; 4],
    high_prev: [f32; 16],
    kick_def: [f32; 4],
    high_def: [f32; 4],
    beats: usize,
    quiet_run: u32,
    full_run: u32,
    near_run: u32,
    groove_run: u32,
    jump_kick: bool,
    jump_high: bool,
    /// 4-beat highs mean when the current Build-up began.
    entry_high: f32,
    in_state: u32,
    /// Clock beat and state of a quick entry on a phrase's first beat (`phrase_quick`): the very next
    /// clock beat confirms it or undoes it.
    quick: Option<(u64, Moment)>,
    /// `in_state` of the Rhythm a quick entry interrupted: an undo gives it back.
    quick_in_state: u32,
    /// Deficit sums (kick, sub, highs) of the beats of the phrase's bar 1, the count and the last clock beat.
    soft_sum: [f32; 3],
    soft_beats: u32,
    soft_last: u64,
    /// The Calm began as a soft break: no slow return, two full beats bring Rhythm back.
    soft: bool,
    /// Beats of this soft Calm whose texture still matches the soft break.
    soft_run: u32,
}

impl MomentDetector {
    /// `hop_seconds` only matters to the hit rule (`mid_hits`); the other features are running means
    /// per beat, so a beat of any length is covered.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a gap of a few hops
    pub fn new(params: DetectorParams, hop_seconds: f32) -> MomentDetector {
        let cap = params.history_beats.max(1);
        let hop_ok = hop_seconds.is_finite() && hop_seconds > 0.0;
        let hit_gap_hops = if hop_ok {
            (params.hit_gap_ms.max(0.0) / 1000.0 / hop_seconds).ceil() as u32
        } else {
            0
        };
        MomentDetector {
            p: params,
            moment: Moment::Rhythm,
            cause: None,
            progress: Progress::default(),
            why: None,
            sum: [0.0; 3],
            hops: 0,
            kick_hist: Ring::new(cap),
            sub_hist: Ring::new(cap),
            high_hist: Ring::new(cap),
            high4_hist: Ring::new(4 * params.approach_bars.max(1) + 1),
            bars: Ring::new(params.riser_bars),
            bar_sum: [0.0; 7],
            hit_bars: std::array::from_fn(|_| Ring::new(params.hit_bars.clamp(4, 16))),
            hop_seconds,
            hit_avg: [0.0; 3],
            hit_alpha: if hop_ok {
                1.0 - (-hop_seconds).exp()
            } else {
                0.0
            },
            hit_since: [u32::MAX; 3],
            hit_gap_hops,
            hit_count: [0; 3],
            att_warm: [false; 3],
            bar_closed: false,
            mid_bars: std::array::from_fn(|_| Ring::new(params.riser_bars)),
            att_hist: std::array::from_fn(|_| Ring::new(cap)),
            mid_sum: [0.0; 3],
            mid_last: MidBeat::default(),
            bar_beats: 0,
            bar_clocked: false,
            bar_last_beat: 0,
            riser_late: false,
            // The start of the track in Rhythm is not a return.
            since_return: u32::MAX,
            since_collapse: u32::MAX,
            collapse_run: 0,
            scratch: Vec::with_capacity(cap),
            kick_prev: [0.0; 4],
            high_prev: [0.0; 16],
            kick_def: [0.0; 4],
            high_def: [0.0; 4],
            beats: 0,
            quiet_run: 0,
            full_run: 0,
            near_run: 0,
            groove_run: 0,
            jump_kick: false,
            jump_high: false,
            entry_high: 0.0,
            in_state: params.min_state_beats,
            quick: None,
            quick_in_state: 0,
            soft_sum: [0.0; 3],
            soft_beats: 0,
            soft_last: 0,
            soft: false,
            soft_run: 0,
        }
    }

    pub fn push(&mut self, frame: HopFrame) {
        self.sum[0] += db(frame.kick);
        self.sum[1] += db(frame.sub);
        self.sum[2] += db(frame.high);
        for (s, a) in self.mid_sum.iter_mut().zip(frame.mid_attack) {
            *s += a;
        }
        for b in 0..3 {
            let a = frame.mid_attack[b];
            self.hit_since[b] = self.hit_since[b].saturating_add(1);
            // -60 dBFS: a quieter band is noise, whatever its attack.
            let hit = a > (self.p.hit_k * self.hit_avg[b]).max(0.05)
                && frame.mids[b] >= 1e-3
                && self.hit_since[b] >= self.hit_gap_hops;
            if hit {
                self.hit_count[b] = self.hit_count[b].saturating_add(1);
                self.hit_since[b] = 0;
            }
            self.hit_avg[b] += self.hit_alpha * (a - self.hit_avg[b]);
        }
        self.hops = self.hops.saturating_add(1);
    }

    /// Attack energy and hits of the last beat (`MidBeat::default()` before the first).
    #[must_use]
    pub fn mid_beat(&self) -> MidBeat {
        self.mid_last
    }

    #[must_use]
    pub fn moment(&self) -> Moment {
        self.moment
    }

    /// Evidence progress as of the last `on_beat`.
    #[must_use]
    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Cause of the last change of moment (`None` before any).
    #[must_use]
    pub fn cause(&self) -> Option<Cause> {
        self.cause
    }

    /// Changes the Calm and riser thresholds live; learned references, bar history and state stay.
    pub fn set_thresholds(&mut self, calm_kick_db: f32, calm_high_db: f32, riser_db: f32) {
        self.p.calm_kick_db = calm_kick_db;
        self.p.calm_high_db = calm_high_db;
        self.p.riser_db = riser_db;
    }

    pub fn reset(&mut self) {
        *self = MomentDetector::new(self.p, self.hop_seconds);
    }

    /// The three reference rings, oldest value first.
    #[must_use]
    pub fn export_refs(&self) -> LearnedRefs {
        let (lo, hi) = (*REF_DB_RANGE.start(), *REF_DB_RANGE.end());
        let ring = |r: &Ring| (0..r.len()).map(|i| r.get(i).clamp(lo, hi)).collect();
        LearnedRefs {
            kick: ring(&self.kick_hist),
            sub: ring(&self.sub_hist),
            high: ring(&self.high_hist),
        }
    }

    /// `reset()`, then fills the rings with the newest `history_beats` finite values clamped to
    /// `REF_DB_RANGE`, cut to the shortest ring. The moment is Rhythm, and references are warm once there are `REF_MIN_BEATS`.
    pub fn import_refs(&mut self, r: &LearnedRefs) {
        self.reset();
        self.kick_hist.fill(&r.kick);
        self.sub_hist.fill(&r.sub);
        self.high_hist.fill(&r.high);
        // The three rings grow together; `on_beat` takes medians of all of them.
        let n = self
            .kick_hist
            .len()
            .min(self.sub_hist.len())
            .min(self.high_hist.len());
        for h in [&mut self.kick_hist, &mut self.sub_hist, &mut self.high_hist] {
            h.keep_newest(n);
        }
    }

    /// Adds this beat (highs and the mid attacks of `mid_last`) to the current bars; true when they close.
    /// With positions and `aligned_bars` a bar closes on the clock's beat 4; without, every 4 beats. A bar
    /// that began before the detector, after a gap or with a different clock state never counts.
    fn close_bar(&mut self, high_db: f32, closed: Option<Position>) -> bool {
        let clock = closed.filter(|_| self.p.rules.aligned_bars);
        let r = self.p.rules;
        let second_half = closed.is_some_and(|c| c.bar_in_phrase > c.phrase_bars / 2);
        self.riser_late = closed.is_some() && r.riser_any_three || r.late_riser && second_half;
        self.bar_closed = false;
        let gap = clock.is_some_and(|c| c.beat != self.bar_last_beat.wrapping_add(1));
        if clock.is_some_and(|c| c.beat_in_bar == 1) || clock.is_some() != self.bar_clocked || gap {
            self.bar_sum = [0.0; 7];
            self.bar_beats = 0;
            self.bar_clocked = clock.is_some();
        }
        let m = self.mid_last;
        let vals = std::iter::once(high_db)
            .chain(m.attack_db)
            .chain(m.hits.map(f32::from));
        for (s, v) in self.bar_sum.iter_mut().zip(vals) {
            *s += v;
        }
        self.bar_beats += 1;
        if let Some(c) = clock {
            self.bar_last_beat = c.beat;
            if c.beat_in_bar != 4 {
                return false;
            }
            if self.bar_beats != 4 {
                self.bar_sum = [0.0; 7];
                self.bar_beats = 0;
                return false;
            }
        } else if self.bar_beats < 4 {
            return false;
        }
        self.bars.push(self.bar_sum[0] / 4.0);
        for (ring, s) in self.mid_bars.iter_mut().zip(&self.bar_sum[1..4]) {
            ring.push(s / 4.0);
        }
        for (ring, s) in self.hit_bars.iter_mut().zip(&self.bar_sum[4..]) {
            ring.push(s / 4.0);
        }
        self.bar_sum = [0.0; 7];
        self.bar_beats = 0;
        self.bar_closed = true;
        true
    }

    /// Closes the bars (`close_bar`); when one closes, tells whether the last `riser_bars` bar means of
    /// highs form a riser. In a phrase's second half 3 rising bars also suffice. `late_riser` alone
    /// (`--rules riser`) depends on the phase of the 4-beat counter, since bars are then not clock-aligned.
    fn riser(&mut self, high_db: f32, high_ref_db: f32, closed: Option<Position>) -> Option<Cause> {
        if !self.close_bar(high_db, closed) {
            return None;
        }
        let (rise, tol, level) = (self.p.riser_db, self.p.riser_tol_db, self.p.riser_level_db);
        self.rising_any(&self.bars, high_ref_db, rise, tol, level)
            .then_some(Cause::Riser)
    }

    /// The last bars of `ring` (all of them, or one fewer when `riser_late`) rise by `rise_db`.
    fn rising_any(&self, ring: &Ring, reference: f32, rise_db: f32, tol: f32, level: f32) -> bool {
        let n = ring.cap;
        let at =
            |k: usize| ring.len() >= k && Self::rising(ring, k, reference, rise_db, tol, level);
        at(n) || (self.riser_late && n > 1 && at(n - 1))
    }

    /// Attack energy of some mid band rose over the bars just closed (`mid_flux`).
    fn attacks(&self, refs: [f32; 3]) -> bool {
        let p = &self.p;
        self.bar_closed
            && p.rules.mid_flux
            && (0..3).any(|b| {
                self.att_warm[b]
                    && self.rising_any(
                        &self.mid_bars[b],
                        refs[b],
                        p.flux_rise_db,
                        p.flux_tol_db,
                        p.flux_level_db,
                    )
            })
    }

    /// The hits per beat of some mid band rose over the last `hit_bars` bars (`mid_hits`): no bar-to-bar
    /// drop beyond `hit_tol`, the last bar at least `hit_ratio` times the first and `hit_min_per_beat`.
    fn hits(&self) -> bool {
        let p = &self.p;
        let n = p.hit_bars.clamp(2, self.hit_bars[0].cap);
        self.bar_closed
            && p.rules.mid_hits
            && (0..3).any(|b| {
                let r = &self.hit_bars[b];
                if !self.att_warm[b] || r.len() < n {
                    return false;
                }
                let v = |i: usize| r.get(r.len() - n + i);
                let (first, last) = (v(0), v(n - 1));
                (1..n).all(|i| v(i) >= v(i - 1) - p.hit_tol)
                    && last >= p.hit_ratio * first
                    && last >= p.hit_min_per_beat
            })
    }

    /// Fills `progress` after this beat's evidence rules ran; the rules read it back (`approach`).
    fn update_progress(&mut self, high4: f32, high_ref_db: f32) {
        let p = self.p;
        let last = self.bars.len().checked_sub(1);
        let u8c = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        let cap = self.bars.cap;
        let need = if self.riser_late && cap > 1 {
            cap - 1
        } else {
            cap
        };
        let (riser_bars, riser_rise_db) = Self::climb(&self.bars, need, self.p.riser_tol_db);
        let calm = self.moment == Moment::Calm;
        let need_beats = p.approach_calm_beats;
        let need_bars = need_beats.div_ceil(4) as usize;
        // Rounded so that "calm bars reach the need" is exactly "the beats reach the need".
        let calm_bars = if self.in_state >= need_beats {
            need_bars
        } else {
            (self.in_state as usize / 4).min(need_bars.saturating_sub(1))
        };
        self.progress = Progress {
            high_bar_db: last.map(|i| self.bars.get(i)),
            riser_bars: u8c(riser_bars),
            riser_need_bars: u8c(need),
            riser_rise_db,
            riser_need_db: p.riser_db,
            riser_near_ref: last
                .is_some_and(|i| self.bars.get(i) >= high_ref_db - p.riser_level_db),
            approach_calm_bars: if calm { u8c(calm_bars) } else { 0 },
            approach_need_bars: u8c(need_bars),
            approach_above_db: high4 - high_ref_db,
            approach_need_above_db: p.approach_above_db,
            approach_rise_db: if self.high4_hist.is_full() {
                high4 - self.high4_hist.get(0)
            } else {
                0.0
            },
            approach_need_rise_db: p.approach_rise_db,
        };
    }

    /// The longest run (at most `n` bars of `ring`) at the end of the history that never falls more than
    /// `tol` under its running top, and its rise.
    fn climb(ring: &Ring, n: usize, tol: f32) -> (usize, f32) {
        let len = ring.len();
        let mut best = (0, 0.0);
        for k in 1..=n.min(len) {
            let from = len - k;
            let first = ring.get(from);
            let mut top = first;
            for i in from + 1..len {
                if ring.get(i) < top - tol {
                    return best;
                }
                top = top.max(ring.get(i));
            }
            best = (k, ring.get(len - 1) - first);
        }
        best
    }

    /// The last `n` bar means of `ring` rise monotonically (within `tol`) by `rise_db`, ending within
    /// `level` of the reference.
    fn rising(ring: &Ring, n: usize, reference: f32, rise_db: f32, tol: f32, level: f32) -> bool {
        let (k, rise) = Self::climb(ring, n, tol);
        k == n && rise >= rise_db && ring.get(ring.len() - 1) >= reference - level
    }

    /// The state after this beat; `self.why` says why it changed. `evidence`: what a riser or an approach
    /// found (used only from Calm).
    fn next_moment(&mut self, evidence: Option<Cause>, high4: f32, bar_drop: bool) -> Moment {
        let p = self.p;
        self.why = None;
        self.in_state = self.in_state.saturating_add(1);
        self.since_return = self.since_return.saturating_add(1);
        self.since_collapse = self.since_collapse.saturating_add(1);
        let may = self.in_state >= p.min_state_beats;
        let drop_cause = if self.jump_kick && self.full_run >= p.rhythm_after_full {
            Some(Cause::KickDrop)
        } else if self.jump_high && self.full_run >= p.hats_after_full {
            Some(Cause::HatsDrop)
        } else if (!self.soft && self.near_run >= p.slow_return_beats)
            || (self.soft && self.full_run >= p.rhythm_after_full)
        {
            Some(Cause::SlowReturn)
        } else {
            None
        };
        let drop = drop_cause.is_some();
        match self.moment {
            Moment::Rhythm => {
                // A one-bar tease: the return does not hold.
                let teaser = self.since_return <= p.teaser_beats
                    && self.beats >= 4
                    && self.kick_def.iter().sum::<f32>() / 4.0 <= -p.teaser_kick_db;
                if may && (self.quiet_run >= p.calm_after_quiet || teaser) {
                    self.why = Some(if self.quiet_run >= p.calm_after_quiet {
                        Cause::Quiet
                    } else {
                        Cause::Teaser
                    });
                    Moment::Calm
                } else if may && self.groove_run >= 2 {
                    self.why = Some(Cause::Groove);
                    Moment::BuildUp
                } else {
                    Moment::Rhythm
                }
            }
            Moment::Calm if may && drop => {
                self.why = drop_cause;
                Moment::Rhythm
            }
            Moment::Calm
                if may && evidence.is_some() && self.since_collapse >= p.refractory_beats =>
            {
                self.why = evidence;
                Moment::BuildUp
            }
            Moment::Calm => Moment::Calm,
            // The drop is exempt from `min_state_beats`.
            Moment::BuildUp if drop || (bar_drop && self.jump_kick) => {
                self.why = drop_cause.or(Some(Cause::KickDrop));
                Moment::Rhythm
            }
            Moment::BuildUp => {
                let low = high4 < self.entry_high - p.collapse_db;
                self.collapse_run = if low { self.collapse_run + 1 } else { 0 };
                // A collapse, or a Build-up that outlasted `buildup_max_beats`: Calm and the refractory.
                if (may && self.collapse_run >= p.collapse_beats)
                    || self.in_state >= p.buildup_max_beats
                {
                    self.since_collapse = 0;
                    self.why = Some(if self.in_state >= p.buildup_max_beats {
                        Cause::Timeout
                    } else {
                        Cause::Collapse
                    });
                    Moment::Calm
                } else {
                    Moment::BuildUp
                }
            }
        }
    }

    /// `phrase_quick`: from Rhythm, a phrase's first beat without kick is Calm (or a groove build-up is
    /// Build-up) at once; the next clock beat confirms it or undoes it. `[quiet, full, groove_up]`.
    /// Returns the moment and whether it is an undo to Rhythm (not a return: it must not arm the teaser).
    fn quick_move(
        &mut self,
        next: Moment,
        closed: Option<Position>,
        [quiet, full, up]: [bool; 3],
    ) -> (Moment, bool) {
        if let Some((entry, was)) = self.quick.take() {
            if closed.is_none_or(|c| c.beat != entry + 1) {
                return (next, false);
            }
            let build = up && !quiet;
            let to = match was {
                Moment::Calm if quiet => Moment::Calm,
                Moment::Calm
                    if !full && build && self.since_collapse >= self.p.refractory_beats =>
                {
                    Moment::BuildUp
                }
                Moment::BuildUp if build => Moment::BuildUp,
                Moment::BuildUp if quiet => Moment::Calm,
                _ => Moment::Rhythm,
            };
            // Confirmed: the normal rules carry on.
            return if to == was {
                (next, false)
            } else {
                self.why = Some(match to {
                    Moment::Rhythm => Cause::Undo,
                    Moment::Calm => Cause::Quiet,
                    Moment::BuildUp => Cause::Groove,
                });
                (to, to == Moment::Rhythm)
            };
        }
        if next == Moment::Rhythm
            && self.moment == Moment::Rhythm
            && let Some(c) = closed.filter(Position::is_phrase_start)
        {
            let to = if quiet {
                Moment::Calm
            } else if up {
                Moment::BuildUp
            } else {
                return (next, false);
            };
            self.why = Some(Cause::PhraseStart);
            self.quick = Some((c.beat, to));
            self.quick_in_state = self.in_state;
            return (to, false);
        }
        (next, false)
    }

    /// Adds this beat's deficits to the phrase's bar 1; on its beat 4, with all four beats clocked and
    /// consecutive, tells whether the bar is a soft break (kick and sub down, highs not).
    #[allow(clippy::cast_precision_loss)]
    fn soft_bar(&mut self, closed: Option<Position>, [kd, sd, hd]: [f32; 3]) -> bool {
        let Some(c) = closed.filter(|c| c.bar_in_phrase == 1) else {
            self.soft_beats = 0;
            return false;
        };
        if c.beat_in_bar == 1 || c.beat != self.soft_last.wrapping_add(1) {
            self.soft_sum = [0.0; 3];
            self.soft_beats = 0;
        }
        self.soft_last = c.beat;
        if self.soft_beats != u32::from(c.beat_in_bar) - 1 {
            self.soft_beats = 0; // began mid-bar: never counts
            return false;
        }
        for (acc, v) in self.soft_sum.iter_mut().zip([kd, sd, hd]) {
            *acc += v;
        }
        self.soft_beats += 1;
        if c.beat_in_bar != 4 {
            return false;
        }
        let [kick, sub, high] = self.soft_sum.map(|x| x / 4.0);
        let p = &self.p;
        kick <= -p.soft_kick_db && sub <= -p.soft_sub_db && high >= -p.soft_high_db
    }

    /// Closes the beat that started at the previous call.
    #[allow(
        clippy::cast_precision_loss,
        clippy::similar_names,
        clippy::too_many_lines
    )] // hop counts are tiny; one pass over the beat's rules
    pub fn on_beat(&mut self, closed: Option<Position>) -> (Moment, Option<BeatFeatures>) {
        if self.hops == 0 {
            self.quick = None;
            return (self.moment, None);
        }
        let hops = self.hops as f32;
        let [kick_db, sub_db, high_db] = self.sum.map(|sum| sum / hops);
        let attack_db = self.mid_sum.map(|sum| db(sum / hops));
        self.sum = [0.0; 3];
        self.mid_sum = [0.0; 3];
        self.hops = 0;

        let (kick_ref_db, sub_ref_db, high_ref_db) = if self.kick_hist.buf.len() < REF_MIN_BEATS {
            (kick_db, sub_db, high_db)
        } else {
            (
                self.kick_hist.median(&mut self.scratch),
                self.sub_hist.median(&mut self.scratch),
                self.high_hist.median(&mut self.scratch),
            )
        };
        self.att_warm = std::array::from_fn(|b| self.att_hist[b].len() >= REF_MIN_BEATS);
        let attack_ref_db = std::array::from_fn(|b| {
            if self.att_warm[b] {
                self.att_hist[b].median(&mut self.scratch)
            } else {
                attack_db[b]
            }
        });
        self.mid_last = MidBeat {
            attack_db,
            attack_ref_db,
            hits: std::mem::take(&mut self.hit_count),
        };
        let p = self.p;
        let (kd, sd, hd) = (
            kick_db - kick_ref_db,
            sub_db - sub_ref_db,
            high_db - high_ref_db,
        );
        let n = self.beats; // beats before this one
        let mean = |s: &[f32]| s.iter().sum::<f32>() / s.len() as f32;

        // Quiet: kick gone, or highs gone while the kick is not full (a drop without hats is still a
        // groove while the kick pumps; a break where bass fills the kick band has a weaker kick band).
        let mut quiet = kd < -p.calm_kick_db || (hd < -p.calm_high_db && kd < -p.back_db);
        if n >= 4 {
            let k4 = (self.kick_def[1..].iter().sum::<f32>() + kd) / 4.0;
            let h4 = (self.high_def[1..].iter().sum::<f32>() + hd) / 4.0;
            quiet = quiet || (k4 <= -p.thin_kick_db && h4 <= -p.thin_high_db);
        }
        self.quiet_run = if quiet { self.quiet_run + 1 } else { 0 };

        let full = kd >= -p.back_db && hd >= -p.near_db && sd >= -p.sub_back_db;
        // A groove Build-up's kick may duck only `groove_buildup_kick_db`: a rise that big back to full is its
        // drop. Only there: a Build-up from Calm has no kick, and a kick roll in it is not a drop.
        // `cause` is the entry cause while in Build-up (both causes enter it only on `groove_up` beats).
        let groove_buildup = self.moment == Moment::BuildUp
            && matches!(self.cause, Some(Cause::Groove | Cause::PhraseStart));
        let kick_jump = if groove_buildup {
            p.jump_db.min(p.groove_buildup_kick_db)
        } else {
            p.jump_db
        };
        let rise_kick = n >= 4 && kick_db - min_of(&self.kick_prev) >= kick_jump;
        let rise_high = n >= 4 && high_db - min_of(&self.high_prev[12..]) >= p.jump_db;
        if full {
            self.full_run += 1;
            self.jump_kick |= rise_kick;
            self.jump_high |= rise_high;
        } else {
            self.full_run = 0;
            self.jump_kick = false;
            self.jump_high = false;
        }

        shift(&mut self.kick_def, kd);
        shift(&mut self.high_def, hd);
        self.beats = n.saturating_add(1);
        let groove_up = kd <= -p.groove_buildup_kick_db && hd >= p.groove_buildup_high_db;
        // A Build-up's own texture (kick ducked, highs up) can sit near the references: not a return.
        let near = self.beats >= 4
            && !(groove_up && self.moment == Moment::BuildUp)
            && mean(&self.kick_def) >= -p.near_db
            && mean(&self.high_def) >= -p.near_db
            && sd >= -p.sub_back_db;
        self.near_run = if near { self.near_run + 1 } else { 0 };

        shift(&mut self.kick_prev, kick_db);
        shift(&mut self.high_prev, high_db);
        let valid = self.beats.min(4);
        let high4 = mean(&self.high_prev[16 - valid..]);
        self.high4_hist.push(high4);

        // Build-up evidence (used only from Calm). Bars close on clock beat 4 with positions and
        // `aligned_bars`, else every 4 beats from the first beat.
        let riser = self.riser(high_db, high_ref_db, closed);
        let attacks = self.attacks(attack_ref_db).then_some(Cause::Attacks);
        let hits = self.hits().then_some(Cause::Hits);
        self.update_progress(high4, high_ref_db);
        let g = self.progress;
        let approach = self.moment == Moment::Calm
            && g.approach_calm_bars >= g.approach_need_bars
            && self.high4_hist.is_full()
            && g.approach_above_db >= g.approach_need_above_db
            && g.approach_rise_db >= g.approach_need_rise_db;
        self.groove_run = if groove_up { self.groove_run + 1 } else { 0 };

        // A full beat with a kick jump on a bar's beat 1 is already the drop (`full_run >= 1` holds
        // whenever `jump_kick` is set).
        let bar_drop = p.rules.bar_drop && closed.is_some_and(|c| c.beat_in_bar == 1);
        let mut next = self.next_moment(
            riser
                .or(approach.then_some(Cause::Approach))
                .or(attacks)
                .or(hits),
            high4,
            bar_drop,
        );
        let mut undo = false;
        if p.rules.phrase_quick {
            (next, undo) = self.quick_move(next, closed, [quiet, full, groove_up]);
        }

        let soft = p.rules.soft_break
            && self.soft_bar(closed, [kd, sd, hd])
            && self.moment == Moment::Rhythm
            && self.in_state >= p.min_state_beats
            && next == Moment::Rhythm;
        if soft {
            next = Moment::Calm;
            self.why = Some(Cause::SoftBreak);
        }
        // A soft Calm whose texture outlasts two phrases is the new level, not a break: back to Rhythm
        // with fresh references (a real quiet break resets the run and never ends this way).
        let mut relearn = false;
        if self.soft && self.moment == Moment::Calm && next == Moment::Calm {
            // Only a beat that really breaks the texture resets the run: quiet, highs down, or full.
            let broken = quiet || hd < -p.soft_high_db || full;
            self.soft_run = if broken { 0 } else { self.soft_run + 1 };
            let limit = closed.map_or(64, |c| 8 * u32::from(c.phrase_bars));
            if self.soft_run >= limit {
                (next, relearn) = (Moment::Rhythm, true);
                self.why = Some(Cause::Timeout);
            }
        }

        if self.moment == Moment::Rhythm && kd >= -p.learn_db && hd >= -p.learn_db {
            self.kick_hist.push(kick_db);
            self.sub_hist.push(sub_db);
            self.high_hist.push(high_db);
            for (h, v) in self.att_hist.iter_mut().zip(attack_db) {
                h.push(v);
            }
        }
        if next != self.moment {
            if next == Moment::BuildUp {
                self.entry_high = high4;
                self.collapse_run = 0;
            }
            if next == Moment::Rhythm && !undo {
                self.since_return = 0;
            }
            self.moment = next;
            self.cause = self.why;
            self.soft = soft;
            self.soft_run = 0;
            if relearn {
                for h in [&mut self.kick_hist, &mut self.sub_hist, &mut self.high_hist]
                    .into_iter()
                    .chain(self.att_hist.iter_mut())
                {
                    h.buf.clear();
                    h.head = 0;
                }
            }
            // An undone quick move never happened: the Rhythm it interrupted keeps its age.
            self.in_state = if undo { self.quick_in_state + 1 } else { 0 };
            self.near_run = 0;
        }
        (
            self.moment,
            Some(BeatFeatures {
                kick_db,
                sub_db,
                high_db,
                kick_ref_db,
                sub_ref_db,
                high_ref_db,
            }),
        )
    }
}

fn min_of(w: &[f32]) -> f32 {
    w.iter().copied().fold(f32::MAX, f32::min)
}

#[cfg(test)]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // test signal generation
mod tests {
    use super::*;
    use crate::clock::PhraseBars;

    /// A detector after `n` groove beats (same signal as `groove_at`).
    fn trained(n: usize) -> (MomentDetector, BandAnalyzer) {
        let lens = beats(128.0, n);
        let sig = synth(&lens, |_| true, |_| true, |_| 1.0);
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(DetectorParams::default(), a.hop_len() as f32 / FS as f32);
        let mut pos = 0;
        for (i, &len) in lens.iter().enumerate() {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            d.on_beat(Some(Position::at(i as u64, false, PhraseBars::Eight)));
        }
        (d, a)
    }

    #[test]
    fn refs_round_trip() {
        let (mut orig, mut a) = trained(80);
        let refs = orig.export_refs();
        assert_eq!(
            (refs.kick.len(), refs.sub.len(), refs.high.len()),
            (64, 64, 64)
        );
        let mut fresh =
            MomentDetector::new(DetectorParams::default(), a.hop_len() as f32 / FS as f32);
        fresh.import_refs(&refs);
        assert_eq!(fresh.export_refs(), refs);
        assert_eq!(fresh.moment(), Moment::Rhythm);
        let beat = synth(&beats(128.0, 1), |_| true, |_| true, |_| 1.0);
        for d in [&mut orig, &mut fresh] {
            a.process(&beat, &mut |f| d.push(f));
        }
        let at = Some(Position::at(80, false, PhraseBars::Eight));
        let kick_ref = |d: &mut MomentDetector| d.on_beat(at).1.map(|f| f.kick_ref_db);
        let (o, f) = (kick_ref(&mut orig), kick_ref(&mut fresh));
        assert!(o.is_some());
        assert_eq!(o, f);
    }

    #[test]
    fn import_with_empty_sub_and_high_never_panics_on_beat() {
        let mut d = MomentDetector::new(DetectorParams::default(), 0.0058);
        d.import_refs(&LearnedRefs {
            kick: vec![-20.0; 64],
            sub: vec![],
            high: vec![],
        });
        let e = d.export_refs();
        assert_eq!((e.kick.len(), e.sub.len(), e.high.len()), (0, 0, 0));
        let mut a = BandAnalyzer::new(FS);
        let beat = synth(&beats(128.0, 1), |_| true, |_| true, |_| 1.0);
        for i in 0..10 {
            a.process(&beat, &mut |f| d.push(f));
            d.on_beat(Some(Position::at(i, false, PhraseBars::Eight)));
        }
    }

    #[test]
    fn export_clamps_to_ref_range() {
        let mut d = MomentDetector::new(DetectorParams::default(), 0.0058);
        d.kick_hist.push(500.0);
        d.sub_hist.push(-500.0);
        d.high_hist.push(-20.0);
        let e = d.export_refs();
        assert_eq!(
            (e.kick, e.sub, e.high),
            (vec![20.0], vec![-130.0], vec![-20.0])
        );
    }

    #[test]
    fn import_bounds_values() {
        let mut d = MomentDetector::new(DetectorParams::default(), 0.0058);
        let mut kick = vec![f32::NAN, f32::INFINITY, -500.0, f32::NEG_INFINITY];
        kick.extend((0..100).map(|i| i as f32 / 10.0));
        let mut sub = vec![-500.0, f32::NAN];
        sub.extend((0..70).map(|i| i as f32 / 10.0));
        let r = LearnedRefs {
            kick,
            sub,
            high: vec![f32::NAN, 500.0, 1.0],
        };
        d.import_refs(&r);
        let e = d.export_refs();
        // Rings are cut to the shortest (2 finite highs), newest values kept.
        assert_eq!(e.kick, vec![9.8, 9.9]);
        assert_eq!(e.sub, vec![6.8, 6.9]);
        assert_eq!(e.high, vec![20.0, 1.0]);
    }

    #[test]
    fn ring_keeps_at_most_its_capacity() {
        let mut r = Ring::new(4);
        for i in 0..10_u8 {
            r.push(f32::from(i));
        }
        assert_eq!(r.buf.len(), 4);
        let mut scratch = Vec::with_capacity(4);
        assert!((r.median(&mut scratch) - 7.5).abs() < 1e-6);
    }
    use crate::detect::bands::BandAnalyzer;

    const FS: u32 = 48_000;
    type Out = Vec<(Moment, Option<BeatFeatures>)>;

    /// Kick: 80 Hz punch over a sustained floor. Sub: steady 25 Hz. Hats: noise, 2 per beat.
    /// `high_db(k)` scales the hats of beat `k`.
    fn synth(
        lens: &[usize],
        kick: impl Fn(usize) -> bool,
        sub: impl Fn(usize) -> bool,
        high_db: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        synth_gain(lens, |k| if kick(k) { 1.0 } else { 0.0 }, sub, high_db)
    }

    /// Like `synth` with a linear kick gain per beat (0 = no kick).
    fn synth_gain(
        lens: &[usize],
        kick: impl Fn(usize) -> f32,
        sub: impl Fn(usize) -> bool,
        high_db: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        synth_hz(lens, kick, 80.0, sub, high_db)
    }

    /// Like `synth_gain` with the kick's pitch: at 115 Hz the kick still sits in the kick band
    /// but the sub band (below 60 Hz) barely sees it, so a bass note is the only sub energy.
    fn synth_hz(
        lens: &[usize],
        kick: impl Fn(usize) -> f32,
        kick_hz: f32,
        sub: impl Fn(usize) -> bool,
        high_db: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        synth_sub(
            lens,
            kick,
            kick_hz,
            |k| if sub(k) { 1.0 } else { 0.0 },
            high_db,
        )
    }

    /// Like `synth_hz` with a linear sub gain per beat (1 = the usual sub, 0 = none).
    fn synth_sub(
        lens: &[usize],
        kick: impl Fn(usize) -> f32,
        kick_hz: f32,
        sub: impl Fn(usize) -> f32,
        high_db: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        let (fs, tau) = (FS as f32, std::f32::consts::TAU);
        let (mut seed, mut g, mut out) = (1_u32, 0_usize, Vec::new());
        for (k, &len) in lens.iter().enumerate() {
            let hats = 10_f32.powf(high_db(k) / 20.0);
            for i in 0..len {
                let t = i as f32 / fs;
                let th = (i % (len / 2)) as f32 / fs;
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = f32::from((seed >> 16) as u16) / 32_768.0 - 1.0;
                let mut x = 0.3 * hats * (0.1 + 0.9 * (-th / 0.04).exp()) * noise;
                if kick(k) > 0.0 {
                    x += kick(k) * 0.8 * (0.1 + 0.9 * (-t / 0.1).exp()) * (tau * kick_hz * t).sin();
                }
                if sub(k) > 0.0 {
                    x += sub(k) * 0.05 * (tau * 25.0 * g as f32 / fs).sin();
                }
                g += 1;
                out.push(x);
            }
        }
        out
    }

    fn beats(bpm: f32, n: usize) -> Vec<usize> {
        vec![(60.0 / bpm * FS as f32).round() as usize; n]
    }

    /// One result per beat: the call that closes beat `k` is `out[k]`.
    fn drive(sig: &[f32], lens: &[usize]) -> Out {
        drive_with(sig, lens, DetectorParams::default(), |_| None)
    }

    fn drive_with(
        sig: &[f32],
        lens: &[usize],
        params: DetectorParams,
        closed: impl Fn(usize) -> Option<Position>,
    ) -> Out {
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(params, a.hop_len() as f32 / FS as f32);
        let mut pos = 0;
        lens.iter()
            .enumerate()
            .map(|(i, &len)| {
                a.process(&sig[pos..pos + len], &mut |f| d.push(f));
                pos += len;
                d.on_beat(closed(i))
            })
            .collect()
    }

    /// Like `drive`, but each closed beat `i` carries its clock position (phrase start at beat 0, rules on),
    /// as the engine passes it.
    fn drive_at(sig: &[f32], lens: &[usize]) -> Out {
        drive_with(sig, lens, DetectorParams::default(), |i| {
            Some(Position::at(i as u64, false, PhraseBars::Eight))
        })
    }

    fn groove_at(n: usize, kick: impl Fn(usize) -> bool, high: impl Fn(usize) -> f32) -> Out {
        let lens = beats(128.0, n);
        drive_at(&synth(&lens, kick, |_| true, high), &lens)
    }

    fn moments(o: &Out) -> Vec<Moment> {
        o.iter().map(|r| r.0).collect()
    }

    fn all_finite(o: &Out) -> bool {
        o.iter().filter_map(|r| r.1).all(|f| {
            [
                f.kick_db,
                f.sub_db,
                f.high_db,
                f.kick_ref_db,
                f.sub_ref_db,
                f.high_ref_db,
            ]
            .iter()
            .all(|v| v.is_finite())
        })
    }

    fn groove(n: usize, kick: impl Fn(usize) -> bool, high: impl Fn(usize) -> f32) -> Out {
        let lens = beats(128.0, n);
        drive(&synth(&lens, kick, |_| true, high), &lens)
    }

    #[test]
    fn no_position_matches_rules_off() {
        let lens = beats(128.0, 96);
        let kick = |k: usize| !(32..72).contains(&k);
        let sig = synth(&lens, kick, |_| true, riser_hats(0.0));
        let params = DetectorParams {
            rules: PositionRules::NONE,
            ..DetectorParams::default()
        };
        let with_pos = drive_with(&sig, &lens, params, |i| {
            Some(Position::at(i as u64, false, PhraseBars::Eight))
        });
        let without = drive(&sig, &lens);
        assert_eq!(moments(&with_pos), moments(&without));
        assert!(moments(&without).contains(&Moment::BuildUp));
    }

    /// Runs `n` flat beats whose highs are `k` dB, closing beat `i` at clock beat `start + i`.
    fn bars_after(n: usize, start: u64, params: DetectorParams) -> (Vec<f32>, Out) {
        let lens = beats(128.0, n);
        let sig = synth(&lens, |_| true, |_| true, |k| k as f32);
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(params, a.hop_len() as f32 / FS as f32);
        let (mut pos, mut out) = (0, Vec::new());
        for (i, &len) in lens.iter().enumerate() {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            out.push(d.on_beat(Some(Position::at(
                start + i as u64,
                false,
                PhraseBars::Eight,
            ))));
        }
        (d.bars.buf.clone(), out)
    }

    #[test]
    fn bars_close_on_clock_beat_four() {
        // Starts on bar beat 3: the half bar is dropped, the next full bar is the first one.
        let p = DetectorParams {
            rules: PositionRules::ALL,
            ..DetectorParams::default()
        };
        assert_eq!(bars_after(2, 2, p).0.len(), 0);
        assert_eq!(bars_after(5, 2, p).0.len(), 0, "bar not closed yet");
        let (bars, out) = bars_after(6, 2, p);
        let want = out[2..6].iter().map(|r| r.1.unwrap().high_db).sum::<f32>() / 4.0;
        assert_eq!(bars.len(), 1);
        assert!((bars[0] - want).abs() < 1e-4, "{bars:?} vs {want}");
    }

    #[test]
    fn partial_first_bar_is_dropped() {
        // Starts on bar beat 2: beat 4 closes a three-beat bar, which is dropped (a plain counter would close one).
        let (bars, _) = bars_after(
            4,
            1,
            DetectorParams {
                rules: PositionRules::ALL,
                ..DetectorParams::default()
            },
        );
        assert_eq!(bars.len(), 0);
    }

    #[test]
    fn a_bar_never_mixes_clocked_and_unclocked_beats() {
        let p = DetectorParams {
            rules: PositionRules::ALL,
            ..DetectorParams::default()
        };
        let lens = beats(128.0, 4);
        let sig = synth(&lens, |_| true, |_| true, |_| 0.0);
        // Clock beats 1-2 of a bar, then the clock is lost: the 4-beat counter must not close a bar.
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(p, a.hop_len() as f32 / FS as f32);
        let mut pos = 0;
        for (i, &len) in lens.iter().enumerate() {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            d.on_beat((i < 2).then(|| Position::at(i as u64, false, PhraseBars::Eight)));
        }
        assert_eq!(d.bars.len(), 0);
    }

    #[test]
    fn aligned_bars_off_keeps_the_counter() {
        let p = DetectorParams {
            rules: PositionRules {
                aligned_bars: false,
                ..PositionRules::ALL
            },
            ..DetectorParams::default()
        };
        // Four beats from bar beat 3 still close a bar.
        assert_eq!(bars_after(4, 2, p).0.len(), 1);
    }

    #[test]
    fn set_thresholds_keeps_learned_references() {
        let lens = beats(128.0, 24);
        let sig = synth(&lens, |_| true, |_| true, |_| 0.0);
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(DetectorParams::default(), 0.0058);
        let mut pos = 0;
        for &len in &lens {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            d.on_beat(None);
        }
        let (learned, moment) = (d.kick_hist.buf.len(), d.moment());
        assert!(learned > 0);
        d.set_thresholds(10.0, 6.0, 5.0);
        assert_eq!((d.p.calm_kick_db, d.p.calm_high_db), (10.0, 6.0));
        assert_eq!((d.kick_hist.buf.len(), d.moment()), (learned, moment));
    }

    #[test]
    fn set_thresholds_keeps_history_for_riser() {
        let lens = beats(128.0, 24);
        let sig = synth(&lens, |_| true, |_| true, riser_hats(0.0));
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(DetectorParams::default(), 0.0058);
        let mut pos = 0;
        for &len in &lens {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            d.on_beat(None);
        }
        let bars = d.bars.buf.clone();
        assert_ne!(bars, Vec::<f32>::new());
        d.set_thresholds(16.0, 12.0, 3.0);
        assert_eq!(d.p.riser_db, 3.0);
        assert_eq!(d.bars.buf, bars);
    }

    #[test]
    fn b2_defaults_match_the_tuning() {
        let p = DetectorParams::default();
        assert_eq!((p.history_beats, p.min_state_beats), (64, 4));
        assert_eq!((p.calm_after_quiet, p.rhythm_after_full), (2, 2));
        assert_eq!((p.hats_after_full, p.slow_return_beats), (4, 24));
        assert_eq!((p.teaser_beats, p.riser_bars), (16, 4));
        assert_eq!((p.approach_calm_beats, p.approach_bars), (32, 8));
        assert!((p.riser_tol_db - 0.5).abs() < f32::EPSILON);
        assert_eq!((p.collapse_beats, p.refractory_beats), (16, 16));
        assert_eq!(p.buildup_max_beats, 96);
        assert_eq!(p.rules, PositionRules::ALL);
        assert!(p.rules.soft_break && !PositionRules::NONE.soft_break);
        let dbs = [
            (p.soft_kick_db, 5.0),
            (p.soft_sub_db, 3.0),
            (p.soft_high_db, 2.0),
            (p.learn_db, 16.0),
            (p.calm_kick_db, 16.0),
            (p.calm_high_db, 12.0),
            (p.back_db, 4.0),
            (p.near_db, 8.0),
            (p.sub_back_db, 10.0),
            (p.jump_db, 10.0),
            (p.teaser_kick_db, 6.0),
            (p.riser_db, 5.0),
            (p.riser_level_db, 6.0),
            (p.approach_above_db, 2.0),
            (p.approach_rise_db, 2.0),
            (p.groove_buildup_kick_db, 6.0),
            (p.groove_buildup_high_db, 8.0),
            (p.collapse_db, 8.0),
            (p.thin_kick_db, 5.0),
            (p.thin_high_db, 8.0),
        ];
        for (got, want) in dbs {
            assert!((got - want).abs() < f32::EPSILON, "{got} != {want}");
        }
    }

    #[test]
    fn steady_four_on_the_floor_stays_rhythm() {
        let o = groove(64, |_| true, |_| 0.0);
        assert!(moments(&o).iter().all(|&m| m == Moment::Rhythm));
        assert!(o.iter().all(|r| r.1.is_some()));
    }

    #[test]
    fn two_missing_kicks_enter_calm_on_second_beat() {
        let o = groove(48, |k| k < 32, |_| 0.0);
        let m = moments(&o);
        assert!(m[..33].iter().all(|&m| m == Moment::Rhythm), "{m:?}");
        assert_eq!(m[33], Moment::Calm, "{:?}", &o[30..36]);
    }

    #[test]
    fn drop_without_hats_stays_rhythm() {
        // A drop without hats is still a groove while the kick pumps.
        let o = groove(48, |_| true, |k| if k < 32 { 0.0 } else { -20.0 });
        assert!(moments(&o).iter().all(|&m| m == Moment::Rhythm));
    }

    #[test]
    fn hats_dropping_with_the_kick_band_weaker_enter_calm() {
        // Hats gone and the kick band 10 dB down (kick gone, bass left): a break.
        let lens = beats(128.0, 48);
        let sig = synth_gain(
            &lens,
            |k| if k < 32 { 1.0 } else { 0.3 },
            |_| true,
            |k| if k < 32 { 0.0 } else { -20.0 },
        );
        let m = moments(&drive(&sig, &lens));
        assert!(m[..33].iter().all(|&m| m == Moment::Rhythm), "{m:?}");
        assert_eq!(m[33], Moment::Calm, "{m:?}");
    }

    /// Pitched kick (invisible to the sub band): kick on in `kick`, bass tone in `bass`.
    fn pitched(n: usize, kick: impl Fn(usize) -> f32, bass: impl Fn(usize) -> bool) -> Vec<Moment> {
        let lens = beats(128.0, n);
        moments(&drive(&synth_hz(&lens, kick, 115.0, bass, |_| 0.0), &lens))
    }

    #[test]
    fn kick_without_bass_does_not_end_a_break() {
        // Groove 0..32, break 32..48, the kick returns at full level at 48 without bass; the bass at 84.
        let m = pitched(
            140,
            |k| if (32..48).contains(&k) { 0.0 } else { 1.0 },
            |k| !(32..84).contains(&k),
        );
        assert_eq!(m[33], Moment::Calm, "{m:?}");
        // Without the sub check in `near`, 24 near beats would bring Rhythm back around beat 75.
        assert!(m[33..84].iter().all(|&m| m == Moment::Calm), "{m:?}");
        // The bass comes back at 84: the groove is whole again, so the slow return takes it.
        assert!(m[130..].iter().all(|&m| m == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn one_bar_teaser_returns_to_calm() {
        // Break at 32, a full bar at 48..52 (a drop), then the kick fades to 0.3.
        let lens = beats(128.0, 72);
        let sig = synth_gain(
            &lens,
            |k| match k {
                32..=47 => 0.0,
                52.. => 0.3,
                _ => 1.0,
            },
            |_| true,
            |_| 0.0,
        );
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[49], Moment::Rhythm, "{m:?}");
        assert_eq!(m[53], Moment::Rhythm, "{m:?}");
        assert!(m[54..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn full_beats_return_to_rhythm_after_two() {
        let o = groove(48, |k| !(32..36).contains(&k), |_| 0.0);
        let m = moments(&o);
        assert_eq!(m[33], Moment::Calm);
        assert_eq!(m[36], Moment::Calm, "one full beat is not enough");
        assert_eq!(m[37], Moment::Rhythm, "{:?}", &o[34..40]);
    }

    fn ramp(k: usize) -> f32 {
        2.0 * k.saturating_sub(40) as f32
    }

    /// Hats for a break from beat 32: gone (-20 dB) until 48, then +4 dB per bar from -12,
    /// capped at 0 (the groove level), shifted by `shift` dB.
    fn riser_hats(shift: f32) -> impl Fn(usize) -> f32 {
        move |k| match k {
            0..=31 => 0.0,
            32..=47 => -20.0 + shift,
            _ => (-12.0 + 4.0 * ((k - 48) / 4) as f32).min(0.0) + shift,
        }
    }

    #[test]
    fn riser_in_a_break_enters_buildup() {
        // Four bars of monotonic rise that bring the highs back to the groove level.
        let o = groove(72, |k| k < 32, riser_hats(0.0));
        let m = moments(&o);
        assert!(m[33..59].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert!(m[59..].iter().all(|&m| m == Moment::BuildUp), "{m:?}");
    }

    /// The rules before `riser_any_three`: 3 rising bars count only in a phrase's second half.
    const ONLY_LATE: PositionRules = PositionRules {
        riser_any_three: false,
        ..PositionRules::ALL
    };

    /// Break from beat 32; a spoiler bar (beats 76..80) then three rising bars (80..92) ending on a
    /// bar that closes at beat 91. Beat `i` closes at clock beat `i + off`.
    fn three_bar_riser(off: u64, phrase: PhraseBars, rules: PositionRules) -> Vec<Moment> {
        riser_run(off, phrase, rules, |k| match k {
            0..=31 => 0.0,
            32..=75 => -20.0,
            76..=79 => -10.0,
            80..=83 => -16.0,
            84..=87 => -9.0,
            _ => -2.0,
        })
    }

    /// Break from beat 32 with the given hats over 100 beats; beat `i` closes at clock beat `i + off`.
    fn riser_run(
        off: u64,
        phrase: PhraseBars,
        rules: PositionRules,
        hats: impl Fn(usize) -> f32,
    ) -> Vec<Moment> {
        let params = DetectorParams {
            rules,
            ..DetectorParams::default()
        };
        riser_run_with(off, phrase, params, hats)
    }

    fn riser_run_with(
        off: u64,
        phrase: PhraseBars,
        params: DetectorParams,
        hats: impl Fn(usize) -> f32,
    ) -> Vec<Moment> {
        let lens = beats(128.0, 100);
        let sig = synth(&lens, |k| k < 32, |_| true, hats);
        let o = drive_with(&sig, &lens, params, |i| {
            Some(Position::at(i as u64 + off, false, phrase))
        });
        moments(&o)
    }

    #[test]
    fn three_rising_bars_late_in_phrase_are_a_riser() {
        // Beat 91 closes bar 7 of 8.
        let m = three_bar_riser(0, PhraseBars::Eight, PositionRules::ALL);
        assert_eq!(m[90], Moment::Calm, "{m:?}");
        assert_eq!(m[91], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn three_rising_bars_early_are_not() {
        // Shifted by 16 beats: the bar closes as bar 3 of 8.
        let m = three_bar_riser(16, PhraseBars::Eight, ONLY_LATE);
        assert_eq!(m[91], Moment::Calm, "{m:?}");
    }

    #[test]
    fn three_rising_bars_count_in_the_first_half_with_riser_any_three() {
        let m = three_bar_riser(16, PhraseBars::Eight, PositionRules::ALL);
        assert_eq!(m[90], Moment::Calm, "{m:?}");
        assert_eq!(m[91], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn late_riser_off_needs_four() {
        let rules = PositionRules {
            late_riser: false,
            ..ONLY_LATE
        };
        let m = three_bar_riser(0, PhraseBars::Eight, rules);
        assert_eq!(m[91], Moment::Calm, "{m:?}");
        assert_eq!(m[95], Moment::BuildUp, "four bars still count: {m:?}");
    }

    #[test]
    fn sixteen_bar_phrase_second_half_starts_at_bar_nine() {
        let ninth = three_bar_riser(8, PhraseBars::Sixteen, PositionRules::ALL);
        assert_eq!(ninth[91], Moment::BuildUp, "{ninth:?}");
        let eighth = three_bar_riser(4, PhraseBars::Sixteen, ONLY_LATE);
        assert_eq!(eighth[91], Moment::Calm, "{eighth:?}");
    }

    #[test]
    fn late_phrase_keeps_four_bar_risers() {
        // Bars 4..7 of the phrase: -12, -8, -6, -5 dB (bars 3..7 start at -12). The last three rise
        // 3 dB, all four 7 dB, and no earlier four-bar window reaches 7.
        let seven = DetectorParams {
            riser_db: 7.0,
            ..DetectorParams::default()
        };
        let m = riser_run_with(0, PhraseBars::Eight, seven, |k| match k {
            0..=31 => 0.0,
            32..=79 => -12.0,
            80..=83 => -8.0,
            84..=87 => -6.0,
            _ => -5.0,
        });
        assert_eq!(m[90], Moment::Calm, "{m:?}");
        assert_eq!(m[91], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn a_gap_of_four_beats_never_completes_a_bar() {
        let mut d = MomentDetector::new(DetectorParams::default(), 0.0);
        let at = |b: u64| Some(Position::at(b, false, PhraseBars::Eight));
        // Bar 1 beats 1-2, then a capture gap, then bar 2 beats 3-4: four beats, not one bar.
        for b in [0, 1, 6, 7] {
            let _ = d.riser(0.0, 0.0, at(b));
        }
        assert_eq!(d.bars.len(), 0);
    }

    #[test]
    fn late_needs_three_bars_after_reset() {
        let late = |i: u64| Some(Position::at(20 + i, false, PhraseBars::Eight));
        let p = DetectorParams {
            rules: PositionRules::ALL,
            ..DetectorParams::default()
        };
        let mut d = MomentDetector::new(p, 0.0);
        for i in 0..16 {
            let _ = d.riser(-30.0, 0.0, late(i)); // old bars, wiped by the reset
        }
        d.reset();
        // Bars 6, 7, 8 of the phrase at 0, 5, 10 dB: only the third completes a late riser.
        let ends: Vec<bool> = (0..12)
            .map(|i| {
                d.riser([0.0, 5.0, 10.0][i as usize / 4], 10.0, late(i))
                    .is_some()
            })
            .collect();
        assert!(ends[..11].iter().all(|&r| !r), "{ends:?}");
        assert!(ends[11], "{ends:?}");
    }

    #[test]
    fn riser_far_below_the_groove_is_not_a_buildup() {
        // The same rise ending 12 dB under the highs reference is not tension.
        let o = groove(72, |k| k < 32, riser_hats(-12.0));
        let m = moments(&o);
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    /// Break from beat 32 with hats 1 dB under the groove, stepping to +3.5 dB at `step`.
    fn late_hats(step: usize) -> impl Fn(usize) -> f32 {
        move |k| match k {
            0..=31 => 0.0,
            _ if k < step => -1.0,
            _ => 3.5,
        }
    }

    #[test]
    fn highs_above_the_groove_late_in_a_break_enter_buildup() {
        let m = moments(&groove(90, |k| k < 32, late_hats(70)));
        assert!(m[33..70].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert_eq!(m[75], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn approach_fires_after_four_bars_of_calm() {
        // Calm began at 33; the rise starts at 49, when Calm is 16 beats old.
        let four_bars = DetectorParams {
            approach_calm_beats: 16,
            approach_bars: 4,
            ..DetectorParams::default()
        };
        let lens = beats(128.0, 66);
        let sig = synth(&lens, |k| k < 32, |_| true, late_hats(49));
        let m = moments(&drive_with(&sig, &lens, four_bars, |_| None));
        assert!(m[33..49].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert_eq!(m[65], Moment::BuildUp, "{m:?}");
        // Calm only 12 beats old when the rise starts and 16 beats are needed: nothing yet at 48.
        let m = moments(&groove(60, |k| k < 32, late_hats(45)));
        assert_eq!(m[47], Moment::Calm, "{m:?}");
    }

    #[test]
    fn the_same_rise_before_32_beats_of_calm_is_not_a_buildup_by_default() {
        // Calm began at 33; the rise starts at 49 (16 beats old). Until it is 32 beats old (beat 65)
        // the approach rule is silent with the default timing.
        let m = moments(&groove(66, |k| k < 32, late_hats(49)));
        assert!(m[33..65].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn riser_tolerates_a_one_db_dip_when_tol_is_1_5() {
        // Bars at -14, -8, -9, -2 dB (beats 56..72): a 12 dB rise with a 1 dB dip, ending near the groove.
        // Only the four-bar rule applies; the earlier windows rise less than 7 dB.
        let hats = |k: usize| match k {
            0..=31 => 0.0,
            32..=59 => -14.0,
            60..=63 => -8.0,
            64..=67 => -9.0,
            _ => -2.0,
        };
        let rules = PositionRules {
            late_riser: false,
            ..ONLY_LATE
        };
        let tol = |riser_tol_db| DetectorParams {
            riser_db: 7.0,
            riser_tol_db,
            rules,
            ..DetectorParams::default()
        };
        let m = riser_run_with(0, PhraseBars::Eight, tol(1.5), hats);
        assert_eq!(m[70], Moment::Calm, "{m:?}");
        assert_eq!(m[71], Moment::BuildUp, "{m:?}");
        let m = riser_run_with(0, PhraseBars::Eight, tol(0.5), hats);
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    // A 2-beat fill can pass the 3-bar riser at the default 5 dB; on the test songs this did not happen (spec 2026-11-21 §7).
    #[test]
    fn a_short_fill_inside_a_break_is_not_a_buildup() {
        // Two loud beats of hats (a fill) do not make a bar that rises 7 dB. They come before the approach
        // rule wakes up (32 beats of Calm); after that the 4-beat mean would see them.
        let lens = beats(128.0, 72);
        let sig = synth(
            &lens,
            |k| k < 32,
            |_| true,
            |k| if (40..42).contains(&k) { 10.0 } else { 0.0 },
        );
        let seven = DetectorParams {
            riser_db: 7.0,
            ..DetectorParams::default()
        };
        let m = moments(&drive_with(&sig, &lens, seven, |_| None));
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn ducked_kick_with_loud_highs_enters_buildup_from_rhythm() {
        // Kick 8 dB down (still there), hats 10 dB up: a build-up inside the groove.
        let lens = beats(128.0, 64);
        let sig = synth_gain(
            &lens,
            |k| if k < 40 { 1.0 } else { 0.4 },
            |_| true,
            |k| if k < 40 { 0.0 } else { 10.0 },
        );
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[39], Moment::Rhythm);
        assert_eq!(m[41], Moment::BuildUp, "{m:?}");
        assert!(m[41..].iter().all(|&m| m == Moment::BuildUp), "{m:?}");
    }

    #[test]
    fn buildup_collapses_to_calm_when_highs_stay_down_for_four_bars() {
        let lens = beats(128.0, 100);
        let sig = synth_gain(
            &lens,
            |k| if k < 40 { 1.0 } else { 0.3 },
            |_| true,
            |k| if (40..50).contains(&k) { 20.0 } else { 0.0 },
        );
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[49], Moment::BuildUp, "{m:?}");
        // The highs have been down for 16 beats (53..=68) only at 68.
        assert_eq!(m[67], Moment::BuildUp, "{m:?}");
        assert!(m[68..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn a_one_bar_pause_keeps_the_buildup() {
        // A riser that pauses for two bars keeps the tension.
        let lens = beats(128.0, 80);
        let sig = synth_gain(
            &lens,
            |k| if k < 40 { 1.0 } else { 0.3 },
            |_| true,
            |k| {
                if (40..50).contains(&k) || k >= 58 {
                    20.0
                } else {
                    0.0
                }
            },
        );
        let m = moments(&drive(&sig, &lens));
        assert!(m[41..].iter().all(|&m| m == Moment::BuildUp), "{m:?}");
    }

    #[test]
    fn a_buildup_without_a_drop_ends_after_24_bars() {
        // Highs stay up the whole time, no drop: the break itself, not the last bars before a drop.
        let m = ducked(160, |k| if k < 40 { 0.0 } else { 10.0 });
        assert_eq!(m[41], Moment::BuildUp, "{m:?}");
        assert_eq!(m[136], Moment::BuildUp, "{m:?}");
        assert_eq!(m[137], Moment::Calm, "{m:?}");
        // Like a collapse, it starts the refractory.
        assert!(m[137..153].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    /// Kick ducked to 0.4 from beat 40, hats `hats(k)`.
    fn ducked(n: usize, hats: impl Fn(usize) -> f32) -> Vec<Moment> {
        let lens = beats(128.0, n);
        let sig = synth_gain(&lens, |k| if k < 40 { 1.0 } else { 0.4 }, |_| true, hats);
        moments(&drive(&sig, &lens))
    }

    #[test]
    fn pre_drop_gap_does_not_collapse_a_buildup() {
        // Two beats of silence in the hats right before a drop: not a collapse.
        let m = ducked(64, |k| match k {
            0..=39 => 0.0,
            50 | 51 => -30.0,
            _ => 10.0,
        });
        assert_eq!(m[41], Moment::BuildUp, "{m:?}");
        assert!(m[41..].iter().all(|&m| m == Moment::BuildUp), "{m:?}");
    }

    #[test]
    fn collapse_blocks_a_new_buildup_for_16_beats_after_a_16_beat_collapse() {
        // Collapse at 66; a riser would qualify at 79 but the refractory holds it back until 83.
        let m = ducked(100, |k| match k {
            0..=39 => 0.0,
            40..=49 => 10.0,
            50..=67 => -20.0,
            _ => (-12.0 + 4.0 * ((k - 68) / 4) as f32).min(0.0),
        });
        assert_eq!(m[49], Moment::BuildUp, "{m:?}");
        assert_eq!(m[66], Moment::Calm, "{m:?}");
        assert!(m[66..83].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert_eq!(m[83], Moment::BuildUp, "{m:?}");
    }

    /// Kick and sub at `gain` with hats 10 dB up for beats 40..72, then the full groove (the drop at 72).
    fn shallow_duck_then_drop(gain: f32) -> Vec<Moment> {
        let lens = beats(128.0, 88);
        let duck = |k: usize| (40..72).contains(&k);
        let sig = synth_sub(
            &lens,
            |k| if duck(k) { gain } else { 1.0 },
            80.0,
            |k| if duck(k) { gain } else { 1.0 },
            |k| if duck(k) { 10.0 } else { 0.0 },
        );
        moments(&drive(&sig, &lens))
    }

    #[test]
    fn a_shallow_kick_duck_holds_the_buildup_until_the_drop() {
        // About 7 and 9 dB down: a Build-up, but within `near_db` and short of a 10 dB `jump_db` on return.
        for gain in [0.45, 0.355] {
            let m = shallow_duck_then_drop(gain);
            assert!(
                m[42..72].iter().all(|&m| m == Moment::BuildUp),
                "gain {gain}: {m:?}"
            );
            assert_eq!(m[73], Moment::Rhythm, "gain {gain}: {m:?}");
        }
    }

    #[test]
    fn a_kick_roll_in_a_riser_buildup_is_not_the_drop() {
        // Break from 32 with risers (Build-up from Calm); a kick roll climbs 2 dB per beat from -14 dB at 52 to
        // -2 dB at 58 (8 dB within 4 beats: short of `jump_db`), one silent beat, then the drop at 60.
        let lens = beats(128.0, 72);
        let kick = |k: usize| match k {
            32..=51 | 59 => 0.0,
            52..=58 => 10_f32.powf((-14.0 + 2.0 * (k - 52) as f32) / 20.0),
            _ => 1.0,
        };
        let sig = synth_gain(
            &lens,
            kick,
            |_| true,
            |k| {
                if k < 60 { ramp(k.min(51)) } else { 0.0 }
            },
        );
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[51], Moment::BuildUp, "{m:?}");
        assert!(m[51..60].iter().all(|&m| m == Moment::BuildUp), "{m:?}");
        assert_eq!(m[61], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn a_buildup_that_fades_back_into_the_groove_ends_by_slow_return() {
        // Kick and sub 9 dB down with hats up from 40; from 56 the hats are back and the kick and sub climb
        // 1 dB per beat (never a 6 dB jump within 4 beats) to full at 65.
        let lens = beats(128.0, 120);
        let db = |k: usize| match k {
            40..=55 => -9.0,
            56..=64 => -9.0 + (k - 55) as f32,
            _ => 0.0,
        };
        let gain = move |k: usize| 10_f32.powf(db(k) / 20.0);
        let sig = synth_sub(&lens, gain, 80.0, gain, |k| {
            if (40..56).contains(&k) { 10.0 } else { 0.0 }
        });
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[42], Moment::BuildUp, "{m:?}");
        let back = m[42..]
            .iter()
            .position(|&m| m != Moment::BuildUp)
            .map(|i| i + 42);
        assert!(back.is_some_and(|b| b < 100), "{back:?}: {m:?}");
        assert_eq!(m[back.unwrap()], Moment::Rhythm, "{m:?}");
        let cause = cause_into(
            &sig,
            &lens,
            DetectorParams::default(),
            |_| None,
            Moment::Rhythm,
        );
        assert_eq!(cause, Some(Cause::SlowReturn));
    }

    #[test]
    fn a_drop_inside_the_first_beats_of_a_buildup_is_shown() {
        // Build-up from Rhythm at 41; the kick is back at full level from 42: a drop 2 beats in.
        let lens = beats(128.0, 52);
        let sig = synth_gain(
            &lens,
            |k| if (40..42).contains(&k) { 0.3 } else { 1.0 },
            |_| true,
            |k| if (40..42).contains(&k) { 10.0 } else { 0.0 },
        );
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[41], Moment::BuildUp, "{m:?}");
        assert_eq!(m[43], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn a_riser_right_after_the_cap_does_not_start_a_buildup() {
        // Up for 87 beats, the cap ends it at 137; a riser completes at 143 (and again at 147).
        let m = ducked(160, |k| match k {
            0..=39 | 128..=131 => 0.0,
            132..=135 => 3.0,
            136..=139 => 6.0,
            _ => 10.0,
        });
        assert_eq!(m[136], Moment::BuildUp, "{m:?}");
        assert_eq!(m[137], Moment::Calm, "{m:?}");
        assert!(m[137..153].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn a_long_groove_without_hats_does_not_drag_the_reference_down() {
        // Hats 20 dB down is below `learn_db`: those beats stay out of the references.
        let o = groove(140, |_| true, |k| if k < 32 { 0.0 } else { -20.0 });
        let f = o[139].1.unwrap();
        assert!(f.high_ref_db - f.high_db > 15.0, "{f:?}");
    }

    #[test]
    fn a_weak_kick_at_the_start_of_the_track_is_not_a_teaser() {
        // The track starts in Rhythm: that is not a return, so a weak kick after 10 beats stays Rhythm.
        let lens = beats(128.0, 24);
        let sig = synth_gain(&lens, |k| if k < 10 { 1.0 } else { 0.4 }, |_| true, |_| 0.0);
        let m = moments(&drive(&sig, &lens));
        assert!(m.iter().all(|&m| m == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn a_riser_with_a_dip_is_not_a_buildup() {
        // Bars at -20, -8, -14, -4 dB rise 16 dB overall, the last near the groove, but not monotonically.
        let o = groove(
            66,
            |k| k < 32,
            |k| match k {
                0..=31 => 0.0,
                32..=47 => -20.0,
                48..=51 => -8.0,
                52..=55 => -14.0,
                _ => -4.0,
            },
        );
        let m = moments(&o);
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn highs_above_the_groove_but_flat_are_not_a_buildup() {
        // Highs 3.5 dB over the reference from before the break, flat for 8 bars: no approach.
        let m = moments(&groove(90, |k| k < 32, |k| if k < 30 { 0.0 } else { 3.5 }));
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn sudden_kick_return_after_risers_is_a_drop() {
        // Highs rise from 40 to 51, hold, and fall back to normal when the kick returns at 55.
        let o = groove(
            64,
            |k| !(32..55).contains(&k),
            |k| if k < 55 { ramp(k.min(51)) } else { 0.0 },
        );
        let m = moments(&o);
        assert_eq!(
            m[55],
            Moment::BuildUp,
            "one full beat is not yet a drop: {m:?}"
        );
        assert_eq!(m[56], Moment::Rhythm, "{:?}", &o[52..58]);
    }

    /// Break from beat 32 with risers; the kick returns at `back` (sub from `sub_back`).
    fn return_at(back: usize, sub_back: usize, rules: PositionRules) -> Vec<Moment> {
        let lens = beats(128.0, 64);
        // A 115 Hz kick: the sub band sees only the bass tone.
        let sig = synth_hz(
            &lens,
            |k| if (32..back).contains(&k) { 0.0 } else { 1.0 },
            115.0,
            |k| !(32..sub_back).contains(&k),
            |k| if k < back { ramp(k.min(51)) } else { 0.0 },
        );
        let params = DetectorParams {
            rules,
            ..DetectorParams::default()
        };
        let o = drive_with(&sig, &lens, params, |i| {
            Some(Position::at(i as u64, false, PhraseBars::Eight))
        });
        moments(&o)
    }

    #[test]
    fn drop_on_bar_one_needs_one_full_beat() {
        // Beat 56 closes at beat_in_bar 1: one full beat with a kick jump is the drop.
        let m = return_at(56, 56, PositionRules::ALL);
        assert_eq!(m[55], Moment::BuildUp, "{m:?}");
        assert_eq!(m[56], Moment::Rhythm, "{m:?}");
        // Beat 57 closes at beat_in_bar 2: as before, a second full beat is needed.
        let m = return_at(57, 57, PositionRules::ALL);
        assert_eq!(m[57], Moment::BuildUp, "{m:?}");
        assert_eq!(m[58], Moment::Rhythm, "{m:?}");
    }

    /// 32 groove beats, then `kick`/`hats` shape beats 32..48; beat 32 closes at clock beat `32 + off`.
    fn quick(
        off: u64,
        rules: PositionRules,
        kick: impl Fn(usize) -> f32,
        hats: impl Fn(usize) -> f32,
    ) -> Vec<Moment> {
        let params = DetectorParams {
            rules,
            ..DetectorParams::default()
        };
        quick_n(48, off, params, kick, hats, |_| false)
    }

    /// `quick` with explicit params, length and an `empty(k)` flag for beats that carry no audio frames.
    fn quick_n(
        n: usize,
        off: u64,
        params: DetectorParams,
        kick: impl Fn(usize) -> f32,
        hats: impl Fn(usize) -> f32,
        empty: impl Fn(usize) -> bool,
    ) -> Vec<Moment> {
        let mut lens = beats(128.0, n);
        for (k, l) in lens.iter_mut().enumerate() {
            if empty(k) {
                *l = 0;
            }
        }
        let sig = synth_gain(&lens, kick, |_| true, hats);
        let o = drive_with(&sig, &lens, params, |i| {
            Some(Position::at(i as u64 + off, false, PhraseBars::Eight))
        });
        moments(&o)
    }

    /// 32 groove beats, then beats `from..to` have a soft texture (kick down, sub down, `hats` dB highs).
    fn soft_run(from: usize, to: usize, hats: f32, params: DetectorParams) -> Vec<Moment> {
        let lens = beats(128.0, 80);
        let soft = |k: usize| (from..to).contains(&k);
        let sig = synth_gain(
            &lens,
            |k| if soft(k) { 0.4 } else { 1.0 },
            |k| !soft(k),
            |k| if soft(k) { hats } else { 0.0 },
        );
        let o = drive_with(&sig, &lens, params, |i| {
            Some(Position::at(i as u64, false, PhraseBars::Eight))
        });
        moments(&o)
    }

    /// Groove, a kick-less Calm over beats 40..64, full beats 64 and 65 (a drop on phrase bar 1, Rhythm at 65),
    /// then a soft texture on beats 66 and 67. `closed(i)` gives each beat's clock position.
    fn soft_after_a_return(closed: impl Fn(usize) -> Option<Position>) -> Vec<Moment> {
        let lens = beats(128.0, 72);
        let sig = synth_gain(
            &lens,
            |k| match k {
                40..64 => 0.0,
                66.. => 0.2,
                _ => 1.0,
            },
            |k| k < 66,
            |_| 0.0,
        );
        moments(&drive_with(&sig, &lens, all_rules(), closed))
    }

    fn at(i: usize) -> Position {
        Position::at(i as u64, false, PhraseBars::Eight)
    }

    #[test]
    fn soft_break_waits_for_min_state_after_a_return() {
        let m = soft_after_a_return(|i| Some(at(i)));
        assert_eq!(m[63], Moment::Calm, "{m:?}");
        assert_eq!(m[65], Moment::Rhythm, "return at 65: {m:?}");
        assert_eq!(m[67], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn soft_break_after_a_quick_undo_on_beat_two() {
        let lens = beats(128.0, 48);
        let soft = |k: usize| (32..36).contains(&k);
        let sig = synth_gain(
            &lens,
            |k| match k {
                32 => 0.4,
                33..36 => 0.3,
                _ => 1.0,
            },
            |k| !soft(k),
            |k| if k == 32 { 10.0 } else { 0.0 },
        );
        let m = moments(&drive_with(&sig, &lens, all_rules(), |i| Some(at(i))));
        assert_eq!(m[32], Moment::BuildUp, "{m:?}");
        assert_eq!(m[33], Moment::Rhythm, "{m:?}");
        assert_eq!(m[35], Moment::Calm, "{m:?}");
    }

    #[test]
    fn soft_bar_with_a_missing_position_is_ignored() {
        let m = soft_run_with(|i| if i == 34 { None } else { Some(at(i)) });
        assert!(m.iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn soft_bar_with_a_clock_gap_is_ignored() {
        // Beat 34 closes at clock beat 35 and beat 35 at 36: bar 1 loses a beat.
        let m = soft_run_with(|i| Some(at(if i >= 34 { i + 1 } else { i })));
        assert!(m.iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn soft_mark_clears_after_leaving_calm() {
        // Soft Calm at 35, two full beats back to Rhythm, then a normal Calm (kick gone) whose slow
        // return must work again: the soft mark is gone.
        let lens = beats(128.0, 120);
        let sig = synth_gain(
            &lens,
            |k| match k {
                32..40 => 0.4,
                48..52 => 0.0,
                52..96 => 0.5,
                _ => 1.0,
            },
            |k| !(32..40).contains(&k),
            |_| 0.0,
        );
        let m = moments(&drive_with(&sig, &lens, all_rules(), |i| Some(at(i))));
        assert_eq!(m[35], Moment::Calm, "{m:?}");
        assert_eq!(m[41], Moment::Rhythm, "{m:?}");
        assert_eq!(m[49], Moment::Calm, "{m:?}");
        assert!(m[50..96].contains(&Moment::Rhythm), "{m:?}");
    }

    fn soft_run_with(closed: impl Fn(usize) -> Option<Position>) -> Vec<Moment> {
        let lens = beats(128.0, 80);
        let soft = |k: usize| (32..36).contains(&k);
        let sig = synth_gain(
            &lens,
            |k| if soft(k) { 0.4 } else { 1.0 },
            |k| !soft(k),
            |k| if soft(k) { 3.0 } else { 0.0 },
        );
        moments(&drive_with(&sig, &lens, all_rules(), closed))
    }

    #[test]
    fn soft_break_on_phrase_bar_one_is_calm() {
        let m = soft_run(32, 36, 3.0, all_rules());
        assert!(m[..35].iter().all(|&x| x == Moment::Rhythm), "{m:?}");
        assert_eq!(m[35], Moment::Calm, "{m:?}");
    }

    #[test]
    fn soft_bar_mid_phrase_stays_rhythm() {
        let m = soft_run(40, 44, 3.0, all_rules());
        assert!(m.iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn quieter_mix_is_not_a_soft_break() {
        let m = soft_run(32, 36, -6.0, all_rules());
        assert!(m.iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn soft_break_off_matches_today() {
        let params = DetectorParams {
            rules: PositionRules {
                soft_break: false,
                ..PositionRules::ALL
            },
            ..DetectorParams::default()
        };
        let m = soft_run(32, 36, 3.0, params);
        assert!(m.iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn soft_calm_ignores_the_slow_return() {
        let m = soft_run(32, 72, 3.0, all_rules());
        assert!(m[35..72].iter().all(|&x| x == Moment::Calm), "{m:?}");
    }

    #[test]
    fn quieter_next_track_is_not_a_soft_calm_forever() {
        // Kick and sub drop for good (a quieter track), hats unchanged: Rhythm within two phrases of
        // entering the soft Calm, and it stays Rhythm once the references re-learned.
        let lens = beats(128.0, 632);
        let sig = synth_gain(
            &lens,
            |k| if k < 32 { 1.0 } else { 0.53 },
            |k| k < 32,
            |_| 0.0,
        );
        let m = moments(&drive_with(&sig, &lens, all_rules(), |i| Some(at(i))));
        let enter = m
            .iter()
            .position(|&x| x == Moment::Calm)
            .expect("soft Calm");
        let back = m[enter..]
            .iter()
            .position(|&x| x == Moment::Rhythm)
            .expect("returns")
            + enter;
        assert!(back - enter <= 64, "{enter} {back}");
        assert!(m[back..].iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn quieter_track_with_jittery_kick_still_returns() {
        let lens = beats(128.0, 632);
        let sig = synth_sub(
            &lens,
            |k| match k {
                ..32 => 1.0,
                _ if k % 2 == 0 => 0.53,
                _ => 0.6,
            },
            80.0,
            |k| if k < 32 { 1.0 } else { 0.53 },
            |_| 0.0,
        );
        let m = moments(&drive_with(&sig, &lens, all_rules(), |i| Some(at(i))));
        let enter = m
            .iter()
            .position(|&x| x == Moment::Calm)
            .expect("soft Calm");
        let back = m[enter..]
            .iter()
            .position(|&x| x == Moment::Rhythm)
            .expect("returns")
            + enter;
        assert!(back - enter <= 70, "{enter} {back}");
    }

    #[test]
    fn long_break_that_starts_soft_stays_calm() {
        let lens = beats(128.0, 120);
        let sig = synth_sub(
            &lens,
            |k| match k {
                ..32 => 1.0,
                32..36 => 0.4,
                _ => 0.0,
            },
            80.0,
            |k| if k < 32 { 1.0 } else { 0.0 },
            |_| 0.0,
        );
        let m = moments(&drive_with(&sig, &lens, all_rules(), |i| Some(at(i))));
        assert!(m[40..120].iter().all(|&x| x == Moment::Calm), "{m:?}");
    }

    #[test]
    fn soft_calm_returns_on_two_full_beats() {
        let m = soft_run(32, 40, 3.0, all_rules());
        assert_eq!(m[40], Moment::Calm, "{m:?}");
        assert_eq!(m[41], Moment::Rhythm, "{m:?}");
    }

    /// Weak-kick scenarios that are not about the soft break (their highs stay at the groove level).
    const NO_SOFT: PositionRules = PositionRules {
        soft_break: false,
        ..PositionRules::ALL
    };

    fn all_rules() -> DetectorParams {
        DetectorParams {
            rules: PositionRules::ALL,
            ..DetectorParams::default()
        }
    }

    #[test]
    fn quick_build_up_leaves_on_a_full_beat_two() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if (32..33).contains(&k) { 0.4 } else { 1.0 },
            |k| if k == 32 { 10.0 } else { 0.0 },
        );
        assert_eq!(m[32], Moment::BuildUp, "{m:?}");
        assert_eq!(m[33], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn quick_calm_becomes_build_up_on_a_groove_beat_two() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| match k {
                ..=31 => 1.0,
                32 => 0.0,
                _ => 0.4,
            },
            |k| if k >= 33 { 10.0 } else { 0.0 },
        );
        assert_eq!(m[32], Moment::Calm, "{m:?}");
        assert_eq!(m[33], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn crash_tail_on_beat_two_is_not_a_kick() {
        // Quiet beat 32 is a quick Calm; beat 33 has no kick either, only a loud crash tail.
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if k < 32 { 1.0 } else { 0.0 },
            |k| if k >= 33 { 10.0 } else { 0.0 },
        );
        assert!(m[32..=35].iter().all(|&x| x == Moment::Calm), "{m:?}");
    }

    #[test]
    fn impact_then_breakdown_turns_quick_buildup_into_calm() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| match k {
                ..=31 => 1.0,
                32 => 0.4,
                _ => 0.0,
            },
            |k| if k == 32 { 10.0 } else { 0.0 },
        );
        assert_eq!(m[32], Moment::BuildUp, "{m:?}");
        assert_eq!(m[33], Moment::Calm, "{m:?}");
    }

    #[test]
    fn low_eq_kill_then_weak_kick_returns_to_rhythm() {
        let m = quick(
            0,
            NO_SOFT,
            |k| match k {
                ..=31 => 1.0,
                32 => 0.0,
                _ => 0.5,
            },
            |_| 0.0,
        );
        assert_eq!(m[32], Moment::Calm, "{m:?}");
        assert!(m[33..48].iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn phrase_cut_return_does_not_arm_the_teaser() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| match k {
                ..=31 | 33 => 1.0,
                32 => 0.0,
                _ => 0.4,
            },
            |_| 0.0,
        );
        assert_eq!(m[33], Moment::Rhythm, "{m:?}");
        assert!(m[34..=38].iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    #[test]
    fn quick_mark_needs_the_very_next_clock_beat() {
        // Beat 32 closes clock beat 32 (quick Calm); the next call closes clock beat 34.
        let lens = beats(128.0, 40);
        let sig = synth_gain(
            &lens,
            |k| if k == 32 { 0.0 } else { 1.0 },
            |_| true,
            |_| 0.0,
        );
        let params = DetectorParams {
            rules: PositionRules::ALL,
            ..DetectorParams::default()
        };
        let o = drive_with(&sig, &lens, params, |i| {
            let b = if i > 32 { i + 1 } else { i } as u64;
            Some(Position::at(b, false, PhraseBars::Eight))
        });
        let m = moments(&o);
        assert_eq!(m[32], Moment::Calm, "{m:?}");
        assert_eq!(m[33], Moment::Calm, "{m:?}");
    }

    // Guard: passes before the change.
    #[test]
    fn quick_calm_confirmed_by_a_second_quiet_beat() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if k < 32 { 1.0 } else { 0.0 },
            |_| 0.0,
        );
        assert_eq!(m[33], Moment::Calm, "{m:?}");
    }

    // Guard: passes before the change.
    #[test]
    fn quick_buildup_confirmed_by_a_second_groove_beat() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if k < 32 { 1.0 } else { 0.4 },
            |k| if k < 32 { 0.0 } else { 10.0 },
        );
        assert_eq!(m[32], Moment::BuildUp, "{m:?}");
        assert_eq!(m[33], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn teaser_calm_on_phrase_one_is_not_replaced_by_a_quick_build_up() {
        // Break 32..48, a full bar 48..52, then a faded kick: the teaser Calm falls on beat 54 (phrase
        // start with an offset of 10), where the beat also looks like a groove build-up.
        let m = quick_n(
            64,
            10,
            all_rules(),
            |k| match k {
                32..=47 => 0.0,
                52.. => 0.3,
                _ => 1.0,
            },
            |k| if k >= 54 { 10.0 } else { 0.0 },
            |_| false,
        );
        assert_eq!(m[53], Moment::Rhythm, "{m:?}");
        assert_eq!(m[54], Moment::Calm, "{m:?}");
    }

    #[test]
    fn a_normal_calm_on_phrase_one_is_not_cut_by_a_full_beat_two() {
        // Two quiet beats make Calm on beat 32 by the normal rule; one full beat must not end it.
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if (31..=32).contains(&k) { 0.0 } else { 1.0 },
            |_| 0.0,
        );
        assert_eq!(m[32], Moment::Calm, "{m:?}");
        assert_eq!(m[33], Moment::Calm, "{m:?}");
    }

    #[test]
    fn quick_calm_respects_the_refractory_after_a_collapse() {
        // A Build-up from 41 hits its 12-beat cap (collapse) around 53; the drop returns Rhythm; beat 64
        // (phrase start) has the hats gone over a weak kick: a quick Calm. Beat 65 is a groove, not
        // quiet, only 12 beats after the collapse: no Build-up, the Calm is undone.
        let params = DetectorParams {
            buildup_max_beats: 12,
            ..all_rules()
        };
        let m = quick_n(
            72,
            0,
            params,
            |k| match k {
                ..=39 | 54..=63 => 1.0,
                40..=53 => 0.2,
                _ => 0.4,
            },
            |k| match k {
                40..=53 | 65.. => 10.0,
                64 => -20.0,
                _ => 0.0,
            },
            |_| false,
        );
        assert_eq!(m[63], Moment::Rhythm, "{m:?}");
        assert_eq!(m[64], Moment::Calm, "{m:?}");
        assert_eq!(m[65], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn quick_build_up_with_an_unclear_beat_two_returns_to_rhythm_without_a_teaser() {
        // Beat 32 is a groove build-up (weak kick, loud hats); beat 33 is not full, not quiet and not a
        // groove (medium kick, normal hats): undone to Rhythm, and that undo is not a return, so the
        // weak kicks after it (a teaser if armed) stay Rhythm.
        let m = quick(
            0,
            NO_SOFT,
            |k| match k {
                ..=31 => 1.0,
                32 => 0.4,
                _ => 0.3,
            },
            |k| if k == 32 { 10.0 } else { 0.0 },
        );
        assert_eq!(m[32], Moment::BuildUp, "{m:?}");
        assert!(m[33..48].iter().all(|&x| x == Moment::Rhythm), "{m:?}");
    }

    // The tuned scenarios again with clock positions (the app always passes them).

    #[test]
    fn at_steady_four_on_the_floor_stays_rhythm() {
        let o = groove_at(64, |_| true, |_| 0.0);
        assert!(moments(&o).iter().all(|&m| m == Moment::Rhythm));
    }

    #[test]
    fn at_kick_gone_enters_calm_on_the_phrase_start() {
        let m = moments(&groove_at(48, |k| k < 32, |_| 0.0));
        assert!(m[..32].iter().all(|&m| m == Moment::Rhythm), "{m:?}");
        assert!(m[32..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn at_drop_without_hats_stays_rhythm() {
        let o = groove_at(48, |_| true, |k| if k < 32 { 0.0 } else { -20.0 });
        assert!(moments(&o).iter().all(|&m| m == Moment::Rhythm));
    }

    #[test]
    fn at_hats_dropping_with_the_kick_band_weaker_enter_calm() {
        let lens = beats(128.0, 48);
        let sig = synth_gain(
            &lens,
            |k| if k < 32 { 1.0 } else { 0.3 },
            |_| true,
            |k| if k < 32 { 0.0 } else { -20.0 },
        );
        let m = moments(&drive_at(&sig, &lens));
        assert!(m[..32].iter().all(|&m| m == Moment::Rhythm), "{m:?}");
        assert!(m[32..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn at_one_bar_teaser_returns_to_calm() {
        let lens = beats(128.0, 72);
        let sig = synth_gain(
            &lens,
            |k| match k {
                32..=47 => 0.0,
                52.. => 0.3,
                _ => 1.0,
            },
            |_| true,
            |_| 0.0,
        );
        let m = moments(&drive_at(&sig, &lens));
        assert_eq!(m[49], Moment::Rhythm, "{m:?}");
        assert_eq!(m[53], Moment::Rhythm, "{m:?}");
        assert!(m[54..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn at_riser_in_a_break_enters_buildup() {
        let m = moments(&groove_at(72, |k| k < 32, riser_hats(0.0)));
        assert!(m[33..59].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert!(m[59..].iter().all(|&m| m == Moment::BuildUp), "{m:?}");
    }

    #[test]
    fn at_a_riser_with_a_dip_is_a_late_buildup() {
        let o = groove_at(
            66,
            |k| k < 32,
            |k| match k {
                0..=31 => 0.0,
                32..=47 => -20.0,
                48..=51 => -8.0,
                52..=55 => -14.0,
                _ => -4.0,
            },
        );
        let m = moments(&o);
        // Contradicts the no-position test: late in the phrase three bars are enough, and the dip bar
        // (-14) followed by two bars at -4 is a 10 dB rise ending near the groove, so it is a riser.
        assert!(m[33..63].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert!(m[63..].iter().all(|&m| m == Moment::BuildUp), "{m:?}");
    }

    #[test]
    fn at_sudden_kick_return_after_risers_is_a_drop() {
        let o = groove_at(
            64,
            |k| !(32..55).contains(&k),
            |k| if k < 55 { ramp(k.min(51)) } else { 0.0 },
        );
        let m = moments(&o);
        assert_eq!(m[55], Moment::BuildUp, "{m:?}");
        assert_eq!(m[56], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn at_full_beats_return_to_rhythm_after_two() {
        let m = moments(&groove_at(48, |k| !(32..36).contains(&k), |_| 0.0));
        assert!(m[32..36].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert_eq!(m[36], Moment::Calm, "{m:?}");
        assert_eq!(m[37], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn a_beat_without_frames_ends_the_quick_mark() {
        let m = quick_n(
            36,
            0,
            all_rules(),
            |k| if k == 32 { 0.0 } else { 1.0 },
            |_| 0.0,
            |k| k == 33,
        );
        assert_eq!(m[32], Moment::Calm, "{m:?}");
        assert_eq!(m[34], Moment::Calm, "{m:?}");
    }

    #[test]
    fn quiet_phrase_one_is_calm_at_once() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if k < 32 { 1.0 } else { 0.0 },
            |_| 0.0,
        );
        assert_eq!(m[31], Moment::Rhythm, "{m:?}");
        assert_eq!(m[32], Moment::Calm, "{m:?}");
    }

    #[test]
    fn quiet_bar_one_mid_phrase_waits_as_today() {
        // Beat 32 closes at bar 3 of the phrase.
        let m = quick(
            8,
            PositionRules::ALL,
            |k| if k < 32 { 1.0 } else { 0.0 },
            |_| 0.0,
        );
        assert_eq!(m[32], Moment::Rhythm, "{m:?}");
        assert_eq!(m[33], Moment::Calm, "{m:?}");
    }

    #[test]
    fn phrase_cut_returns_on_beat_two() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if k == 32 { 0.0 } else { 1.0 },
            |_| 0.0,
        );
        assert_eq!(m[32], Moment::Calm, "{m:?}");
        assert_eq!(m[33], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn groove_buildup_on_phrase_one_is_buildup_at_once() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if k < 32 { 1.0 } else { 0.4 },
            |k| if k < 32 { 0.0 } else { 10.0 },
        );
        assert_eq!(m[31], Moment::Rhythm, "{m:?}");
        assert_eq!(m[32], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn quick_calm_that_holds_follows_normal_rules() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| if k < 32 { 1.0 } else { 0.0 },
            |_| 0.0,
        );
        assert!(m[32..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn buildup_quiet_on_phrase_one_stays_buildup() {
        let m = quick(
            0,
            PositionRules::ALL,
            |k| {
                if k < 24 {
                    1.0
                } else if k < 32 {
                    0.4
                } else {
                    0.0
                }
            },
            |k| if k < 24 { 0.0 } else { 10.0 },
        );
        assert_eq!(m[31], Moment::BuildUp, "{m:?}");
        assert_eq!(m[32], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn phrase_quick_off_matches_today() {
        let rules = PositionRules {
            phrase_quick: false,
            ..PositionRules::ALL
        };
        let m = quick(0, rules, |k| if k < 32 { 1.0 } else { 0.0 }, |_| 0.0);
        assert_eq!(m[32], Moment::Rhythm, "{m:?}");
        assert_eq!(m[33], Moment::Calm, "{m:?}");
    }

    #[test]
    fn kick_roll_without_sub_stays_buildup() {
        let m = return_at(56, 64, PositionRules::ALL);
        assert_eq!(m[56], Moment::BuildUp, "{m:?}");
    }

    #[test]
    fn bar_drop_off_needs_two() {
        let rules = PositionRules {
            bar_drop: false,
            ..PositionRules::ALL
        };
        let m = return_at(56, 56, rules);
        assert_eq!(m[56], Moment::BuildUp, "{m:?}");
        assert_eq!(m[57], Moment::Rhythm, "{m:?}");
    }

    #[test]
    fn highs_only_return_needs_a_whole_bar() {
        // Kick band 6 dB down and hats gone for 8 beats; then the hats are back (the kick rises
        // only 6 dB, not a kick jump).
        let lens = beats(128.0, 56);
        let sig = synth_gain(
            &lens,
            |k| if (32..40).contains(&k) { 0.5 } else { 1.0 },
            |_| true,
            |k| if (32..40).contains(&k) { -20.0 } else { 0.0 },
        );
        let o = drive(&sig, &lens);
        let m = moments(&o);
        assert_eq!(m[33], Moment::Calm);
        assert_eq!(m[42], Moment::Calm, "hats back for 3 beats: {m:?}");
        assert_eq!(m[43], Moment::Rhythm, "{:?}", &o[39..45]);
    }

    #[test]
    fn quieter_groove_returns_after_24_near_beats() {
        // Break, then the groove comes back 6 dB quieter: no jump, so it needs 6 bars.
        let lens = beats(128.0, 100);
        let sig = synth_gain(
            &lens,
            |k| match k {
                0..=39 => 1.0,
                40..=43 => 0.0,
                _ => 0.5,
            },
            |_| true,
            |k| if k < 44 { 0.0 } else { -6.0 },
        );
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[41], Moment::Calm);
        let back = m[44..]
            .iter()
            .position(|&x| x == Moment::Rhythm)
            .map(|i| i + 44);
        assert_eq!(back, Some(70), "{m:?}");
    }

    #[test]
    fn thin_groove_enters_calm() {
        // Kick 6 dB and hats 10 dB down: neither is gone, but together they are thin.
        let lens = beats(128.0, 48);
        let sig = synth_gain(
            &lens,
            |k| if k < 32 { 1.0 } else { 0.5 },
            |_| true,
            |k| if k < 32 { 0.0 } else { -10.0 },
        );
        let m = moments(&drive(&sig, &lens));
        assert_eq!(m[35], Moment::Rhythm);
        assert_eq!(m[36], Moment::Calm, "{m:?}");
    }

    #[test]
    fn short_gap_flips_at_most_once() {
        let o = groove(64, |k| !(32..36).contains(&k), |_| 0.0);
        let m = moments(&o);
        let flips = m.windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!(flips, 2, "{m:?}");
        assert_eq!(m[63], Moment::Rhythm);
    }

    fn with_silence_after(n_groove: usize, n_total: usize) -> Out {
        let lens = beats(128.0, n_total);
        let mut sig = synth(&lens, |_| true, |_| true, |_| 0.0);
        let cut: usize = lens[..n_groove].iter().sum();
        sig[cut..].fill(0.0);
        drive(&sig, &lens)
    }

    #[test]
    fn silence_yields_calm_without_nan() {
        let o = with_silence_after(32, 48);
        assert!(all_finite(&o));
        let m = moments(&o);
        assert_eq!(m[32], Moment::Rhythm);
        assert_eq!(m[33], Moment::Calm, "{:?}", &o[30..36]);
    }

    #[test]
    fn cold_silence_stays_finite() {
        let lens = beats(128.0, 16);
        let o = drive(&vec![0.0; lens.iter().sum()], &lens);
        assert!(all_finite(&o));
    }

    #[test]
    fn clipped_input_stays_finite() {
        let lens = beats(128.0, 32);
        let sig: Vec<f32> = synth(&lens, |_| true, |_| true, |_| 0.0)
            .iter()
            .map(|x| (x * 100.0).clamp(-1.0, 1.0))
            .collect();
        assert!(all_finite(&drive(&sig, &lens)));
    }

    #[test]
    fn features_follow_variable_beat_interval() {
        let lens: Vec<usize> = (0..40)
            .map(|i| if i % 2 == 0 { 22_080 } else { 23_040 }) // 0.46 s / 0.48 s
            .collect();
        let o = drive(&synth(&lens, |_| true, |_| true, |_| 0.0), &lens);
        assert!(moments(&o).iter().all(|&m| m == Moment::Rhythm));
        let k: Vec<f32> = o[8..].iter().map(|r| r.1.unwrap().kick_db).collect();
        let (lo, hi) = k
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(hi - lo < 1.5, "kick_db spread {lo}..{hi}");
    }

    #[test]
    fn beat_without_frames_keeps_moment() {
        let o = with_silence_after(32, 36);
        assert_eq!(o[35].0, Moment::Calm);
        let mut d = MomentDetector::new(DetectorParams::default(), 0.0058);
        assert_eq!(d.on_beat(None), (Moment::Rhythm, None));
        d.moment = Moment::Calm;
        assert_eq!(d.on_beat(None), (Moment::Calm, None));
        assert_eq!(d.moment(), Moment::Calm);
    }

    /// The cause the detector reports on the first beat that enters `to`.
    fn cause_into(
        sig: &[f32],
        lens: &[usize],
        params: DetectorParams,
        closed: impl Fn(usize) -> Option<Position>,
        to: Moment,
    ) -> Option<Cause> {
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(params, a.hop_len() as f32 / FS as f32);
        assert_eq!(d.cause(), None);
        let (mut pos, mut prev) = (0, d.moment());
        for (i, &len) in lens.iter().enumerate() {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            let (m, _) = d.on_beat(closed(i));
            if m == to && prev != to {
                return d.cause();
            }
            prev = m;
        }
        panic!("never entered {to:?}");
    }

    fn cause_of(
        n: usize,
        kick: impl Fn(usize) -> bool,
        high: impl Fn(usize) -> f32,
        to: Moment,
    ) -> Option<Cause> {
        let lens = beats(128.0, n);
        let sig = synth(&lens, kick, |_| true, high);
        cause_into(&sig, &lens, DetectorParams::default(), |_| None, to)
    }

    #[test]
    fn cause_of_a_quiet_break_is_quiet() {
        let c = cause_of(48, |k| k < 32, |_| 0.0, Moment::Calm);
        assert_eq!(c, Some(Cause::Quiet));
    }

    #[test]
    fn cause_of_a_slow_or_kick_return() {
        let c = cause_of(48, |k| !(32..36).contains(&k), |_| 0.0, Moment::Rhythm);
        assert!(
            matches!(c, Some(Cause::KickDrop | Cause::SlowReturn)),
            "{c:?}"
        );
    }

    #[test]
    fn cause_of_a_riser_buildup_is_riser() {
        let c = cause_of(72, |k| k < 32, riser_hats(0.0), Moment::BuildUp);
        assert_eq!(c, Some(Cause::Riser));
    }

    #[test]
    fn cause_of_an_approach_buildup_is_approach() {
        let c = cause_of(90, |k| k < 32, late_hats(70), Moment::BuildUp);
        assert_eq!(c, Some(Cause::Approach));
    }

    #[test]
    fn cause_of_a_kick_jump_is_kick_drop() {
        let c = cause_of(
            64,
            |k| !(32..55).contains(&k),
            |k| if k < 55 { ramp(k.min(51)) } else { 0.0 },
            Moment::Rhythm,
        );
        assert_eq!(c, Some(Cause::KickDrop));
    }

    #[test]
    fn cause_of_a_collapse_and_of_a_timeout() {
        let lens = beats(128.0, 160);
        let sig = synth_gain(
            &lens,
            |k| if k < 40 { 1.0 } else { 0.3 },
            |_| true,
            |k| if (40..50).contains(&k) { 20.0 } else { 0.0 },
        );
        let c = cause_into(
            &sig,
            &lens,
            DetectorParams::default(),
            |_| None,
            Moment::Calm,
        );
        assert_eq!(c, Some(Cause::Collapse));
        let sig = synth_gain(
            &lens,
            |k| if k < 40 { 1.0 } else { 0.4 },
            |_| true,
            |k| {
                if k < 40 { 0.0 } else { 10.0 }
            },
        );
        let c = cause_into(
            &sig,
            &lens,
            DetectorParams::default(),
            |_| None,
            Moment::Calm,
        );
        assert_eq!(c, Some(Cause::Timeout));
    }

    #[test]
    fn progress_counts_the_bars_and_db_of_a_rising_riser() {
        let lens = beats(128.0, 60);
        let sig = synth(&lens, |k| k < 32, |_| true, riser_hats(0.0));
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(DetectorParams::default(), a.hop_len() as f32 / FS as f32);
        let mut pos = 0;
        let mut at = Vec::new();
        for &len in &lens {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            d.on_beat(None);
            at.push(d.progress());
        }
        assert_eq!(at[0].high_bar_db, None);
        let flat = at[31];
        assert!(flat.riser_rise_db.abs() < 1.0, "{flat:?}");
        let p = at[59];
        assert_eq!(p.riser_bars, p.riser_need_bars, "{p:?}");
        assert!(p.riser_rise_db >= p.riser_need_db, "{p:?}");
        assert!(p.high_bar_db.is_some(), "{p:?}");
    }

    /// Moment and progress after every beat, with clock positions (`off` shifts the beat counter).
    fn progress_run(
        sig: &[f32],
        lens: &[usize],
        params: DetectorParams,
        off: u64,
    ) -> Vec<(Moment, Progress)> {
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(params, a.hop_len() as f32 / FS as f32);
        let mut pos = 0;
        let mut out = Vec::new();
        for (i, &len) in lens.iter().enumerate() {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            let (m, _) = d.on_beat(Some(Position::at(i as u64 + off, false, PhraseBars::Eight)));
            out.push((m, d.progress()));
        }
        out
    }

    #[test]
    fn progress_shows_every_riser_condition_met_when_a_three_bar_riser_fires() {
        let hats = |k: usize| match k {
            0..=31 => 0.0,
            32..=75 => -20.0,
            76..=79 => -10.0,
            80..=83 => -16.0,
            84..=87 => -9.0,
            _ => -2.0,
        };
        let lens = beats(128.0, 100);
        let sig = synth(&lens, |k| k < 32, |_| true, hats);
        let run = progress_run(&sig, &lens, DetectorParams::default(), 0);
        let fired = run.iter().position(|(m, _)| *m == Moment::BuildUp).unwrap();
        let p = run[fired].1;
        assert_eq!(p.riser_need_bars, 3, "{p:?}");
        assert!(p.riser_bars >= p.riser_need_bars, "{p:?}");
        assert!(p.riser_rise_db >= p.riser_need_db, "{p:?}");
        assert!(p.riser_near_ref, "{p:?}");
    }

    #[test]
    fn progress_shows_every_approach_condition_met_when_the_approach_fires() {
        let lens = beats(128.0, 90);
        let sig = synth(&lens, |k| k < 32, |_| true, late_hats(70));
        let run = progress_run(&sig, &lens, DetectorParams::default(), 0);
        let fired = run.iter().position(|(m, _)| *m == Moment::BuildUp).unwrap();
        let p = run[fired].1;
        assert!(p.approach_calm_bars >= p.approach_need_bars, "{p:?}");
        assert!(p.approach_above_db >= p.approach_need_above_db, "{p:?}");
        assert!(p.approach_rise_db >= p.approach_need_rise_db, "{p:?}");
    }

    /// Adds a 20 ms Hann burst at 775 Hz (the middle mid band) starting at `at`.
    fn add_burst(sig: &mut [f32], at: usize) {
        for i in 0..960 {
            let env = (std::f32::consts::PI * i as f32 / 960.0).sin().powi(2);
            sig[at + i] += 0.3 * env * (std::f32::consts::TAU * 775.0 * i as f32 / FS as f32).sin();
        }
    }

    /// A groove for 32 beats, then a Calm (no kick, flat hats) with `rate(beat)` bursts spread over each beat.
    fn roll(lens: &[usize], rate: impl Fn(usize) -> usize) -> Vec<f32> {
        let mut sig = synth(lens, |k| k < 32, |_| true, |_| 0.0);
        let mut start = 0;
        for (k, &len) in lens.iter().enumerate() {
            let n = rate(k);
            for j in 0..n {
                add_burst(&mut sig, start + 1000 + j * ((len - 2000) / n));
            }
            start += len;
        }
        sig
    }

    /// One burst per beat up to beat 36, then the rate doubles each bar (2, 4, 8 per beat); beat `i` closes
    /// at clock beat `i`. Three bars of rise (1, 2, 4) close at beat 43, in the Calm that began at 32.
    fn doubling(k: usize) -> usize {
        1 << ((k.saturating_sub(32)) / 4).min(3)
    }

    fn flux_params(on: bool) -> DetectorParams {
        DetectorParams {
            rules: PositionRules {
                mid_flux: on,
                ..PositionRules::ALL
            },
            ..DetectorParams::default()
        }
    }

    #[allow(clippy::unnecessary_wraps)] // the shape `drive_with` wants
    fn at_clock(i: usize) -> Option<Position> {
        Some(Position::at(i as u64, false, PhraseBars::Eight))
    }

    #[test]
    fn mid_rules_are_off_by_default() {
        const {
            assert!(!PositionRules::ALL.mid_flux && !PositionRules::ALL.mid_hits);
            assert!(!PositionRules::NONE.mid_flux && !PositionRules::NONE.mid_hits);
        }
        assert!(!DetectorParams::default().rules.mid_flux);
    }

    #[test]
    fn rising_attacks_in_calm_are_buildup() {
        let lens = beats(128.0, 56);
        let sig = roll(&lens, doubling);
        let on = drive_with(&sig, &lens, flux_params(true), at_clock);
        let m = moments(&on);
        assert!(m[33..43].iter().all(|&m| m == Moment::Calm), "{m:?}");
        assert_eq!(m[43], Moment::BuildUp, "{m:?}");
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(flux_params(true), 0.0);
        let mut pos = 0;
        for (i, &len) in lens.iter().enumerate().take(44) {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            d.on_beat(at_clock(i));
        }
        assert_eq!(d.cause(), Some(Cause::Attacks));
        let off = drive_with(&sig, &lens, flux_params(false), at_clock);
        assert!(moments(&off)[33..].iter().all(|&m| m == Moment::Calm));
    }

    #[test]
    fn steady_attacks_stay_calm() {
        let lens = beats(128.0, 56);
        let sig = roll(&lens, |_| 4);
        let m = moments(&drive_with(&sig, &lens, flux_params(true), at_clock));
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn attack_level_does_not_depend_on_tempo() {
        // The same bursts per second: the per-hop mean does not care how long a beat is.
        let level = |bpm: f32| {
            let lens = beats(bpm, 40);
            let mut sig = synth(&lens, |_| true, |_| true, |_| 0.0);
            for j in 0..sig.len() / 6000 - 1 {
                add_burst(&mut sig, 1000 + j * 6000);
            }
            let mut a = BandAnalyzer::new(FS);
            let mut d = MomentDetector::new(DetectorParams::default(), 0.0);
            let mut pos = 0;
            for &len in &lens {
                a.process(&sig[pos..pos + len], &mut |f| d.push(f));
                pos += len;
                d.on_beat(None);
            }
            d.mid_beat().attack_db[1]
        };
        let (a, b) = (level(120.0), level(140.0));
        assert!(a > -60.0 && (a - b).abs() < 1.0, "{a} vs {b}");
    }

    #[test]
    fn a_clock_gap_restarts_the_mid_bars() {
        let lens = beats(128.0, 56);
        let sig = roll(&lens, doubling);
        let gap = |i: usize| {
            Some(Position::at(
                i as u64 + if i >= 42 { 2 } else { 0 },
                false,
                PhraseBars::Eight,
            ))
        };
        let plain = moments(&drive_with(&sig, &lens, flux_params(true), at_clock));
        assert_eq!(plain[43], Moment::BuildUp, "{plain:?}");
        // The gap drops the half bar being counted: the rise is not complete until a bar later.
        let with = moments(&drive_with(&sig, &lens, flux_params(true), gap));
        assert!(with[33..=44].iter().all(|&m| m == Moment::Calm), "{with:?}");
        assert_eq!(with[45], Moment::BuildUp, "{with:?}");
    }
    fn hit_params(on: bool) -> DetectorParams {
        DetectorParams {
            rules: PositionRules {
                mid_hits: on,
                ..PositionRules::ALL
            },
            ..DetectorParams::default()
        }
    }

    /// Bursts per beat: 1 in the groove, then 2, 4, 8 per bar from the Calm's first bar.
    fn hit_doubling(k: usize) -> usize {
        if k < 32 {
            1
        } else {
            2 << ((k - 32) / 4).min(2)
        }
    }

    #[test]
    fn doubling_hits_in_calm_are_buildup() {
        let lens = beats(128.0, 56);
        let sig = roll(&lens, hit_doubling);
        let on = moments(&drive_with(&sig, &lens, hit_params(true), at_clock));
        assert!(on[33..35].iter().all(|&m| m == Moment::Calm), "{on:?}");
        assert!(on[35..].contains(&Moment::BuildUp), "{on:?}");
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(hit_params(true), a.hop_len() as f32 / FS as f32);
        let mut pos = 0;
        for (i, &len) in lens.iter().enumerate() {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            d.on_beat(at_clock(i));
            if d.moment() == Moment::BuildUp {
                break;
            }
        }
        assert_eq!(d.cause(), Some(Cause::Hits));
        let off = drive_with(&sig, &lens, hit_params(false), at_clock);
        assert!(moments(&off)[33..].iter().all(|&m| m == Moment::Calm));
    }

    #[test]
    fn steady_hits_stay_calm() {
        let lens = beats(128.0, 56);
        let sig = roll(&lens, |_| 4);
        let m = moments(&drive_with(&sig, &lens, hit_params(true), at_clock));
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    #[test]
    fn sparse_hits_stay_calm() {
        // 1 then 1.5 per beat: below `hit_min_per_beat` even though it rises.
        let lens = beats(128.0, 56);
        let sig = roll(&lens, |k| if k < 36 || k % 2 == 0 { 1 } else { 2 });
        let m = moments(&drive_with(&sig, &lens, hit_params(true), at_clock));
        assert!(m[33..].iter().all(|&m| m == Moment::Calm), "{m:?}");
    }

    /// Hits counted over one beat of `sig` with a gap of `gap_ms`.
    fn hits_in(sig: &[f32], gap_ms: f32) -> [u16; 3] {
        let params = DetectorParams {
            hit_gap_ms: gap_ms,
            ..hit_params(true)
        };
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(params, a.hop_len() as f32 / FS as f32);
        a.process(sig, &mut |f| d.push(f));
        d.on_beat(None);
        d.mid_beat().hits
    }

    #[test]
    fn hits_closer_than_the_gap_count_once() {
        let mut sig = vec![0.0; 20_000];
        add_burst(&mut sig, 4000);
        add_burst(&mut sig, 4960);
        assert_eq!(hits_in(&sig, 40.0)[1], 1);
        // Control: bursts 100 ms apart are two hits.
        let mut sig = vec![0.0; 20_000];
        add_burst(&mut sig, 4000);
        add_burst(&mut sig, 8800);
        assert_eq!(hits_in(&sig, 40.0)[1], 2);
    }

    fn frame(mid: f32, attack: f32) -> HopFrame {
        HopFrame {
            kick: 0.0,
            sub: 0.0,
            high: 0.0,
            onset: 0.0,
            mids: [mid; 3],
            mid_attack: [attack; 3],
        }
    }

    #[test]
    fn a_silent_band_counts_no_hits() {
        let mut d = MomentDetector::new(hit_params(true), 0.0058);
        for _ in 0..200 {
            d.push(frame(3e-4, 1.0)); // -70 dBFS
        }
        d.on_beat(None);
        let m = d.mid_beat();
        assert_eq!(m.hits, [0; 3]);
        assert!(
            m.attack_db
                .iter()
                .chain(&m.attack_ref_db)
                .all(|v| v.is_finite())
        );
    }

    #[test]
    fn reset_keeps_the_hop_and_clears_the_average() {
        let mut d = MomentDetector::new(hit_params(true), 0.0058);
        // A long run of loud attacks lifts the moving average far above 1.
        for _ in 0..600 {
            d.push(frame(0.01, 1.0));
        }
        d.reset();
        d.push(frame(0.01, 1.0));
        for _ in 0..2 {
            d.push(frame(0.01, 0.0));
        }
        d.push(frame(0.01, 1.0)); // 3 hops later: inside the 40 ms gap
        d.on_beat(None);
        assert_eq!(d.mid_beat().hits, [1; 3]);
    }

    #[test]
    fn a_roll_right_after_import_refs_has_no_mid_reference_yet() {
        let lens = beats(128.0, 56);
        // Calm from the first beat, bursts doubling every bar: the imported refs carry no mid history.
        let mut sig = synth(&lens, |_| false, |_| true, |_| 0.0);
        let mut start = 0;
        for (k, &len) in lens.iter().enumerate() {
            let n = 1 << (k / 4).min(3);
            for j in 0..n {
                add_burst(&mut sig, start + 1000 + j * ((len - 2000) / n));
            }
            start += len;
        }
        let mut a = BandAnalyzer::new(FS);
        let mut d = MomentDetector::new(flux_params(true), a.hop_len() as f32 / FS as f32);
        d.import_refs(&LearnedRefs {
            kick: vec![-20.0; 64],
            sub: vec![-20.0; 64],
            high: vec![-30.0; 64],
        });
        let mut pos = 0;
        let mut calm = false;
        for (i, &len) in lens.iter().enumerate() {
            a.process(&sig[pos..pos + len], &mut |f| d.push(f));
            pos += len;
            calm |= d.on_beat(at_clock(i)).0 == Moment::Calm;
            assert_ne!(d.cause(), Some(Cause::Attacks), "beat {i}");
        }
        assert!(
            calm,
            "the roll must reach a Calm for the check to mean anything"
        );
    }
}

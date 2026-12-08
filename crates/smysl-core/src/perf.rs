//! Performance data (RFC SMYSL-11 §5): what a stage did, and how fast.
//!
//! A [`Meter`] hears about work as it is done: [`Meter::done`] counts units of work and bytes,
//! [`Meter::begin`] and [`Meter::end`] bracket one operation. Nothing here reads a clock
//! (guarantee A2: clocks are passed in). A [`Recorder`] is the meter this crate provides: it
//! is given a clock, a function returning nanoseconds from any fixed origin, and keeps per
//! stage totals, rates over sliding windows and latency histograms, which
//! [`Recorder::snapshot`] copies out.
//!
//! A meter is the caller's, for a scope: [`observe`] runs a closure with a meter hearing the
//! work done on that thread, and puts back what was there before. Outside the closure, and on
//! other threads, there is nothing to hear (guarantee A2: no global state).
//!
//! **Counting.** A stage's units are counted where its work is done, once. A latency is
//! inclusive: an operation that calls another stage's (a check verifying quotes) includes its
//! time. Model time is its own stage and is never inside another's.
//!
//! **Adding to [`Meter`].** The trait is open, so an embedder can forward to their own
//! metrics. A method added later comes with a default that does nothing.
//!
//! A meter cannot reach an output. Its methods return nothing a caller could branch on, and
//! [`Meter::begin`]'s ticket is opaque to the caller, who only hands it back.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

/// An operation smysl performs, each with one unit of work (RFC SMYSL-11 §3).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// Telemetry records read: spans, log lines, metric samples, change snapshots.
    IngestTel,
    /// Text parts added to a library: chapters, verses, messages.
    IngestText,
    /// Units staged from a document.
    IngestDoc,
    /// Files imported into a library.
    IngestLib,
    /// Tokens indexed.
    Index,
    /// Records appended to a store.
    Append,
    /// Claims and hypotheses appended to a ledger.
    LedgerClaim,
    /// Quotes verified against their source (rule TQ).
    LedgerQuote,
    /// Units checked.
    Check,
    /// Queries answered.
    Query,
    /// Packs built.
    Pack,
    /// Measures computed.
    Measure,
    /// Signatures made.
    Sign,
    /// Signatures checked.
    Verify,
    /// Model calls, whose time is the model's and never smysl's.
    Model,
}

impl Stage {
    /// Every stage, in a fixed order.
    pub const ALL: [Stage; 15] = [
        Stage::IngestTel,
        Stage::IngestText,
        Stage::IngestDoc,
        Stage::IngestLib,
        Stage::Index,
        Stage::Append,
        Stage::LedgerClaim,
        Stage::LedgerQuote,
        Stage::Check,
        Stage::Query,
        Stage::Pack,
        Stage::Measure,
        Stage::Sign,
        Stage::Verify,
        Stage::Model,
    ];

    /// The stage's name, as RFC SMYSL-11 §3 writes it.
    pub fn name(self) -> &'static str {
        match self {
            Stage::IngestTel => "ingest.tel",
            Stage::IngestText => "ingest.text",
            Stage::IngestDoc => "ingest.doc",
            Stage::IngestLib => "ingest.lib",
            Stage::Index => "index",
            Stage::Append => "append",
            Stage::LedgerClaim => "ledger.claim",
            Stage::LedgerQuote => "ledger.quote",
            Stage::Check => "check",
            Stage::Query => "query",
            Stage::Pack => "pack",
            Stage::Measure => "measure",
            Stage::Sign => "sign",
            Stage::Verify => "verify",
            Stage::Model => "model",
        }
    }

    fn index(self) -> usize {
        Stage::ALL
            .iter()
            .position(|s| *s == self)
            .expect("ALL holds every stage")
    }
}

/// What hears about work as it is done.
pub trait Meter: Send + Sync {
    /// `units` units of work and `bytes` bytes done at `stage`.
    fn done(&self, stage: Stage, units: u64, bytes: u64);
    /// One operation at `stage` begins; the ticket goes back to [`Meter::end`].
    fn begin(&self, stage: Stage) -> u64;
    /// The operation `ticket` names ends.
    fn end(&self, stage: Stage, ticket: u64);
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<dyn Meter>>> = const { RefCell::new(None) };
}

/// Runs `f` with `meter` hearing about the work it does on this thread, and puts back
/// whatever was there before, also when `f` panics (RFC SMYSL-11 §5.2).
///
/// A scope, not a setting: nothing outside `f`, and no other thread, sees the meter. A
/// library thread doing a scope's work carries it with [`current`] and `observe`.
pub fn observe<R>(meter: Arc<dyn Meter>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Arc<dyn Meter>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let prev = self.0.take();
            CURRENT.with(|c| *c.borrow_mut() = prev);
        }
    }
    let _restore = Restore(CURRENT.with(|c| c.borrow_mut().replace(meter)));
    f()
}

/// The meter observing this thread, if any.
pub fn current() -> Option<Arc<dyn Meter>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// `units` units of work and `bytes` bytes done at `stage`, told to this thread's meter.
pub fn done(stage: Stage, units: u64, bytes: u64) {
    CURRENT.with(|c| {
        if let Some(p) = c.borrow().as_ref() {
            p.done(stage, units, bytes);
        }
    });
}

/// One operation at `stage`, from now until the returned guard drops.
pub fn span(stage: Stage) -> Span {
    Span(current().map(|p| {
        let t = p.begin(stage);
        (p, stage, t)
    }))
}

/// An operation in progress; see [`span`].
#[must_use = "the operation ends when the span drops"]
pub struct Span(Option<(Arc<dyn Meter>, Stage, u64)>);

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((p, stage, t)) = self.0.take() {
            p.end(stage, t);
        }
    }
}

/// The windows rates and latencies are kept over, in seconds.
pub const WINDOWS: [u64; 3] = [1, 10, 60];
const SLOTS: usize = 60;
const NS: u64 = 1_000_000_000;
/// Latency buckets: four to each power of two, from 1 ns to about 2⁶⁴ ns.
const BUCKETS: usize = 256;

fn bucket(ns: u64) -> usize {
    if ns < 4 {
        return ns as usize;
    }
    let e = 63 - ns.leading_zeros() as usize;
    let sub = ((ns >> (e - 2)) & 3) as usize;
    (e - 1) * 4 + sub
}

/// The largest latency a bucket holds, which is what a percentile reports: never less than
/// the true value.
fn bucket_top(b: usize) -> u64 {
    if b < 4 {
        return b as u64;
    }
    let e = b / 4 + 1;
    let sub = (b % 4) as u64;
    let lo = (4 + sub) << (e - 2);
    lo + ((1u64 << (e - 2)) - 1)
}

#[derive(Clone)]
struct Slot {
    second: u64,
    units: u64,
    bytes: u64,
    ops: u64,
    hist: Option<Box<[u64; BUCKETS]>>,
}

impl Slot {
    fn empty() -> Slot {
        Slot {
            second: u64::MAX,
            units: 0,
            bytes: 0,
            ops: 0,
            hist: None,
        }
    }
}

struct Lane {
    units: u64,
    bytes: u64,
    ops: u64,
    in_flight: u64,
    max_ns: u64,
    hist: Box<[u64; BUCKETS]>,
    slots: Vec<Slot>,
}

impl Lane {
    fn new() -> Lane {
        Lane {
            units: 0,
            bytes: 0,
            ops: 0,
            in_flight: 0,
            max_ns: 0,
            hist: Box::new([0; BUCKETS]),
            slots: vec![Slot::empty(); SLOTS],
        }
    }

    fn slot(&mut self, second: u64) -> &mut Slot {
        let s = &mut self.slots[(second % SLOTS as u64) as usize];
        if s.second != second {
            *s = Slot::empty();
            s.second = second;
        }
        s
    }
}

/// Latency over a window: how many operations ended in it, and their percentiles in
/// nanoseconds, each the top of its histogram bucket (within 25 % above the true value).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Latency {
    pub ops: u64,
    pub p50_ns: u64,
    pub p90_ns: u64,
    pub p99_ns: u64,
}

fn latency(hist: &[u64; BUCKETS]) -> Latency {
    let ops: u64 = hist.iter().sum();
    if ops == 0 {
        return Latency::default();
    }
    let at = |q: u64| {
        // The smallest bucket whose cumulative count reaches q per mille of the total.
        let want = (ops * q).div_ceil(1000).max(1);
        let mut seen = 0;
        for (b, n) in hist.iter().enumerate() {
            seen += n;
            if seen >= want {
                return bucket_top(b);
            }
        }
        bucket_top(bucket(u64::MAX))
    };
    Latency {
        ops,
        p50_ns: at(500),
        p90_ns: at(900),
        p99_ns: at(990),
    }
}

/// One stage's figures in a [`Snapshot`].
#[derive(Clone, Debug, PartialEq)]
pub struct StageStats {
    pub stage: Stage,
    /// Units of work since the recorder started or was reset.
    pub units: u64,
    pub bytes: u64,
    /// Operations ended.
    pub ops: u64,
    /// Operations begun and not yet ended.
    pub in_flight: u64,
    /// Units of work a second over each of [`WINDOWS`].
    pub rate: [f64; 3],
    /// Latency over each of [`WINDOWS`].
    pub latency: [Latency; 3],
    /// Latency since the start, and the longest operation.
    pub latency_all: Latency,
    pub max_ns: u64,
}

/// A copy of a [`Recorder`]'s figures, for every stage that has done anything.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Nanoseconds since the recorder started or was reset.
    pub elapsed_ns: u64,
    pub stages: Vec<StageStats>,
}

impl Snapshot {
    /// The figures for `stage`, if it did anything.
    pub fn stage(&self, stage: Stage) -> Option<&StageStats> {
        self.stages.iter().find(|s| s.stage == stage)
    }
}

/// The clock a [`Recorder`] is given: nanoseconds from a fixed origin, never decreasing.
pub type Clock = Box<dyn Fn() -> u64 + Send + Sync>;

/// A [`Meter`] that keeps totals, sliding-window rates and latency histograms per stage.
pub struct Recorder {
    clock: Clock,
    start: Mutex<u64>,
    lanes: Vec<Mutex<Lane>>,
}

impl Recorder {
    /// A recorder reading `clock`.
    pub fn new(clock: Clock) -> Recorder {
        let start = clock();
        Recorder {
            clock,
            start: Mutex::new(start),
            lanes: Stage::ALL.iter().map(|_| Mutex::new(Lane::new())).collect(),
        }
    }

    fn now(&self) -> (u64, u64) {
        let start = *self.start.lock().unwrap_or_else(|e| e.into_inner());
        let t = (self.clock)().saturating_sub(start);
        (t, t / NS)
    }

    fn lane(&self, stage: Stage) -> std::sync::MutexGuard<'_, Lane> {
        self.lanes[stage.index()]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Zero every figure and start the clock again.
    pub fn reset(&self) {
        *self.start.lock().unwrap_or_else(|e| e.into_inner()) = (self.clock)();
        for l in &self.lanes {
            *l.lock().unwrap_or_else(|e| e.into_inner()) = Lane::new();
        }
    }

    /// A copy of every figure, for the stages that have done anything.
    pub fn snapshot(&self) -> Snapshot {
        let (now, second) = self.now();
        let mut stages = Vec::new();
        for &stage in &Stage::ALL {
            let l = self.lane(stage).clone_figures();
            if l.units == 0 && l.ops == 0 && l.in_flight == 0 {
                continue;
            }
            let mut rate = [0.0; 3];
            let mut lat = [Latency::default(); 3];
            for (k, &w) in WINDOWS.iter().enumerate() {
                // The last `w` slots, the current one partial: they cover (w - 1) seconds and
                // the part of this one gone by, or less if the recorder is younger than that.
                let lo = second.saturating_sub(w - 1);
                let mut units = 0;
                let mut hist = [0u64; BUCKETS];
                for s in l
                    .slots
                    .iter()
                    .filter(|s| s.second != u64::MAX && s.second >= lo && s.second <= second)
                {
                    units += s.units;
                    if let Some(h) = &s.hist {
                        for (a, b) in hist.iter_mut().zip(h.iter()) {
                            *a += b;
                        }
                    }
                }
                let covered = ((w - 1) * NS + now % NS).min(now) as f64 / NS as f64;
                rate[k] = if covered > 0.0 {
                    units as f64 / covered
                } else {
                    0.0
                };
                lat[k] = latency(&hist);
            }
            stages.push(StageStats {
                stage,
                units: l.units,
                bytes: l.bytes,
                ops: l.ops,
                in_flight: l.in_flight,
                rate,
                latency: lat,
                latency_all: latency(&l.hist),
                max_ns: l.max_ns,
            });
        }
        Snapshot {
            elapsed_ns: now,
            stages,
        }
    }
}

impl Lane {
    fn clone_figures(&self) -> Lane {
        Lane {
            units: self.units,
            bytes: self.bytes,
            ops: self.ops,
            in_flight: self.in_flight,
            max_ns: self.max_ns,
            hist: self.hist.clone(),
            slots: self.slots.clone(),
        }
    }
}

impl Meter for Recorder {
    fn done(&self, stage: Stage, units: u64, bytes: u64) {
        let (_, second) = self.now();
        let mut l = self.lane(stage);
        l.units += units;
        l.bytes += bytes;
        let s = l.slot(second);
        s.units += units;
        s.bytes += bytes;
    }

    fn begin(&self, stage: Stage) -> u64 {
        let (t, _) = self.now();
        self.lane(stage).in_flight += 1;
        t
    }

    fn end(&self, stage: Stage, ticket: u64) {
        let (t, second) = self.now();
        let ns = t.saturating_sub(ticket);
        let b = bucket(ns);
        let mut l = self.lane(stage);
        l.in_flight = l.in_flight.saturating_sub(1);
        l.ops += 1;
        l.max_ns = l.max_ns.max(ns);
        l.hist[b] += 1;
        let s = l.slot(second);
        s.ops += 1;
        s.hist.get_or_insert_with(|| Box::new([0; BUCKETS]))[b] += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn manual() -> (Arc<AtomicU64>, Recorder) {
        let t = Arc::new(AtomicU64::new(0));
        let c = t.clone();
        (t, Recorder::new(Box::new(move || c.load(Ordering::SeqCst))))
    }

    #[test]
    fn a_meter_hears_only_its_scope() {
        let (t, r) = manual();
        let r = Arc::new(r);
        done(Stage::Check, 7, 0); // nobody observing: nothing, and no panic
        let out = observe(r.clone(), || {
            done(Stage::Check, 3, 30);
            let inner = Arc::new(manual().1);
            observe(inner.clone(), || done(Stage::Check, 100, 0));
            assert_eq!(
                inner.snapshot().stage(Stage::Check).map(|s| s.units),
                Some(100)
            );
            let _op = span(Stage::Check);
            t.store(5_000, Ordering::SeqCst);
            std::thread::spawn(|| {
                assert!(current().is_none());
                done(Stage::Check, 1000, 0)
            })
            .join()
            .expect("thread");
            42
        });
        assert_eq!(out, 42);
        assert!(current().is_none());
        let s = r.snapshot();
        let c = s.stage(Stage::Check).expect("check");
        assert_eq!((c.units, c.bytes, c.ops, c.max_ns), (3, 30, 1, 5_000));
        // Put back after a panic too.
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            observe(r.clone(), || panic!("in scope"))
        }));
        assert!(caught.is_err());
        assert!(current().is_none());
    }

    #[test]
    fn every_stage_has_one_name_and_its_place() {
        let names: std::collections::BTreeSet<_> = Stage::ALL.iter().map(|s| s.name()).collect();
        assert_eq!(names.len(), Stage::ALL.len());
        for (i, s) in Stage::ALL.iter().enumerate() {
            assert_eq!(s.index(), i);
        }
    }

    #[test]
    fn a_bucket_holds_what_its_top_says() {
        let mut last = 0;
        for ns in (0..5000u64).chain([1 << 20, (1 << 20) + 1, u64::MAX / 2, u64::MAX]) {
            let b = bucket(ns);
            assert!(b < BUCKETS, "{ns}");
            assert!(bucket_top(b) >= ns, "{ns} in {b}, top {}", bucket_top(b));
            assert!(b >= last, "monotone at {ns}");
            last = b;
            // Within a quarter above the value.
            assert!(
                bucket_top(b) as f64 <= (ns.max(3) as f64) * 1.25 + 1.0,
                "{ns}"
            );
        }
    }

    #[test]
    fn rates_follow_the_windows() {
        let (t, r) = manual();
        // 100 units a second for 30 seconds, then 10 a second for 5.
        for s in 0..35u64 {
            t.store(s * NS, Ordering::SeqCst);
            r.done(Stage::LedgerClaim, if s < 30 { 100 } else { 10 }, 0);
        }
        t.store(35 * NS - 1, Ordering::SeqCst);
        let st = r.snapshot();
        let c = st.stage(Stage::LedgerClaim).expect("claims");
        assert_eq!(c.units, 30 * 100 + 5 * 10);
        // Over 1 s: the last second's 10.
        assert!((c.rate[0] - 10.0).abs() < 0.1, "{:?}", c.rate);
        // Over 10 s: 5 s at 100 and 5 at 10.
        assert!((c.rate[1] - 55.0).abs() < 0.1, "{:?}", c.rate);
        // Over 60 s, the recorder is 35 s old: its whole life.
        assert!((c.rate[2] - 3050.0 / 35.0).abs() < 0.1, "{:?}", c.rate);
        assert!(st.stage(Stage::Check).is_none());
    }

    #[test]
    fn latency_is_a_percentile_of_what_ended() {
        let (t, r) = manual();
        for i in 0..100u64 {
            t.store(i * 1_000_000, Ordering::SeqCst);
            let k = r.begin(Stage::Query);
            t.store(i * 1_000_000 + 1000 * (i + 1), Ordering::SeqCst);
            r.end(Stage::Query, k);
        }
        let open = r.begin(Stage::Query);
        let q = r.snapshot();
        let q = q.stage(Stage::Query).expect("queries");
        assert_eq!((q.ops, q.in_flight, q.max_ns), (100, 1, 100_000));
        // 1 µs to 100 µs evenly: p50 about 50 µs, p99 about 99 µs, never below.
        assert!(
            (50_000..=62_500).contains(&q.latency_all.p50_ns),
            "{:?}",
            q.latency_all
        );
        assert!(
            (99_000..=123_750).contains(&q.latency_all.p99_ns),
            "{:?}",
            q.latency_all
        );
        assert_eq!(q.latency[2], q.latency_all);
        r.end(Stage::Query, open);
        r.reset();
        assert!(r.snapshot().stages.is_empty());
    }
}

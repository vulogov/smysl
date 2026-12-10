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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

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

    /// The stage's unit of work, singular, as RFC SMYSL-11 §3 counts it: `record`, `part`,
    /// `token`, `call`, …
    pub fn unit(self) -> &'static str {
        match self {
            Stage::IngestTel | Stage::Append => "record",
            Stage::IngestText => "part",
            Stage::IngestDoc | Stage::Check => "unit",
            Stage::IngestLib => "file",
            Stage::Index => "token",
            Stage::LedgerClaim => "claim",
            Stage::LedgerQuote => "quote",
            Stage::Query => "query",
            Stage::Pack => "pack",
            Stage::Measure => "measure",
            Stage::Sign | Stage::Verify => "signature",
            Stage::Model => "call",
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
    /// What this thread has told the meter, made visible to every thread. [`observe`] calls
    /// it as its scope ends; a meter that buffers per thread, as [`Recorder`] does, flushes
    /// here. The default does nothing.
    fn flush(&self) {}
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<dyn Meter>>> = const { RefCell::new(None) };
}

/// Runs `f` with `meter` hearing about the work it does on this thread, and puts back
/// whatever was there before, also when `f` panics (RFC SMYSL-11 §5.2). As the scope ends the
/// meter is told to [`Meter::flush`], so what `f` did is visible from any thread.
///
/// A scope, not a setting: nothing outside `f`, and no other thread, sees the meter. A
/// library thread doing a scope's work carries it with [`current`] and `observe`.
pub fn observe<R>(meter: Arc<dyn Meter>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Arc<dyn Meter>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let prev = self.0.take();
            let mine = CURRENT.with(|c| std::mem::replace(&mut *c.borrow_mut(), prev));
            if let Some(m) = mine {
                m.flush();
            }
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
    busy_ns: u64,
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
            busy_ns: 0,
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

impl Latency {
    /// No percentile above `max_ns`, the longest operation seen. A bucket's top can be above
    /// every operation in it, and a p50 printed beside a smaller maximum reads as an error;
    /// the true percentile is never above the maximum, so a capped one is still never below it.
    fn capped(self, max_ns: u64) -> Latency {
        Latency {
            ops: self.ops,
            p50_ns: self.p50_ns.min(max_ns),
            p90_ns: self.p90_ns.min(max_ns),
            p99_ns: self.p99_ns.min(max_ns),
        }
    }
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
    /// Nanoseconds inside the stage's ended operations, summed. Inclusive, as latency is (RFC
    /// SMYSL-11 §3): time in a stage nested inside another is in both. `units` over it is the
    /// stage's own rate, apart from the time spent outside it.
    pub busy_ns: u64,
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

    /// The snapshot in Prometheus' text exposition format (0.0.4), for a host program to serve
    /// from an endpoint of its own: smysl opens no socket (RFC SMYSL-11 §5.4, rule B).
    ///
    /// Every family is prefixed `smysl_` and labelled by `stage`, as §3 names it:
    /// - counters `smysl_stage_units_total`, `smysl_stage_bytes_total`,
    ///   `smysl_stage_operations_total` and `smysl_stage_busy_seconds_total`;
    /// - gauges `smysl_stage_in_flight`, `smysl_stage_rate` (units a second, labelled
    ///   `window` `1s`, `10s` or `60s`), `smysl_stage_window_latency_seconds` (labelled
    ///   `window` and `quantile`) and `smysl_stage_latency_max_seconds`;
    /// - the summary `smysl_stage_latency_seconds`, since the start: `quantile` 0.5, 0.9 and
    ///   0.99, `_sum` the busy seconds and `_count` the operations;
    /// - the gauge `smysl_elapsed_seconds`, with no label.
    ///
    /// Seconds are written exactly, from nanoseconds; no sample carries a timestamp, so the
    /// scrape is stamped when it is read. A pure function of the snapshot, families and stages
    /// in a fixed order.
    pub fn to_prometheus(&self) -> String {
        use std::fmt::Write as _;
        let mut o = String::new();
        let family = |o: &mut String, name: &str, ty: &str, help: &str| {
            let _ = writeln!(o, "# HELP {name} {help}");
            let _ = writeln!(o, "# TYPE {name} {ty}");
        };
        let quantiles = |l: &Latency| [("0.5", l.p50_ns), ("0.9", l.p90_ns), ("0.99", l.p99_ns)];

        family(
            &mut o,
            "smysl_elapsed_seconds",
            "gauge",
            "Seconds since the recorder started or was reset.",
        );
        let _ = writeln!(o, "smysl_elapsed_seconds {}", seconds(self.elapsed_ns));

        type Value = fn(&StageStats) -> String;
        let counters: [(&str, &str, Value); 4] = [
            (
                "smysl_stage_units_total",
                "Units of work done at a stage (RFC SMYSL-11 section 3).",
                |s| s.units.to_string(),
            ),
            (
                "smysl_stage_bytes_total",
                "Bytes a stage read or wrote.",
                |s| s.bytes.to_string(),
            ),
            (
                "smysl_stage_operations_total",
                "Operations a stage ended.",
                |s| s.ops.to_string(),
            ),
            (
                "smysl_stage_busy_seconds_total",
                "Seconds inside a stage's ended operations, nested stages included.",
                |s| seconds(s.busy_ns),
            ),
        ];
        for (name, help, value) in counters {
            family(&mut o, name, "counter", help);
            for s in &self.stages {
                let _ = writeln!(o, "{name}{{stage=\"{}\"}} {}", s.stage.name(), value(s));
            }
        }

        family(
            &mut o,
            "smysl_stage_in_flight",
            "gauge",
            "Operations a stage began and has not ended.",
        );
        for s in &self.stages {
            let _ = writeln!(
                o,
                "smysl_stage_in_flight{{stage=\"{}\"}} {}",
                s.stage.name(),
                s.in_flight
            );
        }

        family(
            &mut o,
            "smysl_stage_rate",
            "gauge",
            "Units of work a second over a sliding window.",
        );
        for s in &self.stages {
            for (w, r) in WINDOWS.iter().zip(s.rate) {
                let _ = writeln!(
                    o,
                    "smysl_stage_rate{{stage=\"{}\",window=\"{w}s\"}} {r}",
                    s.stage.name()
                );
            }
        }

        family(
            &mut o,
            "smysl_stage_window_latency_seconds",
            "gauge",
            "A stage's latency percentiles over a sliding window, each at most 25 % above the true one.",
        );
        for s in &self.stages {
            for (w, l) in WINDOWS.iter().zip(&s.latency) {
                for (q, ns) in quantiles(l) {
                    let _ = writeln!(
                        o,
                        "smysl_stage_window_latency_seconds{{quantile=\"{q}\",stage=\"{}\",window=\"{w}s\"}} {}",
                        s.stage.name(),
                        seconds(ns)
                    );
                }
            }
        }

        family(
            &mut o,
            "smysl_stage_latency_seconds",
            "summary",
            "A stage's latency since the start, each percentile at most 25 % above the true one.",
        );
        for s in &self.stages {
            let st = s.stage.name();
            for (q, ns) in quantiles(&s.latency_all) {
                let _ = writeln!(
                    o,
                    "smysl_stage_latency_seconds{{quantile=\"{q}\",stage=\"{st}\"}} {}",
                    seconds(ns)
                );
            }
            let _ = writeln!(
                o,
                "smysl_stage_latency_seconds_sum{{stage=\"{st}\"}} {}",
                seconds(s.busy_ns)
            );
            let _ = writeln!(
                o,
                "smysl_stage_latency_seconds_count{{stage=\"{st}\"}} {}",
                s.ops
            );
        }

        family(
            &mut o,
            "smysl_stage_latency_max_seconds",
            "gauge",
            "A stage's longest operation since the start.",
        );
        for s in &self.stages {
            let _ = writeln!(
                o,
                "smysl_stage_latency_max_seconds{{stage=\"{}\"}} {}",
                s.stage.name(),
                seconds(s.max_ns)
            );
        }
        o
    }
}

/// Nanoseconds as seconds, exactly: `1500000000` is `1.5`.
fn seconds(ns: u64) -> String {
    let (s, frac) = (ns / NS, ns % NS);
    if frac == 0 {
        return s.to_string();
    }
    let f = format!("{frac:09}");
    format!("{s}.{}", f.trim_end_matches('0'))
}

/// The clock a [`Recorder`] is given: nanoseconds from a fixed origin, never decreasing.
pub type Clock = Box<dyn Fn() -> u64 + Send + Sync>;

/// How often a thread's counts reach the recorder while it works: every eighth of a second.
const TICK: u64 = NS / 8;
/// How many [`Meter::done`] calls in a row, inside an operation, may reuse the thread's last
/// clock reading: a bound for a span that never ends on this thread.
const UNCLOCKED: u32 = 64;

/// A [`Meter`] that keeps totals, sliding-window rates and latency histograms per stage.
///
/// **Per-thread counters.** Each thread counts into its own buffer, with no lock and no
/// atomic; the buffer reaches the recorder's figures when the thread's clock passes the next
/// eighth of a second, when an [`observe`] scope over the recorder ends, when the thread
/// begins a [`Stage::Model`] operation (a wait that may be long), when it takes a
/// [`Recorder::snapshot`] itself, and when it exits. A snapshot from another thread, taken
/// while the work runs, can be an eighth of a second behind a thread that keeps working, and
/// behind an idle thread by what it did since its last tick; once the scope has ended it is
/// exact (RFC SMYSL-11 §5.2).
pub struct Recorder {
    inner: Arc<Inner>,
}

struct Inner {
    clock: Clock,
    start: AtomicU64,
    /// Bumped by [`Recorder::reset`]: a buffer filled before it is dropped, not added.
    generation: AtomicU64,
    lanes: Vec<Mutex<Lane>>,
}

impl Inner {
    fn now(&self) -> u64 {
        (self.clock)().saturating_sub(self.start.load(Ordering::Acquire))
    }

    fn lane(&self, stage: Stage) -> MutexGuard<'_, Lane> {
        self.lanes[stage.index()]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }
}

/// One stage's counts on one thread since its buffer last reached the recorder.
#[derive(Default)]
struct Pending {
    units: u64,
    bytes: u64,
    ops: u64,
    in_flight: i64,
    max_ns: u64,
    busy_ns: u64,
    /// Allocated on the first operation that ends, and kept, zeroed, after.
    hist: Option<Box<[u64; BUCKETS]>>,
    dirty: bool,
}

/// A thread's counts for one recorder.
struct Buffer {
    /// Holding the allocation keeps its address from being reused, so the address names the
    /// recorder for as long as the buffer lives.
    owner: Weak<Inner>,
    generation: u64,
    tick: u64,
    /// The last clock reading on this thread, and how many counts have reused it.
    t_last: u64,
    unclocked: u32,
    /// Operations of this recorder begun on this thread and not yet ended here.
    open: u32,
    stages: Vec<Pending>,
}

impl Buffer {
    fn new(inner: &Arc<Inner>) -> Buffer {
        Buffer {
            owner: Arc::downgrade(inner),
            generation: inner.generation.load(Ordering::Acquire),
            tick: u64::MAX,
            t_last: 0,
            unclocked: UNCLOCKED,
            open: 0,
            stages: Stage::ALL.iter().map(|_| Pending::default()).collect(),
        }
    }

    /// Moves to the tick `t` falls in, flushing what was counted in the one before. After a
    /// reset, what was counted before it is dropped first, so the event about to be counted
    /// is kept.
    fn at(&mut self, inner: &Inner, t: u64) {
        if inner.generation.load(Ordering::Acquire) != self.generation {
            self.flush(inner);
        }
        let tick = t / TICK;
        if tick != self.tick {
            self.flush(inner);
            self.tick = tick;
        }
    }

    fn flush(&mut self, inner: &Inner) {
        let generation = inner.generation.load(Ordering::Acquire);
        let keep = generation == self.generation;
        self.generation = generation;
        let second = self.tick.saturating_mul(TICK) / NS;
        for (i, p) in self.stages.iter_mut().enumerate() {
            if !p.dirty {
                continue;
            }
            if keep {
                let mut l = inner.lane(Stage::ALL[i]);
                l.units += p.units;
                l.bytes += p.bytes;
                l.ops += p.ops;
                l.in_flight = l.in_flight.saturating_add_signed(p.in_flight);
                l.max_ns = l.max_ns.max(p.max_ns);
                l.busy_ns = l.busy_ns.saturating_add(p.busy_ns);
                if let Some(h) = &p.hist {
                    for (a, b) in l.hist.iter_mut().zip(h.iter()) {
                        *a += b;
                    }
                }
                let s = l.slot(second);
                s.units += p.units;
                s.bytes += p.bytes;
                s.ops += p.ops;
                if let Some(h) = &p.hist {
                    if p.ops > 0 {
                        let sh = s.hist.get_or_insert_with(|| Box::new([0; BUCKETS]));
                        for (a, b) in sh.iter_mut().zip(h.iter()) {
                            *a += b;
                        }
                    }
                }
            }
            let hist = p.hist.take().map(|mut h| {
                h.fill(0);
                h
            });
            *p = Pending {
                hist,
                ..Pending::default()
            };
        }
    }
}

impl Drop for Buffer {
    /// A thread exiting, or a buffer pruned: what it holds reaches a live recorder.
    fn drop(&mut self) {
        if let Some(inner) = self.owner.upgrade() {
            self.flush(&inner);
        }
    }
}

thread_local! {
    static BUFFERS: RefCell<Vec<Buffer>> = const { RefCell::new(Vec::new()) };
}

impl Recorder {
    /// A recorder reading `clock`.
    pub fn new(clock: Clock) -> Recorder {
        let start = clock();
        Recorder {
            inner: Arc::new(Inner {
                clock,
                start: AtomicU64::new(start),
                generation: AtomicU64::new(0),
                lanes: Stage::ALL.iter().map(|_| Mutex::new(Lane::new())).collect(),
            }),
        }
    }

    /// Runs `f` on this thread's buffer for this recorder, made if there is none. `None`
    /// when the thread's buffers cannot be reached: the thread is exiting, or a clock called
    /// back into the meter.
    fn with_buffer<R>(&self, f: impl FnOnce(&mut Buffer, &Inner) -> R) -> Option<R> {
        let me = Arc::as_ptr(&self.inner);
        BUFFERS
            .try_with(|b| {
                let mut v = b.try_borrow_mut().ok()?;
                let i = match v.iter().position(|b| Weak::as_ptr(&b.owner) == me) {
                    Some(i) => i,
                    None => {
                        // Drop the buffers of recorders gone, then add this one's.
                        v.retain(|b| b.owner.strong_count() > 0);
                        v.push(Buffer::new(&self.inner));
                        v.len() - 1
                    }
                };
                if i != 0 {
                    v.swap(0, i);
                }
                Some(f(&mut v[0], &self.inner))
            })
            .ok()
            .flatten()
    }

    /// This thread's counts for this recorder, added to its figures now.
    fn flush_here(&self) {
        self.with_buffer(|b, inner| b.flush(inner));
    }

    /// Zero every figure and start the clock again. Counts other threads hold and have not
    /// yet flushed are dropped when they flush.
    pub fn reset(&self) {
        let inner = &self.inner;
        inner.start.store((inner.clock)(), Ordering::Release);
        inner.generation.fetch_add(1, Ordering::AcqRel);
        for l in &inner.lanes {
            *l.lock().unwrap_or_else(|e| e.into_inner()) = Lane::new();
        }
        self.flush_here();
    }

    /// A copy of every figure, for the stages that have done anything. This thread's own
    /// counts are in it; another thread's, as [`Recorder`] says.
    pub fn snapshot(&self) -> Snapshot {
        self.flush_here();
        let inner = &self.inner;
        let now = inner.now();
        let second = now / NS;
        let mut stages = Vec::new();
        for &stage in &Stage::ALL {
            let l = inner.lane(stage).clone_figures();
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
                lat[k] = latency(&hist).capped(l.max_ns);
            }
            stages.push(StageStats {
                stage,
                units: l.units,
                bytes: l.bytes,
                ops: l.ops,
                in_flight: l.in_flight,
                rate,
                latency: lat,
                latency_all: latency(&l.hist).capped(l.max_ns),
                max_ns: l.max_ns,
                busy_ns: l.busy_ns,
            });
        }
        Snapshot {
            elapsed_ns: now,
            stages,
        }
    }

    /// Counts one event at `stage` into this thread's buffer, or, when the buffer cannot be
    /// reached, straight into the recorder's figures under its lock. `open` is +1 for an
    /// operation begun, -1 for one ended.
    ///
    /// With no time `t` the event is a count, which only needs the tick it falls in. Inside
    /// an operation (one of this recorder's spans open on this thread) it reuses the thread's
    /// latest clock reading, which that operation's begin, or a nested one's, took: the count
    /// lands in the second the operation was in, never outside it (RFC SMYSL-11 A1-4: fewer
    /// clock reads). Outside one, or after a reset, it reads the clock.
    fn count(&self, stage: Stage, t: Option<u64>, open: i32, f: impl Fn(&mut Pending)) {
        let buffered = self.with_buffer(|b, inner| {
            b.open = b.open.saturating_add_signed(open);
            let t = match t {
                None if b.open > 0
                    && b.unclocked < UNCLOCKED
                    && b.generation == inner.generation.load(Ordering::Acquire) =>
                {
                    b.unclocked += 1;
                    b.t_last
                }
                t => {
                    let t = t.unwrap_or_else(|| inner.now());
                    b.t_last = t;
                    b.unclocked = 0;
                    t
                }
            };
            b.at(inner, t);
            let p = &mut b.stages[stage.index()];
            p.dirty = true;
            f(p);
        });
        if buffered.is_none() {
            let t = t.unwrap_or_else(|| self.inner.now());
            let mut b = Buffer::new(&self.inner);
            b.tick = t / TICK;
            let p = &mut b.stages[stage.index()];
            p.dirty = true;
            f(p);
            b.flush(&self.inner);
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
            busy_ns: self.busy_ns,
            hist: self.hist.clone(),
            slots: self.slots.clone(),
        }
    }
}

impl Meter for Recorder {
    fn done(&self, stage: Stage, units: u64, bytes: u64) {
        self.count(stage, None, 0, |p| {
            p.units += units;
            p.bytes += bytes;
        });
    }

    fn begin(&self, stage: Stage) -> u64 {
        let t = self.inner.now();
        self.count(stage, Some(t), 1, |p| p.in_flight += 1);
        if stage == Stage::Model {
            self.flush_here();
        }
        t
    }

    fn end(&self, stage: Stage, ticket: u64) {
        let t = self.inner.now();
        let ns = t.saturating_sub(ticket);
        let b = bucket(ns);
        self.count(stage, Some(t), -1, |p| {
            p.in_flight -= 1;
            p.ops += 1;
            p.max_ns = p.max_ns.max(ns);
            p.busy_ns = p.busy_ns.saturating_add(ns);
            p.hist.get_or_insert_with(|| Box::new([0; BUCKETS]))[b] += 1;
        });
    }

    fn flush(&self) {
        self.flush_here();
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
    fn prometheus_text_writes_every_family_exactly() {
        let (t, r) = manual();
        let r = Arc::new(r);
        observe(r.clone(), || {
            let op = span(Stage::Check);
            t.store(1_500_000_000, Ordering::SeqCst);
            done(Stage::Check, 3, 30);
            drop(op);
        });
        assert_eq!(seconds(0), "0");
        assert_eq!(seconds(1_500_000_000), "1.5");
        assert_eq!(seconds(1_000_000_007), "1.000000007");
        let p = r.snapshot().to_prometheus();
        for line in [
            "# TYPE smysl_stage_units_total counter",
            "smysl_elapsed_seconds 1.5",
            "smysl_stage_units_total{stage=\"check\"} 3",
            "smysl_stage_bytes_total{stage=\"check\"} 30",
            "smysl_stage_operations_total{stage=\"check\"} 1",
            "smysl_stage_busy_seconds_total{stage=\"check\"} 1.5",
            "smysl_stage_in_flight{stage=\"check\"} 0",
            "smysl_stage_rate{stage=\"check\",window=\"10s\"} ",
            "# TYPE smysl_stage_latency_seconds summary",
            "smysl_stage_latency_seconds_sum{stage=\"check\"} 1.5",
            "smysl_stage_latency_seconds_count{stage=\"check\"} 1",
            "smysl_stage_latency_max_seconds{stage=\"check\"} 1.5",
        ] {
            assert!(p.contains(line), "missing {line:?} in\n{p}");
        }
        // Each family once, and every sample line is `name{labels} value`.
        assert_eq!(p.matches("# TYPE ").count(), 10);
        for l in p.lines().filter(|l| !l.starts_with('#')) {
            assert_eq!(l.split(' ').count(), 2, "{l}");
        }
        // An empty snapshot still says how long the recorder has lived.
        let empty = manual().1.snapshot().to_prometheus();
        assert!(empty.contains("smysl_elapsed_seconds 0\n"), "{empty}");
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
    fn another_threads_counts_arrive_by_its_tick_and_its_scope_end() {
        let (t, r) = manual();
        let r = Arc::new(r);
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (said, heard) = std::sync::mpsc::channel::<()>();
        let worker = {
            let r = r.clone();
            let t = t.clone();
            std::thread::spawn(move || {
                observe(r, || {
                    done(Stage::Append, 5, 0);
                    said.send(()).unwrap();
                    wait.recv().unwrap();
                    // The next tick: the first one's counts reach the recorder.
                    t.store(TICK, Ordering::SeqCst);
                    done(Stage::Append, 7, 0);
                    said.send(()).unwrap();
                    wait.recv().unwrap();
                    done(Stage::Append, 11, 0);
                });
            })
        };
        let units = |r: &Recorder| r.snapshot().stage(Stage::Append).map_or(0, |s| s.units);
        heard.recv().unwrap();
        assert_eq!(units(&r), 0, "still in the worker's buffer");
        go.send(()).unwrap();
        heard.recv().unwrap();
        assert_eq!(units(&r), 5, "the first tick flushed");
        go.send(()).unwrap();
        worker.join().unwrap();
        assert_eq!(units(&r), 23, "the scope's end flushed the rest");
    }

    #[test]
    fn a_model_wait_shows_at_once_and_a_reset_drops_what_was_held() {
        let (t, r) = manual();
        let r = Arc::new(r);
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (said, heard) = std::sync::mpsc::channel::<()>();
        let worker = {
            let r = r.clone();
            std::thread::spawn(move || {
                observe(r, || {
                    done(Stage::Query, 3, 0);
                    let _call = span(Stage::Model);
                    said.send(()).unwrap();
                    wait.recv().unwrap();
                    done(Stage::Query, 100, 0);
                    said.send(()).unwrap();
                    wait.recv().unwrap();
                });
            })
        };
        heard.recv().unwrap();
        let s = r.snapshot();
        assert_eq!(s.stage(Stage::Query).map(|q| q.units), Some(3));
        assert_eq!(s.stage(Stage::Model).map(|m| m.in_flight), Some(1));
        go.send(()).unwrap();
        heard.recv().unwrap();
        // The worker holds 100 query units; a reset now drops them when they flush.
        t.store(3 * NS, Ordering::SeqCst);
        r.reset();
        go.send(()).unwrap();
        worker.join().unwrap();
        let s = r.snapshot();
        assert!(s.stage(Stage::Query).is_none(), "{s:?}");
        // The model call ended after the reset, and counts.
        assert_eq!(
            s.stage(Stage::Model).map(|m| (m.ops, m.in_flight)),
            Some((1, 0))
        );
    }

    #[test]
    fn a_count_inside_an_operation_lands_in_its_second() {
        let (t, r) = manual();
        let k = r.begin(Stage::Pack);
        // The clock moves on, but a count inside the operation reuses its begin's reading.
        t.store(5 * NS, Ordering::SeqCst);
        r.done(Stage::Pack, 4, 0);
        r.end(Stage::Pack, k);
        // Outside any operation a count reads the clock: second 5.
        r.done(Stage::Pack, 6, 0);
        t.store(5 * NS + NS / 2, Ordering::SeqCst);
        let s = r.snapshot();
        let p = s.stage(Stage::Pack).expect("pack");
        assert_eq!(p.units, 10);
        // The current half second holds the 6 only; the 4 are in second 0, which the 10 s
        // window, the recorder's 5.5 s of life, covers.
        assert!((p.rate[0] - 12.0).abs() < 1e-9, "{:?}", p.rate);
        assert!((p.rate[1] - 10.0 / 5.5).abs() < 1e-9, "{:?}", p.rate);
    }

    #[test]
    fn a_recorder_gone_takes_its_counts_with_it() {
        for n in 1..=50u64 {
            let (_, r) = manual();
            r.done(Stage::Sign, n, 0);
            assert_eq!(r.snapshot().stage(Stage::Sign).map(|s| s.units), Some(n));
            r.done(Stage::Sign, 1000, 0); // held in this thread's buffer as `r` drops
        }
        BUFFERS.with(|b| assert!(b.borrow().len() <= 1, "gone recorders' buffers pruned"));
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
        // 1 µs + 2 µs + … + 100 µs, the open one not counted.
        assert_eq!(q.busy_ns, 1000 * 100 * 101 / 2);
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

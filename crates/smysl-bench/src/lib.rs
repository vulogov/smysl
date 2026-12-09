//! smysl's benchmark workloads and their runner (RFC SMYSL-11, Part A).
//!
//! A workload is generated from a seed, so two runs of one seed process the same bytes, and its
//! digest is in the result to prove it. The runner times it with a clock the caller passes in
//! (guarantee A2) and observes it with a [`Recorder`] on that clock, so a rate here and a rate a
//! running program reads from its own recorder are computed by the same code (§1).
//!
//! The method is §4.3's: one untimed pass, then `repeats` timed ones; the median rate, its
//! minimum, maximum and coefficient of variation, and a rate whose CV is above 10 % marked
//! unstable. A debug build is refused by the CLI, not here: a library cannot know what its
//! caller is measuring.
//!
//! Each workload reports its headline, what it does a second over the pass's wall time, and
//! beside it every stage of §3 its recorder heard, each over that stage's own busy time, with
//! the stage's latency percentiles.
//!
//! **Files.** This crate reads and writes none: the clock is passed in, and so is the scratch
//! directory ([`Options::scratch`]) the library workloads need, since a text library lives on
//! disk. The libraries `smysl-text` and `smysl-lib` write there; this crate only names
//! subdirectories of it, one a pass. The caller removes it.

#![forbid(unsafe_code)]

pub mod compare;
#[cfg(feature = "chat")]
pub mod wc;
pub mod wd;
pub mod wl;
pub mod wq;
pub mod ws;
pub mod wt;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use smysl_core::perf::{observe, Clock, Recorder, Snapshot, Stage};
use smysl_graph::StoreRead;

/// The JSON schema of a result.
pub const SCHEMA: &str = "smysl-bench/1";

/// A rate whose coefficient of variation is above this is marked unstable (§4.3).
pub const UNSTABLE_CV: f64 = 0.10;

/// What runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Workload {
    /// The ledger step on W-S (§3): ledger steps a second, the headline; and `ledger.commit`, the
    /// step staged against the store's kept check, appended, the check advanced (A4-9).
    Ledger,
    /// `check` over W-S: units checked a second, and the time a call takes.
    Check,
    /// `pack` over W-S with a binding budget: the time a call takes.
    Pack,
    /// W-T, a telemetry incident, read, recorded and added to a substrate.
    Tel,
    /// W-D, a book, and W-C, a conversation (with the `chat` feature), added to libraries.
    Text,
    /// W-S's claims staged as a document's batch, and a CSV of readings imported.
    Doc,
    /// W-L, a library of small documents with inclusions, imported.
    Lib,
    /// W-Q, a hundred queries over W-S and W-D.
    Query,
    /// SMYSL-2.6's text measures over W-D.
    Measure,
    /// Every record of W-S signed and its signature verified.
    Sign,
}

impl Workload {
    /// Every workload this build runs, in the order `--workload all` runs them.
    pub const ALL: [Workload; 10] = [
        Workload::Ledger,
        Workload::Check,
        Workload::Pack,
        Workload::Tel,
        Workload::Text,
        Workload::Doc,
        Workload::Lib,
        Workload::Query,
        Workload::Measure,
        Workload::Sign,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Workload::Ledger => "ledger",
            Workload::Check => "check",
            Workload::Pack => "pack",
            Workload::Tel => "tel",
            Workload::Text => "text",
            Workload::Doc => "doc",
            Workload::Lib => "lib",
            Workload::Query => "query",
            Workload::Measure => "measure",
            Workload::Sign => "sign",
        }
    }

    pub fn parse(s: &str) -> Option<Workload> {
        Workload::ALL.into_iter().find(|w| w.name() == s)
    }

    /// Whether it needs [`Options::scratch`]: its libraries live on disk.
    pub fn needs_scratch(self) -> bool {
        matches!(self, Workload::Text | Workload::Lib | Workload::Query)
    }

    /// The data set it runs on (§4.2).
    pub fn set(self) -> &'static str {
        match self {
            Workload::Ledger
            | Workload::Check
            | Workload::Pack
            | Workload::Doc
            | Workload::Sign => "W-S",
            Workload::Tel => "W-T",
            Workload::Text if cfg!(feature = "chat") => "W-D+W-C",
            Workload::Text | Workload::Measure => "W-D",
            Workload::Lib => "W-L",
            Workload::Query => "W-Q",
        }
    }
}

/// How big a workload is (§4.2): `s` runs in seconds, `m` in about a minute, `l` at a cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    S,
    M,
    L,
}

impl Size {
    pub fn name(self) -> &'static str {
        match self {
            Size::S => "s",
            Size::M => "m",
            Size::L => "l",
        }
    }

    pub fn parse(s: &str) -> Option<Size> {
        [Size::S, Size::M, Size::L]
            .into_iter()
            .find(|z| z.name() == s)
    }

    fn pick(self, s: usize, m: usize, l: usize) -> usize {
        match self {
            Size::S => s,
            Size::M => m,
            Size::L => l,
        }
    }

    /// W-S's claims at this size: 10³, 10⁴ and 10⁵.
    pub fn claims(self) -> usize {
        self.pick(1_000, 10_000, 100_000)
    }

    /// W-T's records: 10³, 10⁵ and 10⁶.
    pub fn records(self) -> usize {
        self.pick(1_000, 100_000, 1_000_000)
    }

    /// W-D's bytes: 0.1, 5 and 50 MB.
    pub fn book_bytes(self) -> usize {
        self.pick(100_000, 5_000_000, 50_000_000)
    }

    /// W-C's messages: 10³, 10⁵ and 10⁶.
    pub fn messages(self) -> usize {
        self.pick(1_000, 100_000, 1_000_000)
    }

    /// W-L's files: 10², 10³ and 10⁴.
    pub fn files(self) -> usize {
        self.pick(100, 1_000, 10_000)
    }
}

/// One run's settings.
#[derive(Clone, Debug)]
pub struct Options {
    pub workload: Workload,
    pub size: Size,
    /// W-S's claims, if not the size's: for a scaling ladder (PF-6).
    pub claims: Option<usize>,
    pub repeats: usize,
    pub seed: u64,
    /// Where the library workloads put their libraries, a subdirectory a pass. Required by
    /// [`Workload::needs_scratch`]; the caller makes it and removes it.
    pub scratch: Option<PathBuf>,
}

impl Options {
    pub fn new(workload: Workload, size: Size) -> Options {
        Options {
            workload,
            size,
            claims: None,
            repeats: 5,
            seed: ws::DEFAULT_SEED,
            scratch: None,
        }
    }

    fn claims(&self) -> usize {
        self.claims.unwrap_or(self.size.claims())
    }
}

/// One stage's rate in a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Rate {
    /// A stage of §3, or the workload's headline.
    pub stage: String,
    /// The unit of work the rate counts.
    pub unit: &'static str,
    /// Units a second: the median over the timed passes, and its spread.
    pub median: f64,
    pub min: f64,
    pub max: f64,
    pub cv: f64,
    pub unstable: bool,
    /// Units of work in one pass.
    pub units: u64,
    /// Bytes in one pass, where the stage counts them.
    pub bytes: u64,
    /// The median time of one call, for a workload that times calls.
    pub per_call_ns: Option<u64>,
    /// A stage's latency, p50, p90 and p99 in nanoseconds, each the median over the passes.
    pub latency_ns: Option<[u64; 3]>,
}

/// One workload's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub workload: Workload,
    pub size: Size,
    /// The data set: `W-S`, `W-T`, …
    pub set: &'static str,
    /// The set's size, in its own unit: claims, records, bytes, files, queries.
    pub items: usize,
    pub item: &'static str,
    /// The input's bytes, where it has bytes of its own.
    pub bytes: usize,
    pub seed: u64,
    pub repeats: usize,
    /// Calls in one pass, for `check` and `pack`; steps, for the ledger; queries, for W-Q;
    /// measures asked for, for `measure`.
    pub calls: usize,
    /// BLAKE3 of the workload, hex.
    pub digest: String,
    pub rates: Vec<Rate>,
}

impl Report {
    /// The rate for `stage`.
    pub fn rate(&self, stage: &str) -> Option<&Rate> {
        self.rates.iter().find(|r| r.stage == stage)
    }
}

/// A run's reports and the machine it ran on, which the caller supplies (§4.3).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    pub fingerprint: Vec<(String, String)>,
    pub reports: Vec<Report>,
}

/// A pass's measurements: its wall time, and what the recorder heard.
struct Pass {
    ns: u64,
    snap: Snapshot,
}

fn stats(rates: &[f64]) -> (f64, f64, f64, f64) {
    let mut v = rates.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    let median = if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    };
    let mean = v.iter().sum::<f64>() / n as f64;
    let var = if n > 1 {
        v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64
    } else {
        0.0
    };
    let cv = if mean > 0.0 { var.sqrt() / mean } else { 0.0 };
    (median, v[0], v[n - 1], cv)
}

fn median_u64(mut v: Vec<u64>) -> u64 {
    v.sort_unstable();
    v[v.len() / 2]
}

fn rate(
    stage: &str,
    unit: &'static str,
    passes: &[Pass],
    units: impl Fn(&Pass) -> (u64, u64, u64),
    per_call: Option<usize>,
) -> Rate {
    let rates: Vec<f64> = passes
        .iter()
        .map(|p| {
            let (u, _, ns) = units(p);
            if ns == 0 {
                0.0
            } else {
                u as f64 * 1e9 / ns as f64
            }
        })
        .collect();
    let (median, min, max, cv) = stats(&rates);
    let (u, b, _) = units(&passes[0]);
    let per_call_ns = per_call
        .map(|calls| median_u64(passes.iter().map(|p| p.ns / calls.max(1) as u64).collect()));
    Rate {
        stage: stage.to_string(),
        unit,
        median,
        min,
        max,
        cv,
        unstable: cv > UNSTABLE_CV,
        units: u,
        bytes: b,
        per_call_ns,
        latency_ns: None,
    }
}

/// A stage's units, bytes and busy time in a pass.
fn heard(p: &Pass, stage: Stage) -> (u64, u64, u64) {
    p.snap
        .stage(stage)
        .map_or((0, 0, 0), |s| (s.units, s.bytes, s.busy_ns))
}

/// A stage's unit of work (§3).
pub fn unit_of(stage: Stage) -> &'static str {
    stage.unit()
}

/// Every stage the passes heard do work, in §3's order, each over its own busy time; less the
/// one the headline already reports.
fn stages(passes: &[Pass], headline: &str) -> Vec<Rate> {
    Stage::ALL
        .iter()
        .filter(|s| s.name() != headline)
        .filter(|s| passes.iter().any(|p| heard(p, **s).0 > 0))
        .map(|&s| {
            let mut r = rate(s.name(), unit_of(s), passes, |p| heard(p, s), None);
            let lat = |f: fn(&smysl_core::perf::Latency) -> u64| {
                median_u64(
                    passes
                        .iter()
                        .map(|p| p.snap.stage(s).map_or(0, |x| f(&x.latency_all)))
                        .collect(),
                )
            };
            if passes
                .iter()
                .any(|p| p.snap.stage(s).is_some_and(|x| x.ops > 0))
            {
                r.latency_ns = Some([lat(|l| l.p50_ns), lat(|l| l.p90_ns), lat(|l| l.p99_ns)]);
            }
            r
        })
        .collect()
}

/// The latency of the stage named `name`, for a headline that shares its name.
fn stage_latency(passes: &[Pass], name: &str) -> Option<[u64; 3]> {
    stages(passes, "")
        .into_iter()
        .find(|r| r.stage == name)
        .and_then(|r| r.latency_ns)
}

/// What a workload is, for its report: the set's size, its unit, bytes and digest.
struct Shape {
    items: usize,
    item: &'static str,
    bytes: usize,
    digest: [u8; 32],
}

/// A pass's work, made by its untimed setup.
type Work = Box<dyn FnOnce()>;

/// Run one workload. `progress` is told each pass as it starts: (pass, passes), the first
/// being the untimed warm-up, numbered 0.
pub fn run(
    opts: &Options,
    clock: Clock,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Report, String> {
    let clock = Arc::new(clock);
    let now = || clock();
    let recorder = || {
        let c = Arc::clone(&clock);
        Arc::new(Recorder::new(Box::new(move || c())))
    };
    let repeats = opts.repeats.max(1);
    if opts.workload.needs_scratch() && opts.scratch.is_none() {
        return Err(format!(
            "the {} workload needs a scratch directory for its libraries",
            opts.workload.name()
        ));
    }
    let dir = |tag: &str, pass: usize| {
        opts.scratch
            .as_ref()
            .expect("checked above")
            .join(format!("{}-{tag}-{pass}", opts.workload.name()))
    };

    // Each pass: an untimed setup, then the work under a fresh recorder. The warm-up's
    // measurements are dropped.
    let mut timed = |setup: &mut dyn FnMut(usize) -> Work| {
        let mut passes = Vec::with_capacity(repeats);
        for pass in 0..=repeats {
            progress(pass, repeats);
            let work = setup(pass);
            let rec = recorder();
            let t0 = now();
            observe(rec.clone(), work);
            let ns = now().saturating_sub(t0);
            if pass > 0 {
                passes.push(Pass {
                    ns,
                    snap: rec.snapshot(),
                });
            }
        }
        passes
    };
    let headline = |name: &str, unit: &'static str, n: u64, passes: &[Pass]| {
        let mut rates = vec![rate(name, unit, passes, |p| (n, 0, p.ns), None)];
        rates.extend(stages(passes, name));
        rates
    };

    let (shape, calls, rates) = match opts.workload {
        Workload::Ledger => {
            let claims = opts.claims();
            let w = ws::store(claims, opts.seed);
            let steps = Arc::new(w.steps(claims));
            let mut h = blake3::Hasher::new();
            h.update(w.store.log_hash());
            for s in steps.iter() {
                h.update(s.claim.as_bytes());
                for q in &s.quotes {
                    h.update(q.as_bytes());
                }
            }
            let passes = timed(&mut |_| {
                let mut store = w.store.clone();
                let steps = Arc::clone(&steps);
                Box::new(move || {
                    let failed: usize = steps.iter().map(|s| ws::ledger_step(&mut store, s)).sum();
                    assert_eq!(failed, 0, "a ledger step's quotes did not verify");
                })
            });
            // The same steps as an agent commits them (A4-9): staged against the store's kept
            // check, appended, the check advanced. Passes of their own, so `ledger.step` stays
            // what it was; the kept check is built once, untimed, and each pass starts from it.
            let kept = smysl_check::incremental::Checked::new(
                &w.store,
                &smysl_check::CheckOptions::default(),
            );
            let agent = smysl_core::AgentId::new(ws::AGENT).expect("the bench's agent id");
            let commits = timed(&mut |_| {
                let mut store = w.store.clone();
                let mut checked = kept.clone();
                let (steps, agent) = (Arc::clone(&steps), agent.clone());
                Box::new(move || {
                    let failed: usize = steps
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            ws::ledger_commit(&mut store, &mut checked, &agent, s, 1 + i as u64)
                        })
                        .sum();
                    assert_eq!(failed, 0, "a committed ledger step did not check clean");
                })
            });
            let k = steps.len();
            let mut rates = headline("ledger.step", "ledger step", k as u64, &passes);
            rates.insert(
                1,
                rate(
                    "ledger.commit",
                    "commit",
                    &commits,
                    |p| (k as u64, 0, p.ns),
                    Some(k),
                ),
            );
            (
                Shape {
                    items: claims,
                    item: "claims",
                    bytes: 0,
                    digest: *h.finalize().as_bytes(),
                },
                k,
                rates,
            )
        }
        Workload::Check | Workload::Pack => {
            let claims = opts.claims();
            let w = Arc::new(ws::store(claims, opts.seed));
            let units = w.store.unit_count();
            let sal = Arc::new(smysl_graph::salience(
                &w.store,
                &smysl_graph::SalienceRequest::default(),
            ));
            // A fraction of what the scope needs, so the greedy has to choose throughout: the
            // budget of the scaling test.
            let req = Arc::new(smysl_pack::PackRequest::budget(claims as u64 * 2));
            let pack = opts.workload == Workload::Pack;
            let call = {
                let (w, sal, req) = (Arc::clone(&w), Arc::clone(&sal), Arc::clone(&req));
                Arc::new(move || {
                    if pack {
                        let _ = smysl_pack::pack(&w.store, &sal, &req);
                    } else {
                        let _ = smysl_check::check(&w.store, smysl_check::CheckOptions::default());
                    }
                })
            };
            // As many calls a pass as make it 200 ms, fixed by one untimed call.
            let t0 = now();
            call();
            let one = now().saturating_sub(t0).max(1);
            let calls = (200_000_000 / one).clamp(1, 1_000) as usize;
            let passes = timed(&mut |_| {
                let call = Arc::clone(&call);
                Box::new(move || (0..calls).for_each(|_| call()))
            });
            let (name, unit, n) = if pack {
                ("pack", "pack", calls as u64)
            } else {
                ("check", "unit", (units * calls) as u64)
            };
            let mut rates = vec![rate(name, unit, &passes, |p| (n, 0, p.ns), Some(calls))];
            rates.extend(stages(&passes, name));
            (
                Shape {
                    items: claims,
                    item: "claims",
                    bytes: 0,
                    digest: *w.store.log_hash(),
                },
                calls,
                rates,
            )
        }
        Workload::Tel => {
            let w = Arc::new(wt::generate(opts.size.records(), opts.seed));
            let passes = timed(&mut |_| {
                let w = Arc::clone(&w);
                Box::new(move || {
                    wt::ingest(&w);
                })
            });
            (
                Shape {
                    items: w.records,
                    item: "records",
                    bytes: w.bytes(),
                    digest: w.digest(),
                },
                0,
                headline("tel", "record", w.records as u64, &passes),
            )
        }
        Workload::Text => {
            let d = Arc::new(wd::generate(opts.size.book_bytes(), opts.seed));
            let mut h = blake3::Hasher::new();
            h.update(&d.digest());
            #[allow(unused_mut)]
            let mut bytes = d.bytes();
            #[cfg(feature = "chat")]
            let c = {
                let c = Arc::new(wc::generate(opts.size.messages(), opts.seed));
                h.update(&c.digest());
                bytes += c.bytes();
                c
            };
            let parts = Arc::new(AtomicUsize::new(0));
            let passes = timed(&mut |pass| {
                let (d, parts) = (Arc::clone(&d), Arc::clone(&parts));
                let book = dir("wd", pass);
                #[cfg(feature = "chat")]
                let (c, chat) = (Arc::clone(&c), dir("wc", pass));
                Box::new(move || {
                    #[allow(unused_mut)]
                    let mut n = wd::add(&d, &book).1.parts;
                    #[cfg(feature = "chat")]
                    {
                        n += wc::add(&c, &chat).1;
                    }
                    parts.store(n, Ordering::Relaxed);
                })
            });
            let n = parts.load(Ordering::Relaxed);
            (
                Shape {
                    items: bytes,
                    item: "bytes",
                    bytes,
                    digest: *h.finalize().as_bytes(),
                },
                0,
                headline("text", "part", n as u64, &passes),
            )
        }
        Workload::Doc => {
            let claims = opts.claims();
            let records = ws::claims(claims);
            let csv = Arc::new(doc_csv(claims, opts.seed));
            let mut units = Vec::new();
            let mut relations = Vec::new();
            for r in &records {
                match r {
                    smysl_core::Record::Unit(u) => units.push(u.clone()),
                    smysl_core::Record::Relation(x) => relations.push(x.clone()),
                    _ => {}
                }
            }
            let n = (units.len() + claims) as u64;
            let mut h = blake3::Hasher::new();
            for r in &records {
                h.update(&smysl_core::to_cbor(r));
            }
            h.update(csv.as_bytes());
            let passes = timed(&mut |_| {
                let (units, relations, csv) = (units.clone(), relations.clone(), Arc::clone(&csv));
                Box::new(move || doc_pass(&csv, units, relations))
            });
            (
                Shape {
                    items: claims,
                    item: "claims",
                    bytes: csv.len(),
                    digest: *h.finalize().as_bytes(),
                },
                0,
                headline("doc", "unit", n, &passes),
            )
        }
        Workload::Lib => {
            let w = Arc::new(wl::generate(opts.size.files()));
            let passes = timed(&mut |pass| {
                let (w, root) = (Arc::clone(&w), dir("wl", pass));
                Box::new(move || {
                    wl::ingest(&w, &root);
                })
            });
            (
                Shape {
                    items: w.files.len(),
                    item: "files",
                    bytes: w.bytes(),
                    digest: w.digest(),
                },
                0,
                headline("lib", "file", w.files.len() as u64, &passes),
            )
        }
        Workload::Query => {
            let claims = opts.claims();
            let s = Arc::new(ws::store(claims, opts.seed));
            let d = wd::generate(opts.size.book_bytes(), opts.seed);
            // The library the queries read is built once, before the passes: its cost is
            // `text`'s.
            let lib = Arc::new(wd::add(&d, &dir("wd", 0)).0);
            let q = Arc::new(wq::generate(claims, opts.seed));
            let mut h = blake3::Hasher::new();
            h.update(s.store.log_hash());
            h.update(&d.digest());
            h.update(&wq::digest(&q));
            wq::check_all(&q, &s.store, &lib)?;
            let passes = timed(&mut |_| {
                let (s, lib, q) = (Arc::clone(&s), Arc::clone(&lib), Arc::clone(&q));
                Box::new(move || {
                    wq::run_all(&q, &s.store, &lib);
                })
            });
            let mut rates = headline("query", "query", q.len() as u64, &passes);
            // The headline is the set's rate over wall time; a query's latency is the stage's.
            rates[0].latency_ns = stage_latency(&passes, "query");
            (
                Shape {
                    items: q.len(),
                    item: "queries",
                    bytes: d.bytes(),
                    digest: *h.finalize().as_bytes(),
                },
                q.len(),
                rates,
            )
        }
        Workload::Measure => {
            let d = wd::generate(opts.size.book_bytes(), opts.seed);
            let corpus = Arc::new(wd::corpus(&d));
            // T6 over three texts at every size (A4-4).
            let pairwise = Arc::new(wd::pairwise(&d));
            let computed = Arc::new(AtomicUsize::new(0));
            let passes = timed(&mut |_| {
                let (corpus, pairwise, computed) = (
                    Arc::clone(&corpus),
                    Arc::clone(&pairwise),
                    Arc::clone(&computed),
                );
                Box::new(move || {
                    let n = wd::measure(&corpus, &pairwise)
                        .iter()
                        .filter(|r| matches!(r.outcome, smysl_measure::Outcome::Value(_)))
                        .count();
                    computed.store(n, Ordering::Relaxed);
                })
            });
            let n = computed.load(Ordering::Relaxed);
            let mut rates = headline("measure", "measure", n as u64, &passes);
            rates[0].latency_ns = stage_latency(&passes, "measure");
            (
                Shape {
                    items: d.bytes(),
                    item: "bytes",
                    bytes: d.bytes(),
                    digest: d.digest(),
                },
                wd::MEASURES.len(),
                rates,
            )
        }
        Workload::Sign => {
            let claims = opts.claims();
            let records = Arc::new(ws::claims(claims));
            let key = Arc::new(signing_key());
            let mut h = blake3::Hasher::new();
            for r in records.iter() {
                h.update(&smysl_core::to_cbor(r));
            }
            let passes = timed(&mut |_| {
                let (records, key) = (Arc::clone(&records), Arc::clone(&key));
                Box::new(move || sign_pass(&key, &records))
            });
            (
                Shape {
                    items: claims,
                    item: "claims",
                    bytes: 0,
                    digest: *h.finalize().as_bytes(),
                },
                0,
                // Named apart from both stages, which are reported beside it.
                headline("sign+verify", "record", records.len() as u64, &passes),
            )
        }
    };
    Ok(Report {
        workload: opts.workload,
        size: opts.size,
        set: opts.workload.set(),
        items: shape.items,
        item: shape.item,
        bytes: shape.bytes,
        seed: opts.seed,
        repeats,
        calls,
        digest: hex(&shape.digest),
        rates,
    })
}

/// A CSV of readings, a row a claim: what `smysl import` takes in.
fn doc_csv(rows: usize, seed: u64) -> String {
    let mut rng = ws::Rng::new(seed ^ 0xC5_5EED);
    let mut out = String::from("host,service,ms\n");
    for i in 0..rows {
        out.push_str(&format!(
            "node-{},svc-{},{}\n",
            i % 17,
            rng.below(6),
            rng.below(2_000)
        ));
    }
    out
}

/// One `doc` pass: the CSV imported, then W-S's claims staged as one document's batch.
fn doc_pass(csv: &str, units: Vec<smysl_core::UnitCore>, relations: Vec<smysl_core::Relation>) {
    use smysl_core::{AgentId, Hlc, Rung};
    use smysl_ingest::import::{from_csv, ImportOptions};
    use smysl_ingest::stage::{self, Attest};
    let agent = AgentId::new("tool:smysl-bench").expect("an agent");
    let opts = ImportOptions::new("bench.csv", agent.clone(), Hlc::zero(agent.clone()));
    let imported = from_csv(csv, &opts);
    assert!(!imported.units.is_empty(), "the CSV imported nothing");
    let attest = Attest::new(agent.clone(), Rung::Document, Hlc::zero(agent));
    let staged = stage::prepare_under(
        &smysl_graph::Store::new(),
        units,
        relations,
        Default::default(),
        Vec::new(),
        &attest,
        None,
    );
    assert!(!staged.units.is_empty(), "nothing was staged");
}

/// The key `sign` signs with: from a fixed seed, as RFC 8032's test keys are.
fn signing_key() -> smysl_sign::SigningKey {
    smysl_sign::SigningKey::from_seed(
        smysl_core::AgentId::new("tool:smysl-bench").expect("an agent"),
        [11; 32],
    )
}

/// One `sign` pass: every record signed, then its signature verified.
fn sign_pass(key: &smysl_sign::SigningKey, records: &[smysl_core::Record]) {
    use smysl_sign::{MemoryKeyResolver, RecordVerdict, ResolvedKey};
    let resolver =
        MemoryKeyResolver::new().with(ResolvedKey::active(key.agent().clone(), key.public_key()));
    for r in records {
        let sig = smysl_sign::sign_record(key, r).expect("a record is signed");
        let v = smysl_sign::verify_record(&sig, r, &resolver);
        assert!(matches!(v, RecordVerdict::Verified { .. }), "{v:?}");
    }
}

fn hex(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_num(x: f64) -> String {
    if x.is_finite() {
        let s = format!("{x:.6}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" {
            "0".into()
        } else {
            s.to_string()
        }
    } else {
        "null".into()
    }
}

fn json_opt(x: Option<u64>) -> String {
    x.map_or("null".to_string(), |n| n.to_string())
}

impl Results {
    /// The result as JSON, schema [`SCHEMA`] (§4.4).
    pub fn to_json(&self) -> String {
        let mut o = String::new();
        o.push_str(&format!(
            "{{\n  \"schema\": {},\n  \"fingerprint\": {{",
            json_str(SCHEMA)
        ));
        for (i, (k, v)) in self.fingerprint.iter().enumerate() {
            o.push_str(if i == 0 { "\n" } else { ",\n" });
            o.push_str(&format!("    {}: {}", json_str(k), json_str(v)));
        }
        o.push_str(if self.fingerprint.is_empty() {
            "},\n"
        } else {
            "\n  },\n"
        });
        o.push_str("  \"runs\": [");
        for (i, r) in self.reports.iter().enumerate() {
            o.push_str(if i == 0 { "\n" } else { ",\n" });
            o.push_str(&format!(
                "    {{\n      \"workload\": {},\n      \"size\": {},\n      \"set\": {},\n      \"items\": {},\n      \"item\": {},\n      \"bytes\": {},\n      \"seed\": {},\n      \"repeats\": {},\n      \"calls\": {},\n      \"digest\": {},\n      \"rates\": [",
                json_str(r.workload.name()),
                json_str(r.size.name()),
                json_str(r.set),
                r.items,
                json_str(r.item),
                r.bytes,
                r.seed,
                r.repeats,
                r.calls,
                json_str(&r.digest),
            ));
            for (j, x) in r.rates.iter().enumerate() {
                o.push_str(if j == 0 { "\n" } else { ",\n" });
                o.push_str(&format!(
                    "        {{ \"stage\": {}, \"unit\": {}, \"median\": {}, \"min\": {}, \"max\": {}, \"cv\": {}, \"unstable\": {}, \"units\": {}, \"bytes\": {}, \"per_call_ns\": {}, \"p50_ns\": {}, \"p90_ns\": {}, \"p99_ns\": {} }}",
                    json_str(&x.stage),
                    json_str(x.unit),
                    json_num(x.median),
                    json_num(x.min),
                    json_num(x.max),
                    json_num(x.cv),
                    x.unstable,
                    x.units,
                    x.bytes,
                    json_opt(x.per_call_ns),
                    json_opt(x.latency_ns.map(|l| l[0])),
                    json_opt(x.latency_ns.map(|l| l[1])),
                    json_opt(x.latency_ns.map(|l| l[2])),
                ));
            }
            o.push_str("\n      ]\n    }");
        }
        o.push_str("\n  ]\n}\n");
        o
    }

    /// [`Results::to_json`] with more top-level keys after `runs`, each `(key, JSON value)`:
    /// `smysl bench --json` adds `against` and `estimate` so.
    pub fn to_json_with(&self, extra: &[(&str, String)]) -> String {
        let mut o = self.to_json();
        if extra.is_empty() {
            return o;
        }
        o.truncate(o.len() - "\n}\n".len());
        for (k, v) in extra {
            o.push_str(&format!(",\n  {}: {v}", json_str(k)));
        }
        o.push_str("\n}\n");
        o
    }

    /// The result as a plain-text table, for stdout (§4.4).
    pub fn to_text(&self) -> String {
        let mut o = String::new();
        for r in &self.reports {
            o.push_str(&format!(
                "{} on {}: {} {}, seed {}, {} repeats{}\n",
                r.workload.name(),
                r.set,
                r.items,
                r.item,
                r.seed,
                r.repeats,
                match r.workload {
                    Workload::Ledger => format!(", {} steps a pass", r.calls),
                    Workload::Check | Workload::Pack => format!(", {} calls a pass", r.calls),
                    _ => String::new(),
                },
            ));
            o.push_str(&format!("  digest {}\n", r.digest));
            for x in &r.rates {
                let per_call = x
                    .per_call_ns
                    .map(|n| format!("  {:.3} ms a call", n as f64 / 1e6))
                    .unwrap_or_default();
                let latency = x
                    .latency_ns
                    .map(|[a, b, c]| {
                        format!(
                            "  p50 {} p90 {} p99 {}",
                            duration(a),
                            duration(b),
                            duration(c)
                        )
                    })
                    .unwrap_or_default();
                o.push_str(&format!(
                    "  {:<13} {:>14} {}/s  (min {}, max {}, cv {:.1} %){}{}{}\n",
                    x.stage,
                    per_second(x.median),
                    x.unit,
                    per_second(x.min),
                    per_second(x.max),
                    x.cv * 100.0,
                    if x.unstable { "  UNSTABLE" } else { "" },
                    per_call,
                    latency,
                ));
            }
        }
        o
    }
}

/// A rate, whole when it is 100 or more and to three significant digits below.
///
/// Whole numbers throughout read `measure` at `--size m`, about 0.11 a second, as `0/s`. The
/// JSON always carries the rate unrounded.
fn per_second(x: f64) -> String {
    match x {
        x if x >= 100.0 => format!("{x:.0}"),
        x if x >= 10.0 => format!("{x:.1}"),
        x if x >= 1.0 => format!("{x:.2}"),
        x => format!("{x:.3}"),
    }
}

/// Nanoseconds, in the unit that reads best.
fn duration(ns: u64) -> String {
    match ns {
        0..=9_999 => format!("{ns} ns"),
        10_000..=9_999_999 => format!("{:.1} µs", ns as f64 / 1e3),
        10_000_000..=9_999_999_999 => format!("{:.1} ms", ns as f64 / 1e6),
        _ => format!("{:.1} s", ns as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_below_one_are_not_read_as_zero() {
        assert_eq!(per_second(111_569.4), "111569");
        assert_eq!(per_second(43.66), "43.7");
        assert_eq!(per_second(5.2), "5.20");
        assert_eq!(per_second(0.107664), "0.108");
        assert_eq!(duration(42_949_672_959), "42.9 s");
        assert_eq!(duration(805_306_367), "805.3 ms");
    }
    use std::sync::atomic::AtomicU64;

    /// A clock that advances a microsecond every time it is read: deterministic, and enough to
    /// make every pass take time.
    fn ticking() -> Clock {
        let t = Arc::new(AtomicU64::new(0));
        Box::new(move || t.fetch_add(1_000, Ordering::SeqCst))
    }

    #[test]
    fn every_workload_without_a_library_runs_and_reports_its_rates() {
        for w in Workload::ALL.into_iter().filter(|w| !w.needs_scratch()) {
            let mut o = Options::new(w, Size::S);
            o.claims = Some(200);
            o.repeats = 2;
            let mut seen = Vec::new();
            let r = run(&o, ticking(), &mut |p, n| seen.push((p, n))).expect("it runs");
            assert_eq!(seen.first(), Some(&(0, 2)), "{w:?}");
            assert_eq!(seen.last(), Some(&(2, 2)), "{w:?}");
            assert!(!r.rates.is_empty());
            for x in &r.rates {
                assert!(x.median > 0.0 && x.units > 0, "{w:?} {x:?}");
            }
            let heard = |s: &str| r.rate(s).map(|x| x.units);
            match w {
                Workload::Ledger => {
                    assert_eq!(heard("ledger.quote"), Some(2 * 200), "two quotes a step");
                    assert_eq!(heard("append"), Some(2 * 200), "a unit and an edge");
                    assert_eq!(heard("ledger.claim"), Some(200));
                }
                Workload::Tel => assert_eq!(heard("ingest.tel"), Some(r.items as u64)),
                Workload::Doc => {
                    assert!(heard("ingest.doc").is_some() && heard("check").is_some())
                }
                Workload::Measure => assert_eq!(heard("measure"), Some(6), "T3 declines at s"),
                Workload::Sign => {
                    assert_eq!(heard("sign"), heard("verify"));
                    assert_eq!(heard("sign"), heard("sign+verify"));
                }
                _ => {}
            }
        }
    }

    #[test]
    fn a_library_workload_without_a_scratch_directory_is_refused() {
        for w in Workload::ALL.into_iter().filter(|w| w.needs_scratch()) {
            let e = run(&Options::new(w, Size::S), ticking(), &mut |_, _| {}).unwrap_err();
            assert!(e.contains("scratch"), "{e}");
        }
    }

    #[test]
    fn one_seed_one_digest() {
        for w in [Workload::Ledger, Workload::Tel, Workload::Doc] {
            let d = |seed| {
                let mut o = Options::new(w, Size::S);
                o.claims = Some(100);
                o.repeats = 1;
                o.seed = seed;
                run(&o, ticking(), &mut |_, _| {}).unwrap().digest
            };
            assert_eq!(d(3), d(3), "{w:?}");
            assert_ne!(d(3), d(4), "{w:?}");
        }
    }

    #[test]
    fn the_spread_is_the_samples() {
        let (m, lo, hi, cv) = stats(&[10.0, 12.0, 11.0]);
        assert_eq!((m, lo, hi), (11.0, 10.0, 12.0));
        assert!((cv - 1.0 / 11.0).abs() < 1e-9);
        assert_eq!(stats(&[5.0]).3, 0.0);
    }

    #[test]
    fn the_json_is_json_shaped() {
        let mut o = Options::new(Workload::Check, Size::S);
        o.claims = Some(50);
        o.repeats = 1;
        let r = run(&o, ticking(), &mut |_, _| {}).unwrap();
        let res = Results {
            fingerprint: vec![("os".into(), "a \"quoted\" os".into())],
            reports: vec![r],
        };
        let j = res.to_json();
        assert!(j.contains("\"schema\": \"smysl-bench/1\""));
        assert!(j.contains("\"os\": \"a \\\"quoted\\\" os\""));
        assert_eq!(j.matches('{').count(), j.matches('}').count());
        assert_eq!(json_num(2.5), "2.5");
        assert_eq!(json_num(3.0), "3");
        assert_eq!(json_num(f64::NAN), "null");
    }
}

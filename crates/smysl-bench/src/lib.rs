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
//! PF-P2 builds W-S (a store, [`ws`]) and three workloads over it: the ledger step, `check` and
//! `pack`. The other workloads of §4.2 arrive in PF-P3.

#![forbid(unsafe_code)]

pub mod ws;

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
    /// The ledger step on W-S (§3): ledger steps a second, the headline.
    Ledger,
    /// `check` over W-S: units checked a second, and the time a call takes.
    Check,
    /// `pack` over W-S with a binding budget: the time a call takes.
    Pack,
}

impl Workload {
    /// Every workload this build runs, in the order `--workload all` runs them.
    pub const ALL: [Workload; 3] = [Workload::Ledger, Workload::Check, Workload::Pack];

    pub fn name(self) -> &'static str {
        match self {
            Workload::Ledger => "ledger",
            Workload::Check => "check",
            Workload::Pack => "pack",
        }
    }

    pub fn parse(s: &str) -> Option<Workload> {
        Workload::ALL.into_iter().find(|w| w.name() == s)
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

    /// W-S's claims at this size: 10³, 10⁴ and 10⁵ (§4.2).
    pub fn claims(self) -> usize {
        match self {
            Size::S => 1_000,
            Size::M => 10_000,
            Size::L => 100_000,
        }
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
}

impl Options {
    pub fn new(workload: Workload, size: Size) -> Options {
        Options {
            workload,
            size,
            claims: None,
            repeats: 5,
            seed: ws::DEFAULT_SEED,
        }
    }

    fn claims(&self) -> usize {
        self.claims.unwrap_or(self.size.claims())
    }
}

/// One stage's rate in a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Rate {
    /// A stage of §3, or `ledger.step`.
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
}

/// One workload's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub workload: Workload,
    pub size: Size,
    pub claims: usize,
    /// Units in the store the workload starts from.
    pub units: usize,
    pub seed: u64,
    pub repeats: usize,
    /// Calls in one pass, for `check` and `pack`; steps, for the ledger.
    pub calls: usize,
    /// BLAKE3 of the workload, hex: the store's log, and the steps for the ledger.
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
    let per_call_ns = per_call.map(|calls| {
        let mut t: Vec<u64> = passes.iter().map(|p| p.ns / calls.max(1) as u64).collect();
        t.sort_unstable();
        t[t.len() / 2]
    });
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
    }
}

/// A stage's units, bytes and busy time in a pass.
fn heard(p: &Pass, stage: Stage) -> (u64, u64, u64) {
    p.snap
        .stage(stage)
        .map_or((0, 0, 0), |s| (s.units, s.bytes, s.busy_ns))
}

/// Run one workload. `progress` is told each pass as it starts: (pass, passes), the first
/// being the untimed warm-up, numbered 0.
pub fn run(opts: &Options, clock: Clock, progress: &mut dyn FnMut(usize, usize)) -> Report {
    let clock = Arc::new(clock);
    let now = || clock();
    let recorder = || {
        let c = Arc::clone(&clock);
        Arc::new(Recorder::new(Box::new(move || c())))
    };
    let claims = opts.claims();
    let w = ws::store(claims, opts.seed);
    let units = w.store.unit_count();
    let repeats = opts.repeats.max(1);
    let mut passes = Vec::with_capacity(repeats);
    let (calls, digest, rates) = match opts.workload {
        Workload::Ledger => {
            let steps = w.steps(claims);
            let mut h = blake3::Hasher::new();
            h.update(w.store.log_hash());
            for s in &steps {
                h.update(s.claim.as_bytes());
                for q in &s.quotes {
                    h.update(q.as_bytes());
                }
            }
            for pass in 0..=repeats {
                progress(pass, repeats);
                let mut store = w.store.clone();
                let rec = recorder();
                let t0 = now();
                let failed: usize = observe(rec.clone(), || {
                    steps.iter().map(|s| ws::ledger_step(&mut store, s)).sum()
                });
                let ns = now().saturating_sub(t0);
                assert_eq!(failed, 0, "a ledger step's quotes did not verify");
                if pass > 0 {
                    passes.push(Pass {
                        ns,
                        snap: rec.snapshot(),
                    });
                }
            }
            let k = steps.len() as u64;
            let rates = vec![
                rate(
                    "ledger.step",
                    "ledger step",
                    &passes,
                    |p| (k, 0, p.ns),
                    None,
                ),
                rate(
                    "ledger.claim",
                    "claim",
                    &passes,
                    |p| heard(p, Stage::LedgerClaim),
                    None,
                ),
                rate(
                    "append",
                    "record",
                    &passes,
                    |p| heard(p, Stage::Append),
                    None,
                ),
                rate(
                    "ledger.quote",
                    "quote",
                    &passes,
                    |p| heard(p, Stage::LedgerQuote),
                    None,
                ),
            ];
            (steps.len(), h.finalize().to_hex().to_string(), rates)
        }
        Workload::Check | Workload::Pack => {
            let store = &w.store;
            let sal = smysl_graph::salience(store, &smysl_graph::SalienceRequest::default());
            // A fraction of what the scope needs, so the greedy has to choose throughout: the
            // budget of the scaling test.
            let req = smysl_pack::PackRequest::budget(claims as u64 * 2);
            let call = || match opts.workload {
                Workload::Pack => {
                    let _ = smysl_pack::pack(store, &sal, &req);
                }
                _ => {
                    let _ = smysl_check::check(store, smysl_check::CheckOptions::default());
                }
            };
            // As many calls a pass as make it 200 ms, fixed by the warm-up's one call.
            progress(0, repeats);
            let t0 = now();
            call();
            let one = now().saturating_sub(t0).max(1);
            let calls = (200_000_000 / one).clamp(1, 1_000) as usize;
            for pass in 1..=repeats {
                progress(pass, repeats);
                let rec = recorder();
                let t0 = now();
                observe(rec.clone(), || (0..calls).for_each(|_| call()));
                passes.push(Pass {
                    ns: now().saturating_sub(t0),
                    snap: rec.snapshot(),
                });
            }
            let n = units as u64 * calls as u64;
            let c = calls as u64;
            let rates = match opts.workload {
                Workload::Pack => {
                    vec![rate("pack", "pack", &passes, |p| (c, 0, p.ns), Some(calls))]
                }
                _ => vec![rate(
                    "check",
                    "unit",
                    &passes,
                    |p| (n, 0, p.ns),
                    Some(calls),
                )],
            };
            (calls, hex(w.store.log_hash()), rates)
        }
    };
    Report {
        workload: opts.workload,
        size: opts.size,
        claims,
        units,
        seed: opts.seed,
        repeats,
        calls,
        digest,
        rates,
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
                "    {{\n      \"workload\": {},\n      \"size\": {},\n      \"claims\": {},\n      \"units\": {},\n      \"seed\": {},\n      \"repeats\": {},\n      \"calls\": {},\n      \"digest\": {},\n      \"rates\": [",
                json_str(r.workload.name()),
                json_str(r.size.name()),
                r.claims,
                r.units,
                r.seed,
                r.repeats,
                r.calls,
                json_str(&r.digest),
            ));
            for (j, x) in r.rates.iter().enumerate() {
                o.push_str(if j == 0 { "\n" } else { ",\n" });
                o.push_str(&format!(
                    "        {{ \"stage\": {}, \"unit\": {}, \"median\": {}, \"min\": {}, \"max\": {}, \"cv\": {}, \"unstable\": {}, \"units\": {}, \"bytes\": {}, \"per_call_ns\": {} }}",
                    json_str(&x.stage),
                    json_str(x.unit),
                    json_num(x.median),
                    json_num(x.min),
                    json_num(x.max),
                    json_num(x.cv),
                    x.unstable,
                    x.units,
                    x.bytes,
                    x.per_call_ns.map_or("null".to_string(), |n| n.to_string()),
                ));
            }
            o.push_str("\n      ]\n    }");
        }
        o.push_str("\n  ]\n}\n");
        o
    }

    /// The result as a plain-text table, for stdout (§4.4).
    pub fn to_text(&self) -> String {
        let mut o = String::new();
        for r in &self.reports {
            o.push_str(&format!(
                "{} on W-S: {} claims, {} units, seed {}, {} repeats, {} {} a pass\n",
                r.workload.name(),
                r.claims,
                r.units,
                r.seed,
                r.repeats,
                r.calls,
                if r.workload == Workload::Ledger {
                    "steps"
                } else {
                    "calls"
                },
            ));
            o.push_str(&format!("  digest {}\n", r.digest));
            for x in &r.rates {
                let per_call = x
                    .per_call_ns
                    .map(|n| format!("  {:.3} ms a call", n as f64 / 1e6))
                    .unwrap_or_default();
                o.push_str(&format!(
                    "  {:<13} {:>14} {}/s  (min {:.0}, max {:.0}, cv {:.1} %){}{}\n",
                    x.stage,
                    format!("{:.0}", x.median),
                    x.unit,
                    x.min,
                    x.max,
                    x.cv * 100.0,
                    if x.unstable { "  UNSTABLE" } else { "" },
                    per_call,
                ));
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A clock that advances a microsecond every time it is read: deterministic, and enough to
    /// make every pass take time.
    fn ticking() -> Clock {
        let t = Arc::new(AtomicU64::new(0));
        Box::new(move || t.fetch_add(1_000, Ordering::SeqCst))
    }

    #[test]
    fn every_workload_runs_and_reports_its_rates() {
        for w in Workload::ALL {
            let mut o = Options::new(w, Size::S);
            o.claims = Some(200);
            o.repeats = 2;
            let mut seen = Vec::new();
            let r = run(&o, ticking(), &mut |p, n| seen.push((p, n)));
            assert_eq!(seen.first(), Some(&(0, 2)), "{w:?}");
            assert_eq!(seen.last(), Some(&(2, 2)), "{w:?}");
            assert!(!r.rates.is_empty());
            for x in &r.rates {
                assert!(x.median > 0.0 && x.units > 0, "{w:?} {x:?}");
            }
            if w == Workload::Ledger {
                let quote = r.rate("ledger.quote").unwrap();
                assert_eq!(quote.units, 2 * 200, "two quotes a step");
                assert_eq!(
                    r.rate("append").unwrap().units,
                    2 * 200,
                    "a unit and an edge"
                );
                assert_eq!(r.rate("ledger.claim").unwrap().units, 200);
            }
        }
    }

    #[test]
    fn one_seed_one_digest() {
        let d = |seed| {
            let mut o = Options::new(Workload::Ledger, Size::S);
            o.claims = Some(100);
            o.repeats = 1;
            o.seed = seed;
            run(&o, ticking(), &mut |_, _| {}).digest
        };
        assert_eq!(d(3), d(3));
        assert_ne!(d(3), d(4));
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
        let r = run(&o, ticking(), &mut |_, _| {});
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

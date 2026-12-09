//! W-S, a store (RFC SMYSL-11 §4.2): one generator for `smysl bench` and the `scaling.rs` tests.
//!
//! The claims are the scaling tests' shape, kept so that their history stays comparable: a
//! baseline evidence unit, then `n` claims each grounded on its predecessor and on one seven
//! back, so the graph is neither a chain (no fan-out) nor a star (no depth), and a rebuttal
//! every ten. Both other shapes would understate the cost of a walk.
//!
//! What a seed decides is what has randomness in it: the telemetry beside the claims. Eight
//! series of one sample a second, each a random walk, kept in an in-memory substrate; exact
//! windows over them materialised through `smysl-tel`'s evidence API and kept as units, as an
//! investigation's consulted windows are. The ledger step's hypotheses quote those windows
//! ([`Ws::steps`]), so rule TQ checks numbers a real window holds.

use smysl_core::schemas::tel;
use smysl_core::{
    canonical_uid, Decimal, KernelType, Record, RelKind, Relation, SourceKind, SourceRef, Status,
    Uid, UnitCore, UnitCoreBuilder,
};
use smysl_graph::Store;
use smysl_series::{MemBackend, Sample, SeriesInfo, Substrate};
use smysl_tel::evidence;

/// The seed `smysl bench` uses unless told otherwise.
pub const DEFAULT_SEED: u64 = 11;

/// How many series the telemetry has.
const SERIES: usize = 8;

/// SplitMix64: small, fast, and the same on every platform, which is all a workload needs.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
}

/// The claims of a W-S store of `n` claims: the records the scaling tests time.
pub fn claims(n: usize) -> Vec<Record> {
    let mut records: Vec<Record> = Vec::new();
    let mut uids: Vec<Uid> = Vec::new();
    let base = UnitCoreBuilder::new(
        KernelType::Evidence,
        "a baseline reading for the scaling measurement",
        Status::Measured,
    )
    .source(SourceRef::new(SourceKind::Metric, "m"))
    .build()
    .expect("a baseline unit");
    uids.push(canonical_uid(&base));
    records.push(Record::Unit(base));
    for i in 0..n {
        let grounds: Vec<Uid> = if i < 7 {
            vec![uids[0]]
        } else {
            vec![uids[i], uids[i - 6]]
        };
        let core = UnitCoreBuilder::new(
            KernelType::Claim,
            format!("generated claim number {i} in the scaling store"),
            Status::Inferred,
        )
        .grounds(grounds)
        .build()
        .expect("a claim");
        uids.push(canonical_uid(&core));
        records.push(Record::Unit(core));
    }
    for i in (0..n).step_by(10) {
        if i + 5 < uids.len() {
            records.push(Record::Relation(Relation::new(
                RelKind::Rebuts,
                uids[i + 5],
                uids[i],
            )));
        }
    }
    records
}

/// A window a hypothesis can quote: its uid and its `max`, as canonical text.
#[derive(Clone, Debug)]
pub struct Quotable {
    pub uid: Uid,
    pub max: String,
}

/// One ledger step's input, drawn before the step is timed: what an agent has decided to say.
#[derive(Clone, Debug)]
pub struct Step {
    pub claim: String,
    pub quotes: [String; 2],
    pub grounds: [Uid; 2],
}

/// A W-S store, and the windows in it a hypothesis can quote.
#[derive(Clone, Debug)]
pub struct Ws {
    pub store: Store,
    pub windows: Vec<Quotable>,
    pub seed: u64,
}

/// A W-S store of `n` claims, with telemetry drawn from `seed`.
///
/// The windows number a tenth of the claims, at least 16 and at most 960, over eight series of
/// an hour each, so a hypothesis has windows to choose from at every size and the store stays
/// mostly claims.
pub fn store(n: usize, seed: u64) -> Ws {
    let mut rng = Rng::new(seed);
    let mut records = claims(n);
    let count = (n / 10).clamp(16, 960);
    let per_series = count.div_ceil(SERIES);
    let hour_s: u64 = 3600;
    let width_ms = hour_s * 1000 / per_series as u64;

    let inst_unit = tel::instrument("exporter", "smysl-bench:ws").expect("an instrument");
    let inst = canonical_uid(&inst_unit);
    records.push(Record::Unit(inst_unit));
    let mut sub = Substrate::new(MemBackend::default());
    let mut windows = Vec::new();
    for s in 0..SERIES {
        let key = format!("bench_load{{series=\"s{s}\"}}");
        let unit = tel::series("prom", &key).expect("a series");
        let uid = canonical_uid(&unit);
        records.push(Record::Unit(unit));
        let info = SeriesInfo {
            scheme: "prom".into(),
            key,
            class: "gauge".into(),
        };
        // A random walk in thousandths, kept positive.
        let mut v: i64 = 50_000 + rng.below(50_000) as i64;
        let samples: Vec<Sample> = (0..hour_s)
            .map(|t| {
                v = (v + rng.below(2_001) as i64 - 1_000).max(1);
                let d = Decimal::parse_token(&format!("{}.{:03}", v / 1000, v % 1000))
                    .expect("a decimal");
                Sample::value(t * 1000, d)
            })
            .collect();
        sub.add(&uid, &inst, &info, &samples).expect("the samples");
        for w in 0..per_series as u64 {
            if windows.len() == count {
                break;
            }
            let m = evidence::materialise(&sub, &uid, &inst, w * width_ms, (w + 1) * width_ms)
                .expect("a window");
            let max = tel::quoted_value(m.unit.payload.as_deref().unwrap_or_default(), "max", None)
                .expect("a window has a max");
            windows.push(Quotable {
                uid: canonical_uid(&m.unit),
                max,
            });
            records.push(Record::Unit(m.unit));
        }
    }
    Ws {
        store: Store::from_records(records),
        windows,
        seed,
    }
}

impl Ws {
    /// `k` ledger steps' inputs: each a hypothesis about two distinct windows, quoting the `max`
    /// of each and grounded on both. Drawn from the store's seed, after the store.
    pub fn steps(&self, k: usize) -> Vec<Step> {
        let mut rng = Rng::new(self.seed ^ 0x5EED_0F57_E9B5_u64);
        let n = self.windows.len() as u64;
        (0..k)
            .map(|i| {
                let a = rng.below(n) as usize;
                let b = (a + 1 + rng.below(n - 1) as usize) % n as usize;
                let (wa, wb) = (&self.windows[a], &self.windows[b]);
                Step {
                    claim: format!("step {i}: load peaked at {} and then at {}", wa.max, wb.max),
                    quotes: [
                        format!("{}#max={}", wa.uid.canonical(), wa.max),
                        format!("{}#max={}", wb.uid.canonical(), wb.max),
                    ],
                    grounds: [wa.uid, wb.uid],
                }
            })
            .collect()
    }
}

/// One ledger step (RFC SMYSL-11 §3): build the hypothesis (`ledger.claim`), append it with its
/// `explains` edge (`append`), and verify its quotes by rule TQ (`ledger.quote`). Returns how
/// many quotes failed, which for a step from [`Ws::steps`] is none.
pub fn ledger_step(store: &mut Store, step: &Step) -> usize {
    let h: UnitCore = smysl_tel::investigate::hypothesis(
        &step.claim,
        &step.quotes,
        Some(step.grounds[0]),
        step.grounds.to_vec(),
    );
    let hu = canonical_uid(&h);
    let explains = smysl_tel::investigate::explains(hu, step.grounds[0]);
    store
        .append(&[Record::Unit(h.clone()), Record::Relation(explains)])
        .expect("a ledger step appends");
    tel::rule_tq_violations(&h, |u| {
        smysl_graph::StoreRead::get(store, u).map(|x| x.core.payload.clone().unwrap_or_default())
    })
    .len()
}

/// The agent a committed step is attested to.
pub const AGENT: &str = "model:bench/ws";

/// One ledger step as an agent commits it (RFC SMYSL-11 A4-9): the step's hypothesis and its
/// `explains` edge staged against the store's kept check (`prepare_checked`, AC-8), appended, and
/// the kept check advanced. `at` is the attestation's clock, supplied (A2). Returns how many of
/// the hypothesis's quotes rule TQ failed (`SMY-W606`), plus one if the batch did not check
/// clean, which for a step from [`Ws::steps`] is none.
pub fn ledger_commit(
    store: &mut Store,
    checked: &mut smysl_check::incremental::Checked,
    agent: &smysl_core::AgentId,
    step: &Step,
    at: u64,
) -> usize {
    let h: UnitCore = smysl_tel::investigate::hypothesis(
        &step.claim,
        &step.quotes,
        Some(step.grounds[0]),
        step.grounds.to_vec(),
    );
    let hu = canonical_uid(&h);
    let explains = smysl_tel::investigate::explains(hu, step.grounds[0]);
    let attest = smysl_ingest::stage::Attest::new(
        agent.clone(),
        smysl_core::Rung::Document,
        smysl_core::Hlc::new(at, 0, agent.clone()),
    );
    let mut staged = smysl_ingest::stage::prepare_checked(
        store,
        checked,
        vec![h],
        vec![explains],
        std::collections::BTreeMap::new(),
        Vec::new(),
        &attest,
        Vec::new(),
    );
    let raised = usize::from(staged.has_errors())
        + staged
            .report
            .diagnostics
            .iter()
            .filter(|d| {
                d.code == smysl_core::Code::W606 && d.subject == smysl_core::Subject::Unit(hu)
            })
            .count();
    let records = staged.records();
    let batch = staged.checked.take().expect("prepare_checked checks");
    store.append(&records).expect("a ledger commit appends");
    checked.advance(batch);
    raised
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_seed_one_store() {
        let a = store(200, 7);
        let b = store(200, 7);
        let c = store(200, 8);
        assert_eq!(a.store.log_hash(), b.store.log_hash());
        assert_ne!(a.store.log_hash(), c.store.log_hash());
        assert_eq!(a.windows.len(), 20);
    }

    #[test]
    fn the_claims_are_the_scaling_tests_shape() {
        let r = claims(100);
        // The baseline, 100 claims, and a rebuttal every ten.
        assert_eq!(r.len(), 1 + 100 + 10);
    }

    /// A committed step checks clean against the kept check, and the kept check stays what the
    /// full one says of the store (AC-8).
    #[test]
    fn a_committed_step_checks_clean_and_keeps_the_check() {
        let ws = store(300, DEFAULT_SEED);
        let mut s = ws.store.clone();
        let opts = smysl_check::CheckOptions::default();
        let mut checked = smysl_check::incremental::Checked::new(&s, &opts);
        let agent = smysl_core::AgentId::new(AGENT).expect("an agent id");
        let before = smysl_graph::StoreRead::unit_count(&s);
        for (i, step) in ws.steps(20).iter().enumerate() {
            assert_eq!(
                ledger_commit(&mut s, &mut checked, &agent, step, 1 + i as u64),
                0
            );
        }
        assert_eq!(smysl_graph::StoreRead::unit_count(&s), before + 20);
        assert_eq!(*checked.report(), smysl_check::check(&s, opts.clone()));
        // A quote the window does not hold is counted.
        let mut bad = ws.steps(21).pop().expect("a step");
        bad.claim.push_str(", misquoted");
        bad.quotes[0] = format!("{}#max=0.001", bad.grounds[0].canonical());
        assert_eq!(ledger_commit(&mut s, &mut checked, &agent, &bad, 99), 1);
        assert_eq!(*checked.report(), smysl_check::check(&s, opts));
    }

    #[test]
    fn a_step_quotes_what_its_windows_hold() {
        let ws = store(300, DEFAULT_SEED);
        let mut s = ws.store.clone();
        let before = smysl_graph::StoreRead::unit_count(&s);
        for step in ws.steps(50) {
            assert_eq!(ledger_step(&mut s, &step), 0, "{}", step.claim);
            assert_ne!(step.grounds[0], step.grounds[1]);
        }
        assert_eq!(smysl_graph::StoreRead::unit_count(&s), before + 50);
    }

    #[test]
    fn a_wrong_quote_is_caught() {
        let ws = store(300, DEFAULT_SEED);
        let mut s = ws.store.clone();
        let mut step = ws.steps(1).remove(0);
        step.quotes[1] = format!("{}#max=-1", step.grounds[1].canonical());
        assert_eq!(ledger_step(&mut s, &step), 1);
    }
}

//! PF-5 (RFC SMYSL-11 §6, as A1-8 rewords it): a running program doing only the measured work
//! reads, from its own recorder over 10 s, a rate within 5 % of the one `smysl bench` reports
//! on the same workload.
//!
//! ```text
//! cargo test -p smysl-bench --release --test agreement -- --ignored --nocapture
//! ```
//!
//! The running program does what an embedder would: it installs a `Recorder` for its whole run
//! and keeps working, here the ledger step on W-S at size `m`, pass after pass, each pass on a
//! fresh copy of the store as the bench's are. The copies are made, and the grown stores
//! dropped, on two other threads, so the observed thread's 10 s hold the measured work and a
//! channel's hand-over, as the bench's timed passes do. (The first build copied on the observed
//! thread, and read 6 to 7 % low for it: A1-5.) After 13 s it reads `ledger.claim`'s rate over
//! the last 10 s, one claim a step. The bench's figure is its headline, ledger steps a second.
//!
//! `#[ignore]`: a measurement on the release machine, not a gate CI can hold.

use std::sync::mpsc::{channel, sync_channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

use smysl_bench::{run, ws, Options, Size, Workload};
use smysl_core::perf::{observe, Clock, Recorder, Stage};

fn clock() -> Clock {
    let origin = Instant::now();
    Box::new(move || u64::try_from(origin.elapsed().as_nanos()).unwrap_or(u64::MAX))
}

#[test]
#[ignore = "a measurement on the release machine, not a gate"]
fn the_live_rate_agrees_with_the_bench() {
    let claims = Size::M.claims();
    let w = ws::store(claims, ws::DEFAULT_SEED);
    let steps = w.steps(claims);

    // Fresh copies made ahead on one thread, grown stores dropped on another.
    let (fresh_tx, fresh) = sync_channel(2);
    let (grown, grown_rx) = channel::<smysl_graph::Store>();
    let base = w.store.clone();
    let maker = std::thread::spawn(move || while fresh_tx.send(base.clone()).is_ok() {});
    let dropper = std::thread::spawn(move || grown_rx.into_iter().for_each(drop));

    let rec = Arc::new(Recorder::new(clock()));
    let start = Instant::now();
    let mut passes = 0;
    observe(rec.clone(), || {
        while start.elapsed() < Duration::from_secs(13) {
            let mut store = fresh.recv().expect("the maker runs");
            for s in &steps {
                assert_eq!(ws::ledger_step(&mut store, s), 0);
            }
            grown.send(store).expect("the dropper runs");
            passes += 1;
        }
    });
    let live = rec
        .snapshot()
        .stage(Stage::LedgerClaim)
        .expect("claims were made")
        .rate[1];
    drop((fresh, grown));
    maker.join().expect("maker");
    dropper.join().expect("dropper");

    let mut o = Options::new(Workload::Ledger, Size::M);
    o.repeats = 5;
    let report = run(&o, clock(), &mut |_, _| {}).expect("the ledger runs");
    let bench = report.rate("ledger.step").expect("the headline").median;

    let diff = live / bench - 1.0;
    println!(
        "\nPF-5 on W-S at m ({claims} claims, {} steps a pass)\n  live, over 10 s, {passes} passes: {live:.0} steps/s\n  bench, median of 5:             {bench:.0} steps/s\n  difference: {:+.1} %\n",
        steps.len(),
        diff * 100.0
    );
}

/// PF-3 (RFC SMYSL-11 §6): the ledger step observed by a `Recorder` is at most 2 % slower than
/// unobserved. The two alternate in one process, pass by pass, so the machine's drift falls on
/// both alike, and each is the median of 42 passes.
#[test]
#[ignore = "a measurement on the release machine, not a gate"]
fn observing_the_ledger_step_costs_little() {
    let claims = Size::M.claims();
    let w = ws::store(claims, ws::DEFAULT_SEED);
    let steps = w.steps(claims);
    let pass = |observed: bool| {
        let mut store = w.store.clone();
        let work = |store: &mut smysl_graph::Store| {
            for s in &steps {
                ws::ledger_step(store, s);
            }
        };
        let t = Instant::now();
        if observed {
            let rec = Arc::new(Recorder::new(clock()));
            observe(rec, || work(&mut store));
        } else {
            work(&mut store);
        }
        let ns = t.elapsed().as_nanos() as f64;
        drop(store);
        ns
    };
    pass(false);
    pass(true);
    let (mut off, mut on) = (Vec::new(), Vec::new());
    for i in 0..42 {
        // Alternate which goes first, so neither always follows the other's drop.
        let first = i % 2 == 0;
        let a = pass(first);
        let b = pass(!first);
        let (o, u) = if first { (a, b) } else { (b, a) };
        on.push(o);
        off.push(u);
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let (m_on, m_off) = (median(&mut on), median(&mut off));
    println!(
        "\nPF-3 on W-S at m ({claims} claims, {} steps a pass, 42 passes each)\n  unobserved: {:.2} ms a pass\n  observed:   {:.2} ms a pass\n  cost of observing: {:+.2} %\n",
        steps.len(),
        m_off / 1e6,
        m_on / 1e6,
        (m_on / m_off - 1.0) * 100.0
    );
}

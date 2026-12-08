//! In-process cost of `pack`, isolated from parsing and process startup.
//!
//! ```text
//! cargo test -p smysl-pack --release --test scaling -- --ignored --nocapture
//! ```
//!
//! Lived in `smysl-graph`'s tests until it turned out that a dev-dependency on `smysl-pack`
//! from `smysl-graph`, which `smysl-pack` depends on normally, is a **circular dependency
//! that cannot be published** — each would need the other on crates.io first. Found by a
//! dry run before the first publish. It belongs here regardless: a crate should measure its
//! own operation.
//!
//! The companion measurement of `salience` stays in `smysl-graph` for the same reason.
//!
//! `#[ignore]` because it is a measurement, not a gate. Timing assertions on shared CI
//! runners fail for reasons that have nothing to do with the code, and a test that cries
//! wolf gets muted — which costs more than the coverage it was supposed to buy.

use std::time::Instant;

use smysl_graph::{salience, SalienceRequest, Store};

/// W-S (RFC SMYSL-11 §4.2) at `n` claims, from the one generator `smysl bench` uses, so a ratio
/// here and a per-call time there are measured on the same store (PF-6). Its claims are the
/// shape this test always had: each grounded on its predecessor and on one seven back, so the
/// graph is neither a chain (no fan-out) nor a star (no depth), and a rebuttal every ten. Beside
/// them, a tenth as many telemetry windows (at least 16, at most 960).
fn store(n: usize) -> Store {
    smysl_bench::ws::store(n, smysl_bench::ws::DEFAULT_SEED).store
}

/// Median of five, so one scheduling hiccup does not become the number.
fn timed(f: impl Fn()) -> f64 {
    let mut runs: Vec<f64> = (0..5)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    runs[2]
}

#[test]
#[ignore = "a measurement, not a gate"]
fn pack_per_call_cost_when_the_budget_binds() {
    use smysl_pack::{pack, PackRequest};

    println!("\npack with a binding budget, in process, median of 5\n");
    println!("{:>7}  {:>10}  {:>8}", "units", "ms", "x per 2x");
    let mut prev: Option<f64> = None;
    for n in [1_000usize, 2_000, 4_000, 8_000, 16_000] {
        let s = store(n);
        let sal = salience(&s, &SalienceRequest::default());
        // A fraction of what the scope needs, so the greedy has to choose throughout.
        let budget = (n as u64) * 2;
        let ms = timed(|| {
            let _ = pack(&s, &sal, &PackRequest::budget(budget));
        });
        let ratio = match prev {
            Some(p) if p > 0.0 => format!("{:.2}", ms / p),
            _ => "-".to_string(),
        };
        println!("{n:>7}  {ms:>10.2}  {ratio:>8}");
        prev = Some(ms);
    }
    println!("\n2.0 = linear, 4.0 = quadratic\n");
}

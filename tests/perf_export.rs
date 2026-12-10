//! RFC SMYSL-11 §5.4: a program's performance, out as Prometheus text and as smysl telemetry.
#![cfg(feature = "tel")]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use smysl::perf::{done, observe, span, to_series, Recorder, Stage, Unrecorded};

fn recorded() -> Arc<Recorder> {
    let t = Arc::new(AtomicU64::new(0));
    let c = t.clone();
    let rec = Arc::new(Recorder::new(Box::new(move || c.load(Ordering::SeqCst))));
    observe(rec.clone(), || {
        let op = span(Stage::Check);
        t.store(2_000_000, Ordering::SeqCst);
        done(Stage::Check, 40, 4_000);
        drop(op);
        done(Stage::Append, 7, 700);
    });
    rec
}

#[test]
fn a_snapshot_reads_back_as_series_through_smysls_own_reader() {
    let snap = recorded().snapshot();
    let s = to_series(&snap, 1_700_000_000_000, "host-a:1", &Unrecorded).expect("records");

    // Per stage: four counters, in flight, three rates, nine window percentiles, the summary's
    // three percentiles, sum and count, and the maximum; and the recorder's elapsed time.
    let per_stage = 4 + 1 + 3 + 9 + 5 + 1;
    assert_eq!(s.series.len(), 1 + per_stage * snap.stages.len());

    let find = |key: &str| {
        s.series
            .iter()
            .find(|x| x.info.key == key)
            .unwrap_or_else(|| panic!("no series {key}"))
    };
    let units =
        find("smysl_stage_units_total{instance=\"host-a:1\",job=\"smysl\",stage=\"check\"}");
    assert_eq!(units.info.class, "counter");
    assert_eq!(units.samples.len(), 1);
    assert_eq!(units.samples[0].ts_ms(), 1_700_000_000_000);
    assert_eq!(units.samples[0].value_dec().to_string(), "40");
    let busy = find(
        "smysl_stage_latency_seconds_sum{instance=\"host-a:1\",job=\"smysl\",stage=\"check\"}",
    );
    assert_eq!(busy.samples[0].value_dec().to_string(), "0.002");
    let rate = find(
        "smysl_stage_rate{instance=\"host-a:1\",job=\"smysl\",stage=\"append\",window=\"60s\"}",
    );
    assert_eq!(rate.info.class, "gauge");

    // The process is the series' origin, and the scrape how they came.
    assert!(!s.lineage.relations.is_empty());
}

#[test]
fn the_same_snapshot_and_time_give_the_same_series() {
    let snap = recorded().snapshot();
    let a = to_series(&snap, 5, "i", &Unrecorded).unwrap();
    let b = to_series(&snap, 5, "i", &Unrecorded).unwrap();
    let uids = |s: &smysl::tel::scrape::Scraped| s.series.iter().map(|x| x.uid).collect::<Vec<_>>();
    assert_eq!(uids(&a), uids(&b));
    assert_eq!(a.inst, b.inst);
}

//! `smysl bench` (RFC SMYSL-11 §4): what the command does with its arguments.
//!
//! These binaries are debug builds, which the command refuses, and the first test holds that.
//! The others set `SMYSL_BENCH_ALLOW_DEBUG`, the test suite's own permission, and check the
//! shape of what comes out, never a rate: a debug build's rates mean nothing.

#![cfg(all(feature = "cli", feature = "bench"))]

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_smysl");

fn run(args: &[&str], allow: bool) -> Output {
    let mut c = Command::new(BIN);
    c.arg("bench").args(args).arg("--noprogress");
    if allow {
        c.env("SMYSL_BENCH_ALLOW_DEBUG", "1");
    } else {
        c.env_remove("SMYSL_BENCH_ALLOW_DEBUG");
    }
    c.output().expect("the binary runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn a_debug_build_refuses() {
    if !cfg!(debug_assertions) {
        return;
    }
    let out = run(&["--claims", "50", "--repeats", "1"], false);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("debug build"),
        "{}",
        text(&out.stderr)
    );
    assert!(out.stdout.is_empty());
}

#[test]
fn every_workload_reports_its_stages_and_the_machine() {
    let out = run(&["--claims", "100", "--repeats", "1", "--json"], true);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON on stdout");
    assert_eq!(j["schema"], "smysl-bench/1");
    for key in [
        "smysl", "commit", "rustc", "profile", "os", "arch", "cpu", "cores", "memory",
    ] {
        assert!(j["fingerprint"][key].is_string(), "{key}: {j}");
    }
    let runs = j["runs"].as_array().unwrap();
    let names: Vec<&str> = runs
        .iter()
        .map(|r| r["workload"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["ledger", "check", "pack", "tel", "text", "doc", "lib", "query", "measure", "sign"]
    );
    let stages: Vec<&str> = runs[0]["rates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["stage"].as_str().unwrap())
        .collect();
    assert_eq!(
        stages,
        ["ledger.step", "append", "ledger.claim", "ledger.quote"]
    );
    // Every stage of RFC SMYSL-11 §3 but `model` (PF-P4's) is heard by some workload: PF-P3's
    // exit.
    let heard: std::collections::BTreeSet<&str> = runs
        .iter()
        .flat_map(|r| r["rates"].as_array().unwrap())
        .map(|x| x["stage"].as_str().unwrap())
        .collect();
    for stage in [
        "ingest.tel",
        "ingest.text",
        "ingest.doc",
        "ingest.lib",
        "index",
        "append",
        "ledger.claim",
        "ledger.quote",
        "check",
        "query",
        "pack",
        "measure",
        "sign",
        "verify",
    ] {
        assert!(heard.contains(stage), "{stage} unheard: {heard:?}");
    }
    for r in runs {
        if r["set"] == "W-S" {
            assert_eq!(r["items"], 100, "{}", r["workload"]);
        }
        assert_eq!(r["digest"].as_str().unwrap().len(), 64);
    }
}

#[test]
fn one_seed_one_digest_and_out_writes_the_json() {
    let dir = std::env::temp_dir().join(format!("smysl-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("b.json");
    let digest = |seed: &str, out: Option<&str>| {
        let mut a = vec![
            "--workload",
            "ledger",
            "--claims",
            "60",
            "--repeats",
            "1",
            "--seed",
            seed,
        ];
        if let Some(o) = out {
            a.extend(["--out", o]);
        }
        let out = run(&a, true);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let t = text(&out.stdout);
        assert!(t.starts_with("ledger on W-S: 60 claims"), "{t}");
        t.lines()
            .find_map(|l| l.trim().strip_prefix("digest ").map(str::to_string))
            .expect("a digest line")
    };
    let a = digest("5", Some(file.to_str().unwrap()));
    assert_eq!(a, digest("5", None));
    assert_ne!(a, digest("6", None));
    let j: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(j["runs"][0]["digest"], a.as_str());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn nonsense_is_refused_by_name() {
    for (args, says) in [
        (&["--workload", "web"][..], "web"),
        (&["--repeats", "0"][..], "--repeats"),
        (&["--claims", "0"][..], "--claims"),
        (&["--size", "xl"][..], "xl"),
    ] {
        let out = run(args, true);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            text(&out.stderr).contains(says),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
}

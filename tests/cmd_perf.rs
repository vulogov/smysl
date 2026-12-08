//! `--perf` (RFC SMYSL-11 §5.4): how fast each stage went, on stderr when the command ends, and
//! never on stdout (PF-4).
#![cfg(feature = "cli")]

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_smysl");
const DOC: &str = "fixtures/corpus/F1-incident.smy";

fn smysl(args: &[&str]) -> Output {
    Command::new(BIN)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(args)
        .output()
        .expect("runs")
}

#[test]
fn perf_changes_no_byte_of_stdout() {
    for args in [
        &["check", DOC][..],
        &["--format", "surface", "pack", "--budget", "120", DOC],
        &["salience", DOC],
        &["fmt", DOC],
    ] {
        let plain = smysl(args);
        let mut with: Vec<&str> = args.to_vec();
        with.push("--perf");
        let perf = smysl(&with);
        assert_eq!(plain.status.code(), perf.status.code(), "{args:?}");
        assert_eq!(plain.stdout, perf.stdout, "{args:?}: --perf reached stdout");
        let err = String::from_utf8_lossy(&perf.stderr);
        assert!(err.contains("perf: "), "{args:?}: {err}");
    }
}

#[test]
fn perf_reports_the_stages_a_command_ran() {
    let out = smysl(&["--perf", "check", DOC]);
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err
        .lines()
        .find(|l| l.trim_start().starts_with("check "))
        .unwrap_or_else(|| panic!("no check line: {err}"));
    assert!(line.contains("unit(s)") && line.contains("p99"), "{line}");

    let out = smysl(&["--perf", "fmt", DOC]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("no stage did any work"), "{err}");
}

#[test]
fn perf_json_is_one_object_on_the_last_line() {
    let out = smysl(&[
        "--format",
        "surface",
        "pack",
        "--budget",
        "120",
        "--perf=json",
        DOC,
    ]);
    assert!(out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    let last = err.lines().last().expect("a line");
    let v: serde_json::Value = serde_json::from_str(last).unwrap_or_else(|e| panic!("{e}: {last}"));
    assert_eq!(v["schema"], "smysl-perf/1");
    let stages = v["stages"].as_array().expect("stages");
    let pack = stages
        .iter()
        .find(|s| s["stage"] == "pack")
        .expect("pack heard");
    assert_eq!(pack["unit"], "pack");
    assert_eq!(pack["units"], 1);
    assert_eq!(pack["in_flight"], 0);
    assert!(pack["p50_ns"].as_u64().unwrap() <= pack["max_ns"].as_u64().unwrap());
}

#[test]
fn perf_takes_its_form_only_after_an_equals_sign() {
    // `--perf check` is the flag and the command, not a form named `check`.
    assert!(smysl(&["--perf", "check", DOC]).status.success());
    let out = smysl(&["--perf=xml", "check", DOC]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn without_perf_nothing_is_reported() {
    let out = smysl(&["check", DOC]);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("perf: "));
}

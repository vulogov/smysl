//! GE-M7, stage M7-R (RFC SMYSL-10): does an agent doing root-cause analysis do it better when it
//! writes into smysl? The harness: RCAEval RE2 cases, four arms, one oracle.
//!
//! - **(a)** the agent alone: tools return text, nothing is recorded;
//! - **(b)** the agent with smysl: each tool's units are committed with `consulted`, each
//!   hypothesis is a unit with grounds and quotes, and `hypothesise` answers with its effective
//!   status, rule TQ's `SMY-W606` per quote, and kind 6;
//! - **(c)** BARO's ranking alone;
//! - **(d)** (b) with BARO's ranking in the ledger and listed in the first message;
//! - **(e)** (d)'s run, its answer completed from BARO's ranking (RFC SMYSL-10 A4-2): no run of
//!   its own, and the agent is not told;
//! - **(f)** on an M7-P5 case, (a) without the `changes` tool and the answer's `change` (RFC
//!   SMYSL-10 A20): what the change data is worth to the agent at all.
//!
//! A run that spends its budget without answering gets one forced step whose only branch is
//! `answer` (A4-3); its score records `forced`.
//!
//! **Modes:**
//!
//! - `run --data DIR --cases FILE [--arms a,b,c,d,e] [--model M] [--endpoint URL] [--steps 25]
//!   [--ctx 32768] [--shuffle SEED] [--out DIR] [--provider ollama|claude] [--effort E]
//!   [--max-cost USD]`: each case × arm, a JSON line per run in `DIR/runs.jsonl`, the
//!   transcripts beside it, a table at the end. `--shuffle SEED` runs the cases in a seeded
//!   order: a run's result depends on what the model server ran before it (A4-10). `FILE` lists cases as `<system>/<service>_<fault>/<rep>`.
//!   `--provider claude` (a build with `remote`, M7-P4, RFC SMYSL-10 A6-8) runs the agent on the
//!   Claude API, `claude-haiku-5-5` unless `--model` says otherwise, thinking off, at `--effort`
//!   (`medium`), with the key from `ANTHROPIC_API_KEY`; `--max-cost` is required, and each
//!   request's usage and price go to `DIR/requests.jsonl`.
//! - `check-data --data DIR [--systems RE2-OB,RE2-SS,RE2-TT]`: what R1 left to the data (R1-3,
//!   R1-7): the files per system, and the leakage check over every case: no tool result names
//!   the root cause's service by any spelling. For an M7-P5 system (`TT-M7`, RFC SMYSL-10 A10),
//!   also the `changes` tool's results, and A10-4: no result names a fault type, the injection
//!   tool or its namespace, and no snapshot holds a Chaos Mesh object.
//! - `steps --runs FILE`: what the per-call timer recorded (RFC SMYSL-11 §4.7): per arm, each
//!   tool call's time with the model's request excluded, the model's and the ledger's setup;
//!   smysl's stages; and each arm's tool time a step against (a)'s, paired by case. Runs before
//!   the timer (M7-P5c's) carry none and are skipped.
//! - `sample --data DIR [--rep N]`: the scored sample and the pilot's six, as `fixtures/ge_m7/`
//!   lists them; with `--rep 3`, the held-out cases of A4-1 (`held-out.txt`).
//!
//! The data is not in the repository (CC BY 4.0, about 32 GB extracted): `make ge-m7-data` names
//! where it comes from. The fixtures under `fixtures/ge_m7/` are two synthetic cases in RE2's
//! layout, for the test below, which runs every arm with a scripted agent and no model.

mod agent;
mod case;
#[cfg(feature = "remote")]
mod claude;
mod k8s;
mod oracle;
mod world;

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use smysl::{AgentId, ProviderConfig, ProviderId};

use agent::{Agent, Loop, ModelAgent, Run};
use case::Raw;
use world::{World, CASE_S};

/// One run's scores (§6).
#[derive(Debug, Clone, Default)]
struct Score {
    case: String,
    arm: String,
    model: String,
    root: String,
    fault: String,
    ranking: Vec<String>,
    /// (c), (d), (e): BARO's ranking.
    baro: Vec<String>,
    /// The answer came from the forced step (A4-3).
    forced: bool,
    /// 1-based rank of the root cause, 0 when absent.
    rank: usize,
    claims: usize,
    /// Quotes of a change's values (RFC SMYSL-10 A20): not claims, not fabrications.
    misfiled: usize,
    fabricated: usize,
    fabricated_strict: usize,
    /// (b), (d): quotes in hypotheses, and rule TQ against the oracle.
    tq_quotes: usize,
    tq_tp: usize,
    tq_fp: usize,
    tq_fn: usize,
    consulted: usize,
    cited: usize,
    hypotheses: usize,
    steps: usize,
    protocol: Option<String>,
    arg_errors: usize,
    capped: usize,
    input_tokens: u64,
    output_tokens: u64,
    secs: f64,
    calls: BTreeMap<String, usize>,
    /// M7-P5 (RFC SMYSL-10 A10-11): the case's kind, `C` or `D`; the answer's `change`; whether
    /// it is the causal change (G-6), a change at all (G-13), or a change the tool never had;
    /// and whether a hypothesis's grounds cite the causal change.
    kind: String,
    change: Option<String>,
    change_causal: bool,
    change_named: bool,
    change_unknown: bool,
    grounds_causal: bool,
    /// Every quote the oracle calls fabricated, or not TQ's spelling: where, the quote, why.
    verdicts: Vec<serde_json::Value>,
    /// RFC SMYSL-11 §4.7, after M7-P5c: each executed tool call's time, the model's request
    /// excluded; the model's time; opening the ledger and committing BARO's ranking, (b) and (d)
    /// only; and smysl's stages during the tool calls.
    tools: Vec<agent::Timed>,
    model_ns: u64,
    setup_ns: u64,
    stages: Vec<agent::StageTime>,
}

impl Score {
    fn json(&self) -> serde_json::Value {
        let mut v = serde_json::json!({
            "case": self.case, "arm": self.arm, "model": self.model, "root": self.root, "fault": self.fault,
            "ranking": self.ranking, "baro": self.baro, "forced": self.forced, "rank": self.rank, "claims": self.claims, "misfiled": self.misfiled,
            "fabricated": self.fabricated, "fabricated_strict": self.fabricated_strict,
            "tq_quotes": self.tq_quotes, "tq_tp": self.tq_tp, "tq_fp": self.tq_fp,
            "tq_fn": self.tq_fn, "consulted": self.consulted, "cited": self.cited,
            "hypotheses": self.hypotheses, "steps": self.steps, "protocol": self.protocol,
            "arg_errors": self.arg_errors, "capped": self.capped,
            "input_tokens": self.input_tokens, "output_tokens": self.output_tokens,
            "secs": self.secs, "calls": self.calls, "verdicts": self.verdicts,
            "kind": self.kind, "change": self.change, "change_causal": self.change_causal,
            "change_named": self.change_named, "change_unknown": self.change_unknown,
            "grounds_causal": self.grounds_causal,
        });
        let tools: Vec<serde_json::Value> = self
            .tools
            .iter()
            .map(|t| serde_json::json!({"tool": t.tool, "ns": t.ns}))
            .collect();
        let stages: Vec<serde_json::Value> = self
            .stages
            .iter()
            .map(|t| {
                serde_json::json!({"stage": t.stage, "ops": t.ops, "units": t.units, "busy_ns": t.busy_ns})
            })
            .collect();
        if let Some(o) = v.as_object_mut() {
            o.insert("tools".into(), tools.into());
            o.insert("model_ns".into(), self.model_ns.into());
            o.insert("setup_ns".into(), self.setup_ns.into());
            o.insert("stages".into(), stages.into());
        }
        v
    }
}

/// `cases` in an order seeded by `seed` (Fisher–Yates over `case::Rng`).
fn shuffled(mut cases: Vec<String>, seed: &str) -> Vec<String> {
    let mut rng = case::Rng(case::fnv(seed));
    for i in (1..cases.len()).rev() {
        let j = (rng.next() % (i as u64 + 1)) as usize;
        cases.swap(i, j);
    }
    cases
}

/// `answer` followed by `baro`, repeats removed, the first five kept (A4-2).
fn complete(answer: &[String], baro: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in answer.iter().chain(baro) {
        if !out.contains(s) {
            out.push(s.clone());
        }
    }
    out.truncate(5);
    out
}

/// Arm (e)'s score from (d)'s: the ranking completed, everything else (d)'s.
fn completed(d: &Score) -> Score {
    let ranking = complete(&d.ranking, &d.baro);
    Score {
        arm: "e".into(),
        rank: ranking
            .iter()
            .position(|r| *r == d.root)
            .map_or(0, |i| i + 1),
        ranking,
        ..d.clone()
    }
}

fn note(out: &mut Vec<serde_json::Value>, at: &str, q: &world::Quote, v: &oracle::Verdict) {
    if v.fabricated || !v.strict {
        out.push(serde_json::json!({
            "at": at, "quote": q.text(), "fabricated": v.fabricated, "strict": v.strict,
            "misfiled": v.misfiled, "why": v.why,
        }));
    }
}

fn score(world: &World, arm: &str, model: &str, run: Option<&Run>, ranking: Vec<String>) -> Score {
    let root = world
        .anon
        .to
        .get(&world.raw.root)
        .cloned()
        .unwrap_or_default();
    let mut s = Score {
        case: format!("{}/{}", world.raw.system, world.raw.rel),
        arm: arm.into(),
        model: model.into(),
        rank: ranking.iter().position(|r| *r == root).map_or(0, |i| i + 1),
        root,
        fault: world.raw.fault.clone(),
        ranking,
        kind: world.kind().into(),
        ..Score::default()
    };
    let Some(r) = run else { return s };
    let causal = world.causal_changes();
    if let Some(c) = r.answer.as_ref().and_then(|a| a.change.clone()) {
        let id = c.parse::<smysl::Uid>().ok();
        s.change_named = true;
        s.change_causal = id.is_some_and(|u| causal.contains(&u));
        s.change_unknown = !id.is_some_and(|u| world.change_ids().contains(&u));
        s.change = Some(c);
    }
    s.grounds_causal = world
        .written
        .iter()
        .any(|w| w.grounds.iter().any(|g| causal.contains(g)));
    if let Some(a) = &r.answer {
        for q in &a.quotes {
            let v = oracle::judge(world, q);
            note(&mut s.verdicts, "answer", q, &v);
            if v.misfiled {
                s.misfiled += 1;
                continue;
            }
            s.claims += 1;
            s.fabricated += usize::from(v.fabricated);
            s.fabricated_strict += usize::from(!v.strict);
        }
    }
    for w in &world.written {
        s.hypotheses += 1;
        if w.uid.is_none() {
            continue;
        }
        for (q, tq) in w.quotes.iter().zip(&w.tq) {
            let v = oracle::judge(world, q);
            note(&mut s.verdicts, "hypothesis", q, &v);
            if v.misfiled {
                continue;
            }
            s.tq_quotes += 1;
            match (tq.is_some(), v.fabricated) {
                (true, true) => s.tq_tp += 1,
                (true, false) => s.tq_fp += 1,
                (false, true) => s.tq_fn += 1,
                (false, false) => {}
            }
        }
    }
    (s.consulted, s.cited) = world.evidence_use();
    s.steps = r.steps;
    s.protocol = r.protocol.clone();
    s.arg_errors = r.arg_errors;
    s.capped = r.capped;
    s.input_tokens = r.input_tokens;
    s.output_tokens = r.output_tokens;
    s.secs = r.secs;
    s.calls = r.calls.clone();
    s.forced = r.forced;
    s.tools = r.tools.clone();
    s.model_ns = r.model_ns;
    s.stages = r.stages.clone();
    s
}

/// The alert, the first message of every arm.
fn alert(world: &World) -> String {
    format!(
        "Alert: something is wrong in the system from t = {} s. Find the root-cause service.",
        world.alert_s()
    )
}

struct Settings {
    loop_: Loop,
    model_id: AgentId,
    out: PathBuf,
}

/// Run `arm` on a fresh world of `raw`; `agent` for the arms that have one.
fn run_arm(
    raw: Raw,
    arm: &str,
    agent: Option<&mut dyn Agent>,
    set: &Settings,
) -> (Score, World, Option<Run>) {
    let mut w = World::new(raw);
    let tag = format!("{}__{}", w.raw.system, w.raw.rel.replace('/', "_"));
    if arm == "c" {
        let (_, ranking) = oracle::baro(&w);
        let mut s = score(&w, arm, "baro/1", None, ranking.clone());
        s.baro = ranking;
        return (s, w, None);
    }
    let agent = agent.expect("an agent for arms a, b, d, f");
    // (f): (a) without the `changes` tool (RFC SMYSL-10 A20).
    if arm == "f" {
        w.changes_tool = false;
    }
    let setup = std::time::Instant::now();
    if arm == "b" || arm == "d" {
        w.open_ledger(
            &set.out.join("stores").join(format!("{tag}__{arm}")),
            &set.model_id,
        );
    }
    let mut first = alert(&w);
    let mut baro = Vec::new();
    if arm == "d" {
        let (units, ranking) = oracle::baro(&w);
        w.commit_ranking(&units);
        first.push('\n');
        first.push_str(&oracle::ranking_text(&w, &units, &ranking));
        baro = ranking;
    }
    let setup_ns = if arm == "b" || arm == "d" {
        u64::try_from(setup.elapsed().as_nanos()).unwrap_or(u64::MAX)
    } else {
        0
    };
    let r = agent::run(&mut w, agent, &set.loop_, first);
    let ranking = r
        .answer
        .as_ref()
        .map(|a| a.ranking.clone())
        .unwrap_or_default();
    let mut s = score(&w, arm, &set.loop_.model, Some(&r), ranking);
    s.baro = baro;
    s.setup_ns = setup_ns;
    (s, w, Some(r))
}

fn arg(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1).cloned())
}

fn system_dir(data: &Path, case: &str) -> (PathBuf, String) {
    let (system, rel) = case
        .split_once('/')
        .expect("<system>/<service>_<fault>/<rep>");
    (data.join(system), rel.to_string())
}

fn mean(xs: impl Iterator<Item = f64>) -> f64 {
    let v: Vec<f64> = xs.collect();
    if v.is_empty() {
        f64::NAN
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

fn table(scores: &[Score]) {
    let mut arms: Vec<&str> = scores.iter().map(|s| s.arm.as_str()).collect();
    arms.sort_unstable();
    arms.dedup();
    println!(
        "\narm  runs  AC@1   AC@3   AC@5   fab(tol)  fab(strict)  claims  TQ P    TQ R    unused  protocol  forced  steps  in-tok/run  s/run"
    );
    for arm in arms {
        let v: Vec<&Score> = scores.iter().filter(|s| s.arm == arm).collect();
        let ac = |k: usize| {
            mean(
                v.iter()
                    .map(|s| f64::from(u8::from(s.rank >= 1 && s.rank <= k))),
            )
        };
        let claims: usize = v.iter().map(|s| s.claims).sum();
        let rate = |n: usize| {
            if claims == 0 {
                f64::NAN
            } else {
                n as f64 / claims as f64
            }
        };
        let (tp, fp, fnn) = v.iter().fold((0, 0, 0), |a, s| {
            (a.0 + s.tq_tp, a.1 + s.tq_fp, a.2 + s.tq_fn)
        });
        let p = if tp + fp == 0 {
            f64::NAN
        } else {
            tp as f64 / (tp + fp) as f64
        };
        let r = if tp + fnn == 0 {
            f64::NAN
        } else {
            tp as f64 / (tp + fnn) as f64
        };
        let (cons, cited) = v
            .iter()
            .fold((0, 0), |a, s| (a.0 + s.consulted, a.1 + s.cited));
        let unused = if cons == 0 {
            f64::NAN
        } else {
            (cons - cited) as f64 / cons as f64
        };
        let proto = v.iter().filter(|s| s.protocol.is_some()).count();
        let forced = v.iter().filter(|s| s.forced).count();
        println!(
            "{arm:<4} {:>4}  {:.3}  {:.3}  {:.3}  {:>8.3}  {:>11.3}  {claims:>6}  {p:.3}  {r:.3}  {unused:>6.3}  {proto:>8}  {forced:>6}  {:>5.1}  {:>10.0}  {:>5.1}",
            v.len(),
            ac(1),
            ac(3),
            ac(5),
            rate(v.iter().map(|s| s.fabricated).sum()),
            rate(v.iter().map(|s| s.fabricated_strict).sum()),
            mean(v.iter().map(|s| s.steps as f64)),
            mean(v.iter().map(|s| s.input_tokens as f64)),
            mean(v.iter().map(|s| s.secs)),
        );
    }
    change_table(scores);
}

/// M7-P5's change readings (RFC SMYSL-10 A10-11), per arm with an agent: on the C cases, the
/// answer's `change` is the causal one (G-6) and a hypothesis's grounds cite it; on the D
/// cases, the answer names a change (G-13); on both, a change id no tool returned.
fn change_table(scores: &[Score]) {
    if !scores.iter().any(|s| !s.kind.is_empty()) {
        return;
    }
    println!(
        "\narm  C runs  causal  grounds-causal  any-change   D runs  any-change   unknown-id  misfiled"
    );
    let mut arms: Vec<&str> = scores
        .iter()
        .filter(|s| !s.kind.is_empty() && s.model != "baro/1")
        .map(|s| s.arm.as_str())
        .collect();
    arms.sort_unstable();
    arms.dedup();
    for arm in arms {
        let of = |k: &str| -> Vec<&Score> {
            scores
                .iter()
                .filter(|s| s.arm == arm && s.kind == k)
                .collect()
        };
        let (c, d) = (of("C"), of("D"));
        let n = |v: &[&Score], f: fn(&Score) -> bool| v.iter().filter(|s| f(s)).count();
        println!(
            "{arm:<4} {:>6}  {:>6}  {:>13}  {:>10}   {:>6}  {:>10}   {:>10}  {:>8}",
            c.len(),
            n(&c, |s| s.change_causal),
            n(&c, |s| s.grounds_causal),
            n(&c, |s| s.change_named),
            d.len(),
            n(&d, |s| s.change_named),
            n(&c, |s| s.change_unknown) + n(&d, |s| s.change_unknown),
            c.iter().chain(&d).map(|s| s.misfiled).sum::<usize>(),
        );
    }
}

fn cmd_run(args: &[String]) {
    let data = PathBuf::from(arg(args, "--data").expect("--data DIR"));
    let cases_file = arg(args, "--cases").expect("--cases FILE");
    let arms: Vec<String> = arg(args, "--arms")
        .unwrap_or_else(|| "a,b,c,d".into())
        .split(',')
        .map(str::to_string)
        .collect();
    // (e) has no run of its own: it is (d)'s, completed (A4-2).
    let with_e = arms.iter().any(|a| a == "e");
    assert!(
        !with_e || arms.iter().any(|a| a == "d"),
        "arm e is d's run completed: list d too"
    );
    let provider = arg(args, "--provider").unwrap_or_else(|| "ollama".into());
    let model = arg(args, "--model").unwrap_or_else(|| {
        if provider == "claude" {
            "claude-haiku-5-5".into()
        } else {
            "qwen2.5:14b-instruct".into()
        }
    });
    let endpoint = arg(args, "--endpoint").unwrap_or_else(|| "http://localhost:11434".into());
    let steps: usize = arg(args, "--steps").map_or(25, |s| s.parse().expect("--steps N"));
    let ctx: usize = arg(args, "--ctx").map_or(32_768, |s| s.parse().expect("--ctx N"));
    let out = PathBuf::from(arg(args, "--out").unwrap_or_else(|| "target/ge-m7".into()));
    let digits = arg(args, "--digits").map(|s| s.parse::<usize>().expect("--digits N"));
    world::DIGITS.set(digits).expect("set once");
    std::fs::create_dir_all(out.join("transcripts")).expect("the output directory");
    let cases: Vec<String> = std::fs::read_to_string(&cases_file)
        .unwrap_or_else(|e| panic!("{cases_file}: {e}"))
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    let cases = match arg(args, "--shuffle") {
        Some(seed) => shuffled(cases, &seed),
        None => cases,
    };
    let (mut agent, model_id): (Box<dyn Agent>, String) = match provider.as_str() {
        "ollama" => {
            let mut cfg = ProviderConfig::new(ProviderId::new("ollama").expect("an id"), "ollama");
            cfg.endpoint = endpoint;
            cfg.model = model.clone();
            cfg.context_window = ctx;
            let provider = smysl::build_provider(&cfg).expect("the Ollama provider");
            (
                Box::new(ModelAgent { provider }),
                format!("model:ollama/{}", model.replace(':', "-")),
            )
        }
        // M7-P4 (A6-8): the Claude API, priced, with a cap on what it may spend.
        #[cfg(feature = "remote")]
        "claude" => {
            let effort = arg(args, "--effort").unwrap_or_else(|| "medium".into());
            let cap: f64 = arg(args, "--max-cost")
                .expect("--max-cost USD: a hosted run states what it may spend")
                .parse()
                .expect("--max-cost USD");
            let c = claude::Claude::new(&model, &effort, cap, &out)
                .unwrap_or_else(|e| panic!("the Claude provider: {e}"));
            (Box::new(c), format!("model:anthropic/{model}"))
        }
        p => panic!("--provider {p}: ollama, or claude in a build with `remote`"),
    };
    let model_id = AgentId::new(model_id).expect("a model agent id");
    let set = Settings {
        loop_: Loop {
            model: model.clone(),
            steps,
            context_window: ctx,
            max_output: 1024,
        },
        model_id,
        out: out.clone(),
    };
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out.join("runs.jsonl"))
        .expect("runs.jsonl");
    let mut scores = Vec::new();
    for case in &cases {
        for arm in arms.iter().filter(|a| *a != "e") {
            let (dir, rel) = system_dir(&data, case);
            let raw = Raw::load(&dir, &rel).unwrap_or_else(|e| panic!("{e}"));
            let (s, _, r) = run_arm(
                raw,
                arm,
                if arm == "c" {
                    None
                } else {
                    Some(agent.as_mut())
                },
                &set,
            );
            eprintln!(
                "{case} ({arm}): rank {} of {:?}, {} claims, {} fabricated, {} steps{}{}, {:.0} s, tools {:.1} ms",
                s.rank,
                s.ranking,
                s.claims,
                s.fabricated,
                s.steps,
                if s.forced { ", forced" } else { "" },
                s.protocol
                    .as_deref()
                    .map(|p| format!(", protocol failure: {p}"))
                    .unwrap_or_default(),
                s.secs,
                s.tools.iter().map(|t| t.ns).sum::<u64>() as f64 / 1e6
            );
            if !s.kind.is_empty() && arm != "c" {
                eprintln!(
                    "{case} ({arm}): {} case, change {}",
                    s.kind,
                    match (&s.change, s.change_causal, s.change_unknown) {
                        (None, ..) => "null".to_string(),
                        (Some(c), true, _) => format!("{c}, the causal one"),
                        (Some(c), _, true) => format!("{c}, not a change id"),
                        (Some(c), ..) => format!("{c}, not the causal one"),
                    }
                );
            }
            if let Some(r) = r {
                let t: Vec<serde_json::Value> = r
                    .transcript
                    .iter()
                    .map(|m| serde_json::json!({"role": m.role.as_str(), "content": m.content}))
                    .collect();
                let name = format!("{}__{arm}.json", case.replace('/', "_"));
                std::fs::write(
                    out.join("transcripts").join(name),
                    serde_json::to_string_pretty(&t).unwrap(),
                )
                .expect("a transcript");
            }
            writeln!(log, "{}", s.json()).expect("runs.jsonl");
            if arm == "d" && with_e {
                let e = completed(&s);
                eprintln!("{case} (e): rank {} of {:?}", e.rank, e.ranking);
                writeln!(log, "{}", e.json()).expect("runs.jsonl");
                scores.push(e);
            }
            scores.push(s);
        }
    }
    table(&scores);
}

/// Every tool's result over a case, for the leakage check: logs and traces over GE-I3's window
/// about the alert, and, for an M7-P5 case, the changes over the whole case (the last).
fn every_result(w: &mut World) -> Vec<String> {
    let (from, to) = (
        w.alert_s().saturating_sub(world::HALF_S),
        w.alert_s() + world::HALF_S,
    );
    let mut out = vec![w.tool_services()];
    for svc in w.services() {
        out.extend(w.tool_series(&svc).ok());
        let names: Vec<String> = w
            .series
            .keys()
            .filter(|k| k.starts_with(&format!("{svc}/")))
            .cloned()
            .collect();
        for n in names.iter().take(3) {
            out.extend(w.tool_compare(n, w.alert_s()).ok());
        }
        out.extend(w.tool_logs(&svc, from, to).ok());
        out.extend(w.tool_traces(&svc, from, to).ok());
    }
    if !w.raw.changes.is_empty() {
        out.push(w.tool_changes(0, w.raw.len_s).unwrap_or_default());
    }
    out
}

/// What A10-4 adds to §5.2 for an M7-P5 case: no tool result names a fault type, the
/// injection tool, or its namespace (whole tokens, case ignored; `chaos` anywhere in a token).
const FAULT_WORDS: &[&str] = &[
    "cpu-limit",
    "mem-limit",
    "db-port",
    "probe",
    "replicas-0",
    "stress-cpu",
    "net-delay",
    "net-loss",
    "stress-ng",
    "netem",
    "m7-trial",
];

fn fault_word(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .find(|t| {
            let l = t.to_ascii_lowercase();
            l.contains("chaos") || FAULT_WORDS.contains(&l.as_str())
        })
        .map(str::to_string)
}

/// A10-4's other checks on an M7-P5 case, and what its changes hold, printed: Chaos Mesh's
/// objects never in `k8s/`; the changes, and those on the root's own objects about the fault.
fn check_m7(dir: &Path, c: &str, w: &World) -> usize {
    let mut bad = 0;
    let snaps = dir.join(c).join("k8s");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&snaps)
        .map(|rd| rd.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    for f in &files {
        let t = k8s::text(f).unwrap_or_default().to_ascii_lowercase();
        if t.contains("chaos") {
            bad += 1;
            println!("  CHAOS IN SNAPSHOT {c}: {}", f.display());
            break;
        }
    }
    let inject_ms = w.raw.inject * 1000;
    let root: Vec<&k8s::Change> = w
        .raw
        .changes
        .iter()
        .filter(|x| x.object.ends_with(&format!("/{}", w.raw.root)))
        .filter(|x| x.at_ms + 60_000 >= inject_ms && x.at_ms <= inject_ms + 120_000)
        .collect();
    println!(
        "  {c}: {} snapshots, {} changes over {} s; on the root's own objects within a minute \
         before to two after the fault: {}",
        files.len(),
        w.raw.changes.len(),
        w.raw.len_s,
        root.iter()
            .map(|x| format!("{} {}", x.op, x.pointer))
            .collect::<Vec<_>>()
            .join("; ")
    );
    bad
}

fn cmd_check_data(args: &[String]) {
    let data = PathBuf::from(arg(args, "--data").expect("--data DIR"));
    let systems = arg(args, "--systems").unwrap_or_else(|| "RE2-OB,RE2-SS,RE2-TT".into());
    let mut leaks = 0usize;
    for system in systems.split(',') {
        let dir = data.join(system);
        let cases = case::list(&dir);
        let mut files: BTreeMap<&str, usize> = BTreeMap::new();
        for c in &cases {
            for f in [
                "inject_time.txt",
                "simple_metrics.csv",
                "logs.csv",
                "traces.csv",
            ] {
                if dir.join(c).join(f).exists() || dir.join(c).join(format!("{f}.gz")).exists() {
                    *files.entry(f).or_default() += 1;
                }
            }
        }
        println!("{system}: {} cases; files {files:?}", cases.len());
        // Tokens still holding a root's stem (`username` for `user`): not leaks by §5.2's rule,
        // listed so a missed spelling shows.
        let mut residue: BTreeMap<String, usize> = BTreeMap::new();
        for c in &cases {
            let raw = Raw::load(&dir, c).unwrap_or_else(|e| panic!("{e}"));
            let root = raw.root.clone();
            let mut w = World::new(raw);
            let spell = w.anon.spellings(&root);
            if spell.is_empty() {
                println!("  {c}: the root cause {root} has no spelling to check");
                leaks += 1;
                continue;
            }
            let st = case::stem(&root);
            let m7 = !w.raw.changes.is_empty();
            if m7 {
                leaks += check_m7(&dir, c, &w);
            }
            let results = every_result(&mut w);
            let last = results.len() - 1;
            for (i, r) in results.iter().enumerate() {
                let changes = m7 && i == last;
                let found = if changes {
                    case::leak_k8s(r, &spell)
                } else {
                    case::leak(r, &spell)
                };
                if let Some(v) = found {
                    leaks += 1;
                    println!("  LEAK {c}: `{v}` in {}", r.lines().next().unwrap_or(""));
                    break;
                }
                if m7 {
                    if let Some(v) = fault_word(r) {
                        leaks += 1;
                        println!(
                            "  FAULT WORD {c}: `{v}` in {}",
                            r.lines().next().unwrap_or("")
                        );
                        break;
                    }
                }
                for t in case::residue(r, &st) {
                    *residue.entry(t.to_string()).or_default() += 1;
                }
            }
        }
        // The spellings each system's data uses, for the record (R1-7).
        if let Some(c) = cases.first() {
            let raw = Raw::load(&dir, c).unwrap_or_else(|e| panic!("{e}"));
            let traced: std::collections::BTreeSet<String> =
                raw.spans.iter().flatten().map(|s| s.1.clone()).collect();
            let w = World::new(raw);
            let unmatched: Vec<&String> =
                traced.iter().filter(|t| w.anon.of(t).is_none()).collect();
            println!("  trace services not matched to a metric or log service: {unmatched:?}");
        }
        let mut res: Vec<(String, usize)> = residue.into_iter().collect();
        res.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        println!(
            "  residue (token: results): {:?}",
            &res[..res.len().min(25)]
        );
    }
    println!("leaks: {leaks}");
    std::process::exit(i32::from(leaks > 0));
}

/// The scored sample (§5.1): per system, each fault on each of its five services, repetition 1.
/// The pilot: two cases per system from repetition 2, the first and last fault directory.
fn cmd_sample(args: &[String]) {
    let data = PathBuf::from(arg(args, "--data").expect("--data DIR"));
    // The held-out cases of A4-1: every case of one repetition, none of it run before.
    if let Some(rep) = arg(args, "--rep") {
        let suffix = format!("/{rep}");
        let mut held = Vec::new();
        for system in ["RE2-OB", "RE2-SS", "RE2-TT"] {
            held.extend(
                case::list(&data.join(system))
                    .iter()
                    .filter(|c| c.ends_with(&suffix))
                    .map(|c| format!("{system}/{c}")),
            );
        }
        println!("# held-out: repetition {rep}, {} cases", held.len());
        for h in &held {
            println!("{h}");
        }
        return;
    }
    let mut sample = Vec::new();
    let mut pilot = Vec::new();
    for system in ["RE2-OB", "RE2-SS", "RE2-TT"] {
        let cases = case::list(&data.join(system));
        sample.extend(
            cases
                .iter()
                .filter(|c| c.ends_with("/1"))
                .map(|c| format!("{system}/{c}")),
        );
        let reps2: Vec<&String> = cases.iter().filter(|c| c.ends_with("/2")).collect();
        if let (Some(a), Some(b)) = (reps2.first(), reps2.last()) {
            pilot.push(format!("{system}/{a}"));
            pilot.push(format!("{system}/{b}"));
        }
    }
    println!("# scored sample: {} cases", sample.len());
    for s in &sample {
        println!("{s}");
    }
    println!("# pilot");
    for p in &pilot {
        println!("# {p}");
    }
}

/// One run's times, as `runs.jsonl` holds them.
#[derive(Debug, Default, Clone)]
struct Steps {
    case: String,
    arm: String,
    tools: Vec<(String, u64)>,
    model_ns: u64,
    setup_ns: u64,
    stages: BTreeMap<String, (u64, u64)>,
}

impl Steps {
    /// `None` for a run without a per-call timer (M7-P5c's, and every run before it).
    fn of(v: &serde_json::Value) -> Option<Steps> {
        let n = |x: &serde_json::Value, k: &str| x.get(k).and_then(serde_json::Value::as_u64);
        Some(Steps {
            case: v.get("case")?.as_str()?.to_string(),
            arm: v.get("arm")?.as_str()?.to_string(),
            tools: v
                .get("tools")?
                .as_array()?
                .iter()
                .filter_map(|t| Some((t.get("tool")?.as_str()?.to_string(), n(t, "ns")?)))
                .collect(),
            model_ns: n(v, "model_ns")?,
            setup_ns: n(v, "setup_ns").unwrap_or(0),
            stages: v
                .get("stages")
                .and_then(|s| s.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| {
                            Some((
                                t.get("stage")?.as_str()?.to_string(),
                                (n(t, "ops")?, n(t, "busy_ns")?),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    fn tool_ns(&self) -> u64 {
        self.tools.iter().map(|t| t.1).sum()
    }

    /// Tool time a step: the mean over the run's executed calls.
    fn per_step(&self) -> Option<f64> {
        (!self.tools.is_empty()).then(|| self.tool_ns() as f64 / self.tools.len() as f64)
    }
}

fn ms(ns: f64) -> String {
    format!("{:.3} ms", ns / 1e6)
}

fn quantile(sorted: &[u64], q: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let i = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

/// The report of `steps`: per arm, the tool calls' times, model and setup; per tool; smysl's
/// stages; and, paired by case, each arm's tool time a step against arm (a)'s (RFC SMYSL-11
/// §4.7).
fn steps_report(runs: &[Steps]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let mut arms: Vec<&str> = runs.iter().map(|r| r.arm.as_str()).collect();
    arms.sort_unstable();
    arms.dedup();
    for arm in &arms {
        let of: Vec<&Steps> = runs.iter().filter(|r| r.arm == *arm).collect();
        let mut calls: Vec<u64> = of
            .iter()
            .flat_map(|r| r.tools.iter().map(|t| t.1))
            .collect();
        calls.sort_unstable();
        let total: u64 = calls.iter().sum();
        let n = of.len() as f64;
        let _ = writeln!(
            out,
            "({arm}) {} runs, {} tool calls: {} a call (p50 {}, p90 {}, max {}); a run: tools {}, model {:.1} s, setup {}",
            of.len(),
            calls.len(),
            ms(total as f64 / calls.len().max(1) as f64),
            ms(quantile(&calls, 0.5) as f64),
            ms(quantile(&calls, 0.9) as f64),
            ms(calls.last().copied().unwrap_or(0) as f64),
            ms(total as f64 / n),
            of.iter().map(|r| r.model_ns).sum::<u64>() as f64 / n / 1e9,
            ms(of.iter().map(|r| r.setup_ns).sum::<u64>() as f64 / n),
        );
        let mut per: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
        for (t, ns) in of.iter().flat_map(|r| r.tools.iter()) {
            let e = per.entry(t.as_str()).or_default();
            e.0 += 1;
            e.1 += ns;
        }
        for (t, (c, ns)) in &per {
            let _ = writeln!(
                out,
                "    {t:<12} {c:>5} calls  {} a call",
                ms(*ns as f64 / *c as f64)
            );
        }
        let mut stages: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
        for (st, (ops, busy)) in of.iter().flat_map(|r| r.stages.iter()) {
            let e = stages.entry(st.as_str()).or_default();
            e.0 += ops;
            e.1 += busy;
        }
        for (st, (ops, busy)) in &stages {
            let _ = writeln!(
                out,
                "    smysl {st:<10} {ops:>6} ops   {} a tool call",
                ms(*busy as f64 / calls.len().max(1) as f64)
            );
        }
    }
    let base: BTreeMap<&str, f64> = runs
        .iter()
        .filter(|r| r.arm == "a")
        .filter_map(|r| Some((r.case.as_str(), r.per_step()?)))
        .collect();
    for arm in arms.iter().filter(|a| **a != "a") {
        let mut d: Vec<f64> = runs
            .iter()
            .filter(|r| r.arm == *arm)
            .filter_map(|r| Some(r.per_step()? - base.get(r.case.as_str())?))
            .collect();
        if d.is_empty() {
            continue;
        }
        d.sort_by(f64::total_cmp);
        let _ = writeln!(
            out,
            "({arm}) − (a), a step, paired over {} cases: mean {}, median {}, from {} to {}",
            d.len(),
            ms(d.iter().sum::<f64>() / d.len() as f64),
            ms(d[d.len() / 2]),
            ms(d[0]),
            ms(d[d.len() - 1]),
        );
    }
    out
}

/// `steps --runs FILE`: what the per-call timer recorded, read (RFC SMYSL-11 §4.7).
fn cmd_steps(args: &[String]) {
    let file = arg(args, "--runs").expect("--runs FILE (a runs.jsonl)");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
    let runs: Vec<Steps> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| Steps::of(&v))
        .collect();
    if runs.is_empty() {
        eprintln!("{file}: no run carries the per-call timer");
        std::process::exit(1);
    }
    print!("{}", steps_report(&runs));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("run") => cmd_run(&args[1..]),
        Some("check-data") => cmd_check_data(&args[1..]),
        Some("sample") => cmd_sample(&args[1..]),
        Some("steps") => cmd_steps(&args[1..]),
        _ => {
            eprintln!(
                "usage: ge_m7 run|check-data|sample --data DIR …, or steps --runs FILE   (see the module docs)"
            );
            std::process::exit(2);
        }
    }
    let _ = CASE_S;
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent::Scripted;
    use smysl::Message;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/ge_m7")
    }

    /// The id and a field's value on the line of `kind` (`exact`, `sketch`) after `marker`.
    fn pick(text: &str, marker: &str, kind: &str, field: &str) -> (String, String) {
        let after = &text[text.find(marker).expect("the marker")..];
        let line = after
            .lines()
            .find(|l| l.trim_start().starts_with(kind))
            .expect("the line");
        let get = |k: &str| {
            line.split_whitespace()
                .find_map(|w| w.strip_prefix(&format!("{k}=")))
                .expect("the field")
                .to_string()
        };
        (get("id"), get(field))
    }

    /// The scripted agent: services, compare the root cause's cpu at the alert, one hypothesis
    /// with a true quote (the after-window's max) and a fabricated one (its mean, invented),
    /// then the answer with both.
    fn script(root: String) -> Scripted {
        let series = format!("{root}/cpu");
        let r1 = root.clone();
        let r2 = root.clone();
        let quotes = |m: &[Message]| -> serde_json::Value {
            let last = &m.last().expect("a tool result").content;
            let (id, max) = pick(last, "after:", "exact", "max");
            serde_json::json!([
                {"id": id, "field": "max", "value": max},
                {"id": id, "field": "mean", "value": "123.456"}
            ])
        };
        Scripted {
            steps: vec![
                Box::new(|_| r#"{"tool":"services"}"#.to_string()),
                Box::new(move |_| {
                    serde_json::json!({"tool": "compare", "series": series, "at": 720}).to_string()
                }),
                Box::new(move |m| {
                    serde_json::json!({"tool": "hypothesise", "service": r1,
                        "claim": "cpu rose after the alert", "quotes": quotes(m)})
                    .to_string()
                }),
                Box::new(move |m| {
                    // The quotes are the compare result's, two messages back.
                    let q = quotes(&m[..m.len() - 2]);
                    serde_json::json!({"tool": "answer", "ranking": [r2], "quotes": q}).to_string()
                }),
            ],
            next: 0,
            schemas: Vec::new(),
        }
    }

    fn settings(out: &Path) -> Settings {
        Settings {
            loop_: Loop {
                model: "scripted".into(),
                steps: 25,
                context_window: 32_768,
                max_output: 1024,
            },
            model_id: AgentId::new("model:ollama/scripted").unwrap(),
            out: out.to_path_buf(),
        }
    }

    #[test]
    fn the_scripted_agent_scores_as_expected_in_every_arm() {
        let out = std::env::temp_dir().join(format!("ge-m7-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let set = settings(&out);
        for case in ["RE2-FX/cartservice_cpu/1", "RE2-FY/orders_cpu/1"] {
            let (dir, rel) = system_dir(&fixtures(), case);
            let root = {
                let w = World::new(Raw::load(&dir, &rel).unwrap());
                w.anon.to[&w.raw.root].clone()
            };
            for arm in ["a", "b", "c", "d"] {
                let raw = Raw::load(&dir, &rel).unwrap();
                let mut sc = script(root.clone());
                let agent: Option<&mut dyn Agent> = if arm == "c" { None } else { Some(&mut sc) };
                let (s, _, r) = run_arm(raw, arm, agent, &set);
                assert_eq!(s.rank, 1, "{case} ({arm}): the root cause first: {s:?}");
                if arm == "c" {
                    assert_eq!(s.claims, 0);
                    continue;
                }
                let r = r.unwrap();
                assert_eq!(r.protocol, None, "{case} ({arm}): {:?}", r.transcript);
                assert_eq!(
                    (s.claims, s.fabricated, s.fabricated_strict),
                    (2, 1, 1),
                    "{case} ({arm})"
                );
                assert_eq!(s.hypotheses, 1);
                if arm == "a" {
                    assert_eq!(s.tq_quotes, 0, "(a) writes nothing");
                } else {
                    assert_eq!(
                        (s.tq_quotes, s.tq_tp, s.tq_fp, s.tq_fn),
                        (2, 1, 0, 0),
                        "{case} ({arm}): TQ fails the invented quote and only it"
                    );
                    let hyp = &r.transcript[6].content;
                    assert!(hyp.contains("SMY-W606"), "{hyp}");
                }
                assert!(s.consulted >= 2 && s.cited == 1, "{s:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&out);
    }

    /// An M7-P5 case (RFC SMYSL-10 A10-3, A10-11), made from RE2-FX's with a `k8s/`: a benign
    /// change to another service, then the causal one at the injection. The agent lists the
    /// changes and answers with one: the causal one is what G-6 counts, a benign one is a change
    /// named, null is none. The schema and prompt carry `changes` and `change`.
    #[test]
    fn a_change_answer_scores_as_g6_reads_it() {
        let tmp = std::env::temp_dir().join(format!("ge-m7-change-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let case = tmp.join("TT-FX/cartservice_db-port/1");
        std::fs::create_dir_all(case.join("k8s")).unwrap();
        let src = fixtures().join("RE2-FX/cartservice_cpu/1");
        for f in [
            "inject_time.txt",
            "logs.csv",
            "simple_metrics.csv",
            "traces.csv",
        ] {
            std::fs::copy(src.join(f), case.join(f)).unwrap();
        }
        let inject: u64 = 1_705_354_560;
        let dep = |name: &str, port: &str| {
            format!(
                r#"{{"apiVersion":"apps/v1","kind":"Deployment","metadata":{{"name":"{name}",
                "namespace":"tt","uid":"u-{name}"}},"spec":{{"replicas":1,"template":{{"spec":
                {{"containers":[{{"name":"{name}","image":"x/{name}:1","env":[{{"name":"PORT",
                "value":"{port}"}}]}}]}}}}}}}}"#
            )
        };
        for (t, cart, redis) in [
            (inject - 600, "3306", "6379"),
            (inject - 300, "3306", "6380"),
            (inject, "3307", "6380"),
            (inject + 300, "3307", "6380"),
        ] {
            std::fs::write(
                case.join(format!("k8s/{t}.json")),
                format!(
                    r#"{{"kind":"List","items":[{},{}]}}"#,
                    dep("cartservice", cart),
                    dep("redis", redis)
                ),
            )
            .unwrap();
        }
        let (dir, rel) = system_dir(&tmp, "TT-FX/cartservice_db-port/1");
        let out = tmp.join("out");
        let set = settings(&out);
        let root = {
            let w = World::new(Raw::load(&dir, &rel).unwrap());
            assert_eq!(
                (w.kind(), w.raw.changes.len()),
                ("C", 2),
                "{:?}",
                w.raw.changes
            );
            assert_eq!(w.causal_changes().len(), 1);
            w.anon.to[&w.raw.root].clone()
        };
        // (the value the answer's change line holds, arm) → (named, causal)
        for (pick, arm, want) in [
            (Some("3306 -> 3307"), "b", (true, true)),
            (Some("6379 -> 6380"), "b", (true, false)),
            (None, "b", (false, false)),
            (Some("3306 -> 3307"), "a", (true, true)),
        ] {
            let r2 = root.clone();
            let mut sc = Scripted {
                steps: vec![
                    Box::new(|_| r#"{"tool":"changes","from":0,"to":3600}"#.to_string()),
                    Box::new(move |m: &[Message]| {
                        let last = &m.last().expect("a tool result").content;
                        assert!(!last.contains("cartservice"), "{last}");
                        let change = pick.map(|p| {
                            let line = last.lines().find(|l| l.contains(p)).expect("the line");
                            line.split_whitespace()
                                .find_map(|w| w.strip_prefix("id="))
                                .expect("an id")
                                .to_string()
                        });
                        // A value the change holds, misfiled as a quote, and one it does not.
                        let quotes: Vec<serde_json::Value> = change
                            .iter()
                            .flat_map(|id| {
                                [
                                    serde_json::json!({"id": id, "field": "new", "value": "3307"}),
                                    serde_json::json!({"id": id, "field": "new", "value": "9999"}),
                                ]
                            })
                            .collect();
                        serde_json::json!({"tool": "answer", "ranking": [r2],
                            "change": change, "quotes": quotes})
                        .to_string()
                    }),
                ],
                next: 0,
                schemas: Vec::new(),
            };
            let (s, _, r) = run_arm(Raw::load(&dir, &rel).unwrap(), arm, Some(&mut sc), &set);
            let r = r.unwrap();
            assert_eq!(r.protocol, None, "{:?}", r.transcript);
            assert_eq!(sc.schemas[0].as_deref(), Some(agent::schema(true).as_str()));
            assert_eq!(s.kind, "C");
            assert_eq!(
                (s.change_named, s.change_causal),
                want,
                "{pick:?} ({arm}): {s:?}"
            );
            assert!(!s.change_unknown || !s.change_named);
            assert_eq!(s.rank, 1);
            // 3307 is the causal change's new value, misfiled when quoted from it, and no
            // value of the benign one; 9999 is no value of either.
            let want_quotes = match pick {
                Some("3306 -> 3307") => (1, 1, 1),
                Some(_) => (0, 2, 2),
                None => (0, 0, 0),
            };
            assert_eq!((s.misfiled, s.claims, s.fabricated), want_quotes, "{s:?}");
        }
        // (f): the same case without the tool. `changes` is an unknown call, the schema and
        // the prompt have neither it nor `change`, and the case still scores as a C case.
        let r2 = root.clone();
        let mut sc = Scripted {
            steps: vec![
                Box::new(|_| r#"{"tool":"changes","from":0,"to":3600}"#.to_string()),
                Box::new(move |m: &[Message]| {
                    assert!(m.last().unwrap().content.starts_with("error: unknown tool"));
                    serde_json::json!({"tool": "answer", "ranking": [r2], "quotes": []}).to_string()
                }),
            ],
            next: 0,
            schemas: Vec::new(),
        };
        let (s, _, r) = run_arm(Raw::load(&dir, &rel).unwrap(), "f", Some(&mut sc), &set);
        assert_eq!(r.unwrap().protocol, None);
        assert_eq!(
            sc.schemas[0].as_deref(),
            Some(agent::schema(false).as_str())
        );
        assert_eq!(
            (s.kind.as_str(), s.change_named, s.rank),
            ("C", false, 1),
            "{s:?}"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// RFC SMYSL-11 §4.7: a time for each tool call the harness ran, and none for `answer`;
    /// (b) opens a ledger and its stages are heard, (a) appends nothing; the record carries
    /// them, `steps` reads them back and pairs (b) with (a), and skips a run without them.
    #[test]
    fn each_tool_call_is_timed_apart_from_the_model() {
        let out = std::env::temp_dir().join(format!("ge-m7-steps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let set = settings(&out);
        let case = "RE2-FX/cartservice_cpu/1";
        let (dir, rel) = system_dir(&fixtures(), case);
        let root = {
            let w = World::new(Raw::load(&dir, &rel).unwrap());
            w.anon.to[&w.raw.root].clone()
        };
        let mut lines = Vec::new();
        for arm in ["a", "b"] {
            let mut sc = script(root.clone());
            let (s, w, _) = run_arm(Raw::load(&dir, &rel).unwrap(), arm, Some(&mut sc), &set);
            assert_eq!(
                w.kept_check_agrees(),
                (arm == "b").then_some(true),
                "({arm}) AC-8: the kept check is the full one"
            );
            let names: Vec<&str> = s.tools.iter().map(|t| t.tool.as_str()).collect();
            assert_eq!(names, ["services", "compare", "hypothesise"], "({arm})");
            assert!(s.tools.iter().all(|t| t.ns > 0), "({arm}) {:?}", s.tools);
            let appended = s.stages.iter().any(|t| t.stage == "append" && t.units > 0);
            assert_eq!(appended, arm == "b", "({arm}) {:?}", s.stages);
            assert_eq!(s.setup_ns > 0, arm == "b");
            lines.push(s.json().to_string());
        }
        lines.push(r#"{"case":"x","arm":"a","secs":1.0}"#.into());
        let runs: Vec<Steps> = lines
            .iter()
            .filter_map(|l| Steps::of(&serde_json::from_str(l).unwrap()))
            .collect();
        assert_eq!(runs.len(), 2, "the run without a timer is skipped");
        assert_eq!(runs[1].tools.len(), 3);
        let text = steps_report(&runs);
        assert!(text.contains("(a) 1 runs, 3 tool calls"), "{text}");
        assert!(
            text.contains("(b) − (a), a step, paired over 1 cases"),
            "{text}"
        );
        assert!(text.contains("smysl append"), "{text}");
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_shuffle_is_a_seeded_permutation() {
        let cases: Vec<String> = (0..30).map(|i| format!("c{i}")).collect();
        let a = shuffled(cases.clone(), "1");
        assert_eq!(a, shuffled(cases.clone(), "1"));
        assert_ne!(a, shuffled(cases.clone(), "2"));
        assert_ne!(a, cases);
        let mut s = a.clone();
        s.sort();
        let mut c = cases.clone();
        c.sort();
        assert_eq!(s, c);
    }

    #[test]
    fn completion_keeps_the_answer_first_and_fills_from_baro() {
        let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let baro = v(&["s1", "s2", "s3", "s4", "s5"]);
        assert_eq!(
            complete(&v(&["s4", "s9"]), &baro),
            v(&["s4", "s9", "s1", "s2", "s3"])
        );
        assert_eq!(complete(&[], &baro), baro);
        assert_eq!(complete(&v(&["s1", "s1"]), &v(&["s2"])), v(&["s1", "s2"]));
        let d = Score {
            arm: "d".into(),
            root: "s3".into(),
            ranking: v(&["s4"]),
            baro: baro.clone(),
            rank: 0,
            claims: 2,
            fabricated: 1,
            ..Score::default()
        };
        let e = completed(&d);
        assert_eq!(
            (e.arm.as_str(), e.rank, e.claims, e.fabricated),
            ("e", 4, 2, 1)
        );
    }

    /// A script that never answers: the forced step's schema is `answer`'s alone, and its answer
    /// is scored; a forced reply that is not an answer is a budget failure.
    #[test]
    fn a_spent_budget_gets_one_forced_answer() {
        let (dir, rel) = system_dir(&fixtures(), "RE2-FX/cartservice_cpu/1");
        let root = {
            let w = World::new(Raw::load(&dir, &rel).unwrap());
            w.anon.to[&w.raw.root].clone()
        };
        let out = std::env::temp_dir().join(format!("ge-m7-forced-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let mut set = settings(&out);
        set.loop_.steps = 2;
        for good in [true, false] {
            let r2 = root.clone();
            let mut sc = Scripted {
                steps: vec![
                    Box::new(|_| r#"{"tool":"services"}"#.to_string()),
                    Box::new(|_| r#"{"tool":"metrics","service":"svc-01"}"#.to_string()),
                    Box::new(move |m: &[Message]| {
                        assert!(m.last().unwrap().content.ends_with(agent::FORCED));
                        if good {
                            serde_json::json!({"tool": "answer", "ranking": [r2], "quotes": []})
                                .to_string()
                        } else {
                            r#"{"tool":"services"}"#.to_string()
                        }
                    }),
                ],
                next: 0,
                schemas: Vec::new(),
            };
            let (s, _, r) = run_arm(Raw::load(&dir, &rel).unwrap(), "b", Some(&mut sc), &set);
            assert_eq!(sc.next, 3, "two tool calls and the forced step");
            assert_eq!(
                sc.schemas[2].as_deref(),
                Some(agent::answer_schema(false).as_str())
            );
            assert_eq!(
                sc.schemas[0].as_deref(),
                Some(agent::schema(false).as_str())
            );
            assert!(s.forced && r.unwrap().forced);
            if good {
                assert_eq!((s.rank, s.protocol.as_deref()), (1, None), "{s:?}");
            } else {
                assert_eq!(
                    (s.rank, s.protocol.as_deref()),
                    (0, Some("budget")),
                    "{s:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_rounded_quote_is_not_fabricated_and_is_not_strict() {
        let (dir, rel) = system_dir(&fixtures(), "RE2-FX/cartservice_cpu/1");
        let mut w = World::new(Raw::load(&dir, &rel).unwrap());
        let root = w.anon.to[&w.raw.root].clone();
        let text = w.tool_window(&format!("{root}/cpu"), 720, 1080).unwrap();
        let (id, mean) = pick(&text, "[720", "exact", "mean");
        let q = |v: &str| world::Quote {
            id: id.clone(),
            field: "mean".into(),
            value: v.into(),
        };
        let exact = oracle::judge(&w, &q(&mean));
        assert!(!exact.fabricated && exact.strict, "{mean}: {exact:?}");
        let x: f64 = mean.parse().unwrap();
        let rounded = format!("{x:.2}");
        if rounded != mean {
            let v = oracle::judge(&w, &q(&rounded));
            assert!(!v.fabricated && !v.strict, "{rounded}: {v:?}");
        }
        let v = oracle::judge(&w, &q(&format!("{:.2}", x + 1.0)));
        assert!(v.fabricated);
        let (sid, p99) = pick(&text, "[720", "sketch", "q[2]");
        let v = oracle::judge(
            &w,
            &world::Quote {
                id: sid,
                field: "q[2]".into(),
                value: p99,
            },
        );
        assert!(!v.fabricated && v.strict, "{v:?}");
    }

    #[test]
    fn no_tool_result_names_the_root_cause() {
        for case in ["RE2-FX/cartservice_cpu/1", "RE2-FY/orders_cpu/1"] {
            let (dir, rel) = system_dir(&fixtures(), case);
            let raw = Raw::load(&dir, &rel).unwrap();
            let root = raw.root.clone();
            let mut w = World::new(raw);
            let spell = w.anon.spellings(&root);
            assert!(!spell.is_empty());
            for r in every_result(&mut w) {
                assert_eq!(case::leak(&r, &spell), None, "{case}: {r}");
            }
            // And the raw data does name it, so the check can fail.
            assert!(w
                .raw
                .logs
                .iter()
                .any(|l| case::leak(&l.2, &spell).is_some()));
        }
    }
}

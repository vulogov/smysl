//! A run against a baseline, and a deployment's demand against a run (RFC SMYSL-11 §4.5, §4.6).
//!
//! Both read results as `smysl-bench/1` text, which the caller reads from a file: this crate
//! touches none. A result is read with smysl's own HJSON parser, of which JSON is a subset.

use smysl_core::surface::hjson::{parse_object, HObject, HValue};

use crate::{json_str, Results, SCHEMA};

/// One rate of a result, as a baseline keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub stage: String,
    pub unit: String,
    pub median: f64,
    pub cv: f64,
}

/// One workload's run, as a baseline keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptRun {
    pub workload: String,
    pub size: String,
    pub seed: u64,
    pub digest: String,
    pub rates: Vec<Kept>,
}

/// A result, as `--against` and `--estimate` read one: the fingerprint and every run's rates.
#[derive(Clone, Debug, PartialEq)]
pub struct Baseline {
    pub fingerprint: Vec<(String, String)>,
    pub runs: Vec<KeptRun>,
}

/// The fingerprint keys that name the machine and the build's kind. Two results are compared
/// only when they agree on every one (G5: rates from two machines are never compared). The rest,
/// `smysl`, `commit`, `rustc` and `features`, are what a release changes, and are reported.
pub const MACHINE: [&str; 6] = ["os", "arch", "cpu", "cores", "memory", "profile"];

impl Results {
    /// This result as a baseline keeps it.
    pub fn baseline(&self) -> Baseline {
        Baseline {
            fingerprint: self.fingerprint.clone(),
            runs: self
                .reports
                .iter()
                .map(|r| KeptRun {
                    workload: r.workload.name().to_string(),
                    size: r.size.name().to_string(),
                    seed: r.seed,
                    digest: r.digest.clone(),
                    rates: r
                        .rates
                        .iter()
                        .map(|x| Kept {
                            stage: x.stage.clone(),
                            unit: x.unit.to_string(),
                            median: x.median,
                            cv: x.cv,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

fn field<'o>(o: &'o HObject, key: &str, at: &str) -> Result<&'o HValue, String> {
    o.get(key)
        .map(|v| &v.value)
        .ok_or_else(|| format!("{at} has no `{key}`"))
}

fn text(o: &HObject, key: &str, at: &str) -> Result<String, String> {
    field(o, key, at)?
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{at}'s `{key}` is not a string"))
}

fn number(o: &HObject, key: &str, at: &str) -> Result<f64, String> {
    field(o, key, at)?
        .as_f64()
        .ok_or_else(|| format!("{at}'s `{key}` is not a number"))
}

impl Baseline {
    /// Read a result written by `smysl bench --out` or `--json`.
    pub fn read(src: &str) -> Result<Baseline, String> {
        let top = parse_object(src, 0)
            .map_err(|e| format!("not a smysl-bench/1 result: {e}"))?
            .value;
        let schema = text(&top, "schema", "the result")?;
        if schema != SCHEMA {
            return Err(format!("its schema is `{schema}`, not `{SCHEMA}`"));
        }
        let fp = field(&top, "fingerprint", "the result")?
            .as_object()
            .ok_or("its fingerprint is not an object")?;
        let mut fingerprint = Vec::new();
        for (k, v) in fp.iter() {
            let v = v
                .value
                .as_str()
                .ok_or_else(|| format!("fingerprint `{}` is not a string", k.value))?;
            fingerprint.push((k.value.clone(), v.to_string()));
        }
        let mut runs = Vec::new();
        for r in field(&top, "runs", "the result")?
            .as_array()
            .ok_or("its runs are not a list")?
        {
            let r = r.value.as_object().ok_or("a run is not an object")?;
            let workload = text(r, "workload", "a run")?;
            let at = format!("run `{workload}`");
            let mut rates = Vec::new();
            for x in field(r, "rates", &at)?
                .as_array()
                .ok_or_else(|| format!("{at}'s rates are not a list"))?
            {
                let x = x
                    .value
                    .as_object()
                    .ok_or_else(|| format!("{at}: a rate is not an object"))?;
                rates.push(Kept {
                    stage: text(x, "stage", &at)?,
                    unit: text(x, "unit", &at)?,
                    median: number(x, "median", &at)?,
                    cv: number(x, "cv", &at)?,
                });
            }
            runs.push(KeptRun {
                size: text(r, "size", &at)?,
                seed: number(r, "seed", &at)? as u64,
                digest: text(r, "digest", &at)?,
                workload,
                rates,
            });
        }
        Ok(Baseline { fingerprint, runs })
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.fingerprint
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// How a stage's rate moved from a baseline to a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub workload: String,
    pub stage: String,
    pub unit: String,
    pub before: f64,
    pub after: f64,
    /// `(after − before) / before`: negative is slower.
    pub change: f64,
    /// The fall it takes to flag: the larger of 10 % and three times the larger CV.
    pub threshold: f64,
    pub flagged: bool,
}

/// A run against a baseline (§4.5).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Comparison {
    /// The build keys that differ, as (key, baseline's, run's).
    pub build: Vec<(String, String, String)>,
    pub moved: Vec<Moved>,
    /// Workloads whose digest differs: a different workload, whose rates are not compared.
    pub changed: Vec<String>,
    /// Workloads in only one of the two.
    pub unmatched: Vec<String>,
}

/// The least fall a flag needs, whatever the spread: §4.5's 10 %.
pub const FALL: f64 = 0.10;

/// Compare `run` with `baseline` (§4.5). A stage is flagged when its median fell by more than
/// 10 % and by more than three times the larger CV of the two. Refused when the two are from
/// different machines (G5); runs are matched by workload, size and seed, and a run whose
/// digest changed is a different workload, named and not compared.
pub fn compare(baseline: &Baseline, run: &Baseline) -> Result<Comparison, String> {
    let differs: Vec<String> = MACHINE
        .iter()
        .filter(|k| baseline.get(k) != run.get(k))
        .map(|k| {
            format!(
                "{k} `{}` against `{}`",
                baseline.get(k).unwrap_or("-"),
                run.get(k).unwrap_or("-")
            )
        })
        .collect();
    if !differs.is_empty() {
        return Err(format!(
            "the baseline is from another machine or build profile, and rates from two are never \
             compared: {}",
            differs.join("; ")
        ));
    }
    let mut out = Comparison::default();
    for (k, _) in &run.fingerprint {
        if MACHINE.contains(&k.as_str()) {
            continue;
        }
        let (a, b) = (baseline.get(k).unwrap_or("-"), run.get(k).unwrap_or("-"));
        if a != b {
            out.build.push((k.clone(), a.to_string(), b.to_string()));
        }
    }
    let key = |r: &KeptRun| (r.workload.clone(), r.size.clone(), r.seed);
    for r in &run.runs {
        let name = format!("{} at {}, seed {}", r.workload, r.size, r.seed);
        let Some(b) = baseline.runs.iter().find(|b| key(b) == key(r)) else {
            out.unmatched.push(name);
            continue;
        };
        if b.digest != r.digest {
            out.changed.push(name);
            continue;
        }
        for x in &r.rates {
            let Some(y) = b.rates.iter().find(|y| y.stage == x.stage) else {
                continue;
            };
            if y.median <= 0.0 {
                continue;
            }
            let change = (x.median - y.median) / y.median;
            let threshold = FALL.max(3.0 * x.cv.max(y.cv));
            out.moved.push(Moved {
                workload: r.workload.clone(),
                stage: x.stage.clone(),
                unit: x.unit.clone(),
                before: y.median,
                after: x.median,
                change,
                threshold,
                flagged: -change > threshold,
            });
        }
    }
    for b in &baseline.runs {
        if !run.runs.iter().any(|r| key(r) == key(b)) {
            out.unmatched
                .push(format!("{} at {}, seed {}", b.workload, b.size, b.seed));
        }
    }
    Ok(out)
}

fn rate(x: f64) -> String {
    crate::per_second(x)
}

/// A fraction of one core as a percentage, to three significant digits: a stage at a
/// hundred-thousandth of a core is not `0`.
fn of_a_core(x: f64) -> String {
    let p = x * 100.0;
    if p == 0.0 {
        return "0 %".to_string();
    }
    match p {
        p if p >= 100.0 => format!("{p:.0} %"),
        p if p >= 10.0 => format!("{p:.1} %"),
        p if p >= 1.0 => format!("{p:.2} %"),
        p if p >= 0.001 => {
            let digits = (2 - p.log10().floor() as i32).max(0) as usize;
            format!("{p:.digits$} %")
        }
        p => format!("{p:.2e} %"),
    }
}

impl Comparison {
    /// The stages flagged.
    pub fn flagged(&self) -> impl Iterator<Item = &Moved> {
        self.moved.iter().filter(|m| m.flagged)
    }

    pub fn to_text(&self) -> String {
        let mut o = String::from("against the baseline:\n");
        for (k, a, b) in &self.build {
            o.push_str(&format!("  {k}: {a} -> {b}\n"));
        }
        for m in &self.moved {
            o.push_str(&format!(
                "  {:<8} {:<13} {:>12} -> {:>12} {}/s  {:+.1} %  (flags below -{:.1} %){}\n",
                m.workload,
                m.stage,
                rate(m.before),
                rate(m.after),
                m.unit,
                m.change * 100.0,
                m.threshold * 100.0,
                if m.flagged { "  FLAGGED" } else { "" }
            ));
        }
        for c in &self.changed {
            o.push_str(&format!(
                "  {c}: the workload's digest changed; not compared\n"
            ));
        }
        for u in &self.unmatched {
            o.push_str(&format!("  {u}: in only one of the two; not compared\n"));
        }
        let n = self.flagged().count();
        o.push_str(&match n {
            0 => "  no stage flagged\n".to_string(),
            n => format!("  {n} stage(s) flagged: a flag is reported, not a failure\n"),
        });
        o
    }

    pub fn to_json(&self) -> String {
        let list = |v: &[String]| v.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(", ");
        let build = self
            .build
            .iter()
            .map(|(k, a, b)| format!("{}: [{}, {}]", json_str(k), json_str(a), json_str(b)))
            .collect::<Vec<_>>()
            .join(", ");
        let moved = self
            .moved
            .iter()
            .map(|m| {
                format!(
                    "{{\"workload\": {}, \"stage\": {}, \"unit\": {}, \"before\": {:.6}, \"after\": {:.6}, \"change\": {:.6}, \"threshold\": {:.6}, \"flagged\": {}}}",
                    json_str(&m.workload),
                    json_str(&m.stage),
                    json_str(&m.unit),
                    m.before,
                    m.after,
                    m.change,
                    m.threshold,
                    m.flagged
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{{\"build\": {{{build}}}, \"moved\": [{moved}], \"changed\": [{}], \"unmatched\": [{}]}}",
            list(&self.changed),
            list(&self.unmatched)
        )
    }
}

/// One stage's demand in a deployment: units a second.
#[derive(Clone, Debug, PartialEq)]
pub struct Demand {
    pub stage: String,
    pub per_second: f64,
    /// As the description wrote it.
    pub given: String,
}

/// Read a deployment's description (§4.6): an object from stage to arrival rate, each
/// `N/s`, `N/min`, `N/h` or `N/d` in the stage's own unit, or a bare number a second.
///
/// ```hjson
/// {
///   ingest.tel: 2000/s     // log lines, spans and samples
///   ledger.step: 300/h     // an investigation's hypotheses
///   query: 30/min
/// }
/// ```
pub fn read_deployment(src: &str) -> Result<Vec<Demand>, String> {
    let top = parse_object(src, 0)
        .map_err(|e| format!("not a deployment: {e}"))?
        .value;
    let mut out = Vec::new();
    for (k, v) in top.iter() {
        let stage = k.value.clone();
        let (per_second, given) = match &v.value {
            HValue::Int(_) | HValue::Float(_) => {
                let n = v.value.as_f64().expect("a number");
                (n, format!("{n}/s"))
            }
            HValue::Str(s) => {
                let (n, per) = s.split_once('/').ok_or_else(|| {
                    format!("`{stage}: {s}` is not `N/s`, `N/min`, `N/h` or `N/d`")
                })?;
                let n: f64 = n
                    .trim()
                    .parse()
                    .map_err(|_| format!("`{stage}: {s}`: `{}` is not a number", n.trim()))?;
                let secs = match per.trim() {
                    "s" => 1.0,
                    "min" => 60.0,
                    "h" => 3_600.0,
                    "d" => 86_400.0,
                    p => {
                        return Err(format!(
                            "`{stage}: {s}`: `{p}` is not `s`, `min`, `h` or `d`"
                        ))
                    }
                };
                (n / secs, s.clone())
            }
            other => return Err(format!("`{stage}` is {}, not a rate", other.type_name())),
        };
        if !(per_second.is_finite() && per_second >= 0.0) {
            return Err(format!("`{stage}`: a rate is a number at least 0"));
        }
        out.push(Demand {
            stage,
            per_second,
            given,
        });
    }
    if out.is_empty() {
        return Err("the deployment names no stage".to_string());
    }
    Ok(out)
}

/// One stage's share of a deployment.
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub stage: String,
    pub unit: String,
    pub given: String,
    pub need: f64,
    /// The measured rate, and the workload it was measured on.
    pub measured: f64,
    pub workload: String,
    /// `need / measured`: the fraction of one core this stage keeps busy.
    pub cores: f64,
}

/// What a deployment needs (§4.6).
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub shares: Vec<Share>,
    pub cores: f64,
}

/// How much of one core `demand` needs at `measured`'s rates (§4.6): the sum over stages of
/// the needed rate over the measured one. A stage's rate is the run's where it is the
/// workload's headline, else the first run that measured it. First-order, and says so: it
/// ignores contention and caches, and assumes the workload looks like the bench's.
pub fn estimate(demand: &[Demand], measured: &Baseline) -> Result<Estimate, String> {
    let mut shares = Vec::new();
    for d in demand {
        let found = measured
            .runs
            .iter()
            .find_map(|r| {
                r.rates
                    .first()
                    .filter(|x| x.stage == d.stage)
                    .map(|x| (r, x))
            })
            .or_else(|| {
                measured
                    .runs
                    .iter()
                    .find_map(|r| r.rates.iter().find(|x| x.stage == d.stage).map(|x| (r, x)))
            });
        let Some((r, x)) = found else {
            let mut known: Vec<&str> = measured
                .runs
                .iter()
                .flat_map(|r| r.rates.iter().map(|x| x.stage.as_str()))
                .collect();
            known.sort_unstable();
            known.dedup();
            return Err(format!(
                "no run measured `{}`; these were: {}",
                d.stage,
                known.join(", ")
            ));
        };
        if x.median <= 0.0 {
            return Err(format!("`{}` was measured at no rate", d.stage));
        }
        shares.push(Share {
            stage: d.stage.clone(),
            unit: x.unit.clone(),
            given: d.given.clone(),
            need: d.per_second,
            measured: x.median,
            workload: r.workload.clone(),
            cores: d.per_second / x.median,
        });
    }
    let cores = shares.iter().map(|s| s.cores).sum();
    Ok(Estimate { shares, cores })
}

impl Estimate {
    /// The stage that needs the most.
    pub fn dominant(&self) -> Option<&Share> {
        self.shares
            .iter()
            .max_by(|a, b| a.cores.total_cmp(&b.cores))
    }

    pub fn to_text(&self) -> String {
        let mut o = String::from("estimate:\n");
        for s in &self.shares {
            o.push_str(&format!(
                "  {:<13} {:>12} ({}/s) against {} {}/s on {}: {} of a core\n",
                s.stage,
                s.given,
                rate(s.need),
                rate(s.measured),
                s.unit,
                s.workload,
                of_a_core(s.cores)
            ));
        }
        o.push_str(&format!("  total: {} of one core", of_a_core(self.cores)));
        if let Some(d) = self.dominant() {
            o.push_str(&format!(
                ", {:.0} % of it {}",
                if self.cores > 0.0 {
                    d.cores / self.cores * 100.0
                } else {
                    0.0
                },
                d.stage
            ));
        }
        o.push_str(
            "\n  first-order: contention and caches are ignored, and the workloads are taken to \
             look like the bench's\n",
        );
        o
    }

    pub fn to_json(&self) -> String {
        let shares = self
            .shares
            .iter()
            .map(|s| {
                format!(
                    "{{\"stage\": {}, \"unit\": {}, \"given\": {}, \"need\": {:.6}, \"measured\": {:.6}, \"workload\": {}, \"cores\": {:.6}}}",
                    json_str(&s.stage),
                    json_str(&s.unit),
                    json_str(&s.given),
                    s.need,
                    s.measured,
                    json_str(&s.workload),
                    s.cores
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{{\"shares\": [{shares}], \"cores\": {:.6}, \"dominant\": {}}}",
            self.cores,
            self.dominant()
                .map_or("null".to_string(), |d| json_str(&d.stage))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{run, Options, Size, Workload};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    fn machine() -> Vec<(String, String)> {
        [
            ("smysl", "1.22.0"),
            ("commit", "abc"),
            ("os", "macos"),
            ("arch", "aarch64"),
            ("cpu", "M"),
            ("cores", "8"),
            ("memory", "16.0 GiB"),
            ("profile", "release"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    fn one(stage: &str, median: f64, cv: f64) -> Baseline {
        Baseline {
            fingerprint: machine(),
            runs: vec![KeptRun {
                workload: "ledger".into(),
                size: "l".into(),
                seed: 11,
                digest: "d".into(),
                rates: vec![Kept {
                    stage: stage.into(),
                    unit: "ledger step".into(),
                    median,
                    cv,
                }],
            }],
        }
    }

    #[test]
    fn a_result_reads_back_as_its_baseline() {
        let t = Arc::new(AtomicU64::new(0));
        let mut o = Options::new(Workload::Ledger, Size::S);
        o.claims = Some(50);
        o.repeats = 2;
        let r = run(
            &o,
            Box::new(move || t.fetch_add(1_000, Ordering::SeqCst)),
            &mut |_, _| {},
        )
        .expect("runs");
        let results = Results {
            fingerprint: machine(),
            reports: vec![r],
        };
        let back = Baseline::read(&results.to_json()).expect("reads");
        let mine = results.baseline();
        assert_eq!(back.fingerprint, mine.fingerprint);
        assert_eq!(back.runs.len(), 1);
        let (a, b) = (&back.runs[0], &mine.runs[0]);
        assert_eq!(
            (&a.workload, &a.size, a.seed, &a.digest),
            (&b.workload, &b.size, b.seed, &b.digest)
        );
        assert_eq!(a.rates.len(), b.rates.len());
        for (x, y) in a.rates.iter().zip(&b.rates) {
            assert_eq!(x.stage, y.stage);
            assert!(
                (x.median - y.median).abs() <= 1e-6 * y.median.max(1.0),
                "{x:?} {y:?}"
            );
        }
        assert!(Baseline::read("{schema: \"smysl-bench/0\"}").is_err());
    }

    #[test]
    fn a_fall_is_flagged_past_ten_percent_and_three_spreads() {
        let base = one("ledger.step", 100_000.0, 0.01);
        // 12 % down, CVs 1 %: past both.
        let c = compare(&base, &one("ledger.step", 88_000.0, 0.01)).unwrap();
        assert!(c.moved[0].flagged, "{c:?}");
        // 12 % down, but a CV of 5 % sets the bar at 15 %.
        let c = compare(&base, &one("ledger.step", 88_000.0, 0.05)).unwrap();
        assert!(!c.moved[0].flagged);
        assert!((c.moved[0].threshold - 0.15).abs() < 1e-9);
        // 8 % down: under 10 %, whatever the spread.
        let c = compare(&base, &one("ledger.step", 92_000.0, 0.0)).unwrap();
        assert!(!c.moved[0].flagged);
        // Faster is never flagged.
        let c = compare(&base, &one("ledger.step", 150_000.0, 0.0)).unwrap();
        assert!(!c.moved[0].flagged && c.moved[0].change > 0.0);
        assert!(c.to_text().contains("no stage flagged"));
    }

    #[test]
    fn another_machine_is_refused_and_a_changed_workload_is_not_compared() {
        let base = one("ledger.step", 100_000.0, 0.01);
        let mut other = one("ledger.step", 100_000.0, 0.01);
        other.fingerprint[4].1 = "another cpu".into();
        let e = compare(&base, &other).unwrap_err();
        assert!(e.contains("cpu"), "{e}");

        let mut release = one("ledger.step", 50_000.0, 0.01);
        release.fingerprint[0].1 = "1.23.0".into();
        release.runs[0].digest = "e".into();
        let c = compare(&base, &release).unwrap();
        assert!(c.moved.is_empty());
        assert_eq!(c.changed, vec!["ledger at l, seed 11".to_string()]);
        assert_eq!(
            c.build[0],
            ("smysl".into(), "1.22.0".into(), "1.23.0".into())
        );
    }

    #[test]
    fn a_deployment_needs_the_sum_of_its_stages_shares() {
        let d = read_deployment("{ ledger.step: 360/h, query: 2 }").unwrap();
        assert_eq!(d[0].per_second, 0.1);
        assert_eq!(d[1].per_second, 2.0);
        let mut m = one("ledger.step", 10.0, 0.0);
        m.runs.push(KeptRun {
            workload: "query".into(),
            size: "l".into(),
            seed: 11,
            digest: "q".into(),
            rates: vec![Kept {
                stage: "query".into(),
                unit: "query".into(),
                median: 4.0,
                cv: 0.0,
            }],
        });
        let e = estimate(&d, &m).unwrap();
        assert!((e.cores - (0.01 + 0.5)).abs() < 1e-12);
        assert_eq!(e.dominant().unwrap().stage, "query");
        assert!(e.to_text().contains("first-order"));
        assert!(
            e.to_text().contains("total: 51.0 % of one core"),
            "{}",
            e.to_text()
        );
        assert_eq!(of_a_core(0.0000747), "0.00747 %");
        assert_eq!(of_a_core(0.0019), "0.190 %");
        assert_eq!(of_a_core(2.5), "250 %");

        assert!(read_deployment("{ query: 3/week }").is_err());
        assert!(read_deployment("{}").is_err());
        let e = estimate(&read_deployment("{ pack: 1/s }").unwrap(), &m).unwrap_err();
        assert!(e.contains("ledger.step") && e.contains("query"), "{e}");
    }
}

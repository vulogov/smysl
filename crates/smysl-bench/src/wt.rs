//! W-T, a telemetry incident (RFC SMYSL-11 §4.2): services calling each other, as in
//! Train-Ticket, around one injected fault.
//!
//! Six services, each a Deployment. Requests enter at `frontend` and walk a fixed call path, so
//! every trace is a tree of spans with parents. Each service logs from a few templates whose
//! variables the seed draws, is scraped once a second for a request counter and a latency gauge,
//! and is snapshotted as a Kubernetes object once a minute. Halfway through, `payment`'s image
//! changes: from then on its spans are slower and fail more often, its logs say so, and its
//! gauge climbs. That is the fault an investigation of W-T would look for.
//!
//! The records are four kinds, in fixed shares of the size: spans 40 %, log lines 40 %, metric
//! samples 16 %, and the rest change snapshots (at least one per service). Each kind is in
//! batches as a collector would send them, in the formats smysl's readers take: OTLP JSON,
//! `journalctl -o json`, Prometheus text, and `k8s/1` JSON. Everything is text, made from the
//! seed alone, so one seed is one digest on every machine (PF-7).

use std::collections::BTreeMap;

use smysl_core::Mid;
use smysl_series::{MemBackend, Substrate};
use smysl_tel::readers::{journald, k8s, otlp_traces, prom};
use smysl_tel::scrape::{self, SubstrateHistory};
use smysl_tel::snapshot::{self, Prev};
use smysl_tel::{json, logs, trace, Json, Profile};

use crate::ws::Rng;

/// The services, in call order: `frontend` calls the next, and so on down the path.
const SERVICES: [&str; 6] = [
    "frontend", "auth", "cart", "checkout", "payment", "shipping",
];
/// The service whose image changes at the fault.
const FAULTY: usize = 4;
/// Records a batch holds, at most: an export, a journal page.
const BATCH: usize = 1_000;
/// The incident's start: 2026-01-16T10:00:00Z, in milliseconds.
const T0_MS: u64 = 1_768_557_600_000;

/// The profile the snapshots are read under: Deployments, with §8.3's noise filters.
const PROFILE: &str = r#"{
  profile: "bench-deployments/1"
  scheme: k8s
  select: { apiVersion: "apps/v1", kind: "Deployment" }
  noise: [
    "/metadata/managedFields"
    "/metadata/resourceVersion"
    "/metadata/generation"
    "/status/observedGeneration"
  ]
}"#;

/// The incident, as the bytes a collector would deliver.
pub struct Wt {
    /// OTLP JSON exports of spans.
    pub traces: Vec<String>,
    /// `journalctl -o json` pages, one entry a line.
    pub logs: Vec<String>,
    /// Prometheus text scrapes: when, which service, the text.
    pub scrapes: Vec<(u64, usize, String)>,
    /// `k8s/1` snapshots: when, the Deployment as JSON.
    pub snapshots: Vec<(u64, String)>,
    pub profile: String,
    /// Records in all: spans, log lines, metric samples and snapshots.
    pub records: usize,
}

impl Wt {
    /// BLAKE3 over every byte, in a fixed order.
    pub fn digest(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        for t in &self.traces {
            h.update(t.as_bytes());
        }
        for l in &self.logs {
            h.update(l.as_bytes());
        }
        for (at, s, t) in &self.scrapes {
            h.update(&at.to_le_bytes());
            h.update(&(*s as u64).to_le_bytes());
            h.update(t.as_bytes());
        }
        for (at, t) in &self.snapshots {
            h.update(&at.to_le_bytes());
            h.update(t.as_bytes());
        }
        h.update(self.profile.as_bytes());
        *h.finalize().as_bytes()
    }

    /// Bytes in all.
    pub fn bytes(&self) -> usize {
        self.traces.iter().map(String::len).sum::<usize>()
            + self.logs.iter().map(String::len).sum::<usize>()
            + self.scrapes.iter().map(|s| s.2.len()).sum::<usize>()
            + self.snapshots.iter().map(|s| s.1.len()).sum::<usize>()
    }
}

/// Samples a scrape of one service holds: two counters and a gauge.
const PER_SCRAPE: usize = 3;

/// W-T with about `records` records, drawn from `seed`.
pub fn generate(records: usize, seed: u64) -> Wt {
    let mut rng = Rng::new(seed ^ 0x7E1E_3E7A);
    let spans = records * 40 / 100;
    let lines = records * 40 / 100;
    let scrapes = (records * 16 / 100 / PER_SCRAPE).max(SERVICES.len());
    let seconds = scrapes.div_ceil(SERVICES.len()).max(1) as u64;
    let snaps_per = (records
        .saturating_sub(spans + lines + scrapes * PER_SCRAPE)
        .div_ceil(SERVICES.len()))
    .max(1);
    let fault_s = seconds / 2;
    let at = |i: usize, n: usize| T0_MS + seconds * 1000 * i as u64 / n.max(1) as u64;
    let faulty = |ms: u64| ms >= T0_MS + fault_s * 1000;

    // Spans: traces walking the call path, as deep as the seed says.
    let mut traces = Vec::new();
    let mut by_service: Vec<Vec<String>> = vec![Vec::new(); SERVICES.len()];
    let mut batch_spans = 0;
    let mut made = 0;
    let mut trace_n = 0u64;
    while made < spans {
        let start = at(made, spans);
        let depth = 2 + rng.below(SERVICES.len() as u64 - 1) as usize;
        let trace_id = format!("{:016x}{:016x}", rng.next_u64(), trace_n);
        trace_n += 1;
        let mut parent: Option<String> = None;
        let mut t = start * 1_000_000;
        for (s, name) in SERVICES.iter().enumerate().take(depth) {
            if made == spans {
                break;
            }
            let span_id = format!("{:016x}", rng.next_u64());
            let slow = s == FAULTY && faulty(start);
            let ms = 1 + rng.below(if slow { 400 } else { 20 });
            let error = slow && rng.below(4) == 0;
            let parent_field = parent
                .as_ref()
                .map(|p| format!(r#","parentSpanId":"{p}""#))
                .unwrap_or_default();
            by_service[s].push(format!(
                r#"{{"traceId":"{trace_id}","spanId":"{span_id}"{parent_field},"name":"{} /{name}","kind":2,"startTimeUnixNano":"{t}","endTimeUnixNano":"{}","status":{{"code":{}}},"attributes":[{{"key":"http.status_code","value":{{"intValue":"{}"}}}}]}}"#,
                if s == 0 { "GET" } else { "POST" },
                t + ms * 1_000_000,
                if error { 2 } else { 1 },
                if error { 503 } else { 200 },
            ));
            parent = Some(span_id);
            t += 100_000;
            made += 1;
            batch_spans += 1;
        }
        if batch_spans >= BATCH || made == spans {
            traces.push(export(&mut by_service));
            batch_spans = 0;
        }
    }

    // Log lines: from templates, the variables drawn.
    let mut logs = Vec::new();
    let mut page = String::new();
    for i in 0..lines {
        let ms = at(i, lines);
        let s = rng.below(SERVICES.len() as u64) as usize;
        let bad = s == FAULTY && faulty(ms) && rng.below(3) == 0;
        let (priority, message) = if bad {
            (
                3,
                format!(
                    "charge {} failed: upstream timeout after {} ms",
                    rng.next_u64() % 1_000_000,
                    2000 + rng.below(3000)
                ),
            )
        } else {
            match rng.below(3) {
                0 => (
                    6,
                    format!(
                        "connection from 10.0.{}.{} closed after {} ms",
                        rng.below(8),
                        rng.below(250),
                        rng.below(90)
                    ),
                ),
                1 => (
                    6,
                    format!(
                        "GET /{}/{} 200 in {} ms",
                        SERVICES[s],
                        rng.below(10_000),
                        rng.below(40)
                    ),
                ),
                _ => (
                    5,
                    format!("cache miss for key {:08x}", rng.next_u64() as u32),
                ),
            }
        };
        page.push_str(&format!(
            r#"{{"__CURSOR":"s=b;i={i}","__REALTIME_TIMESTAMP":"{}","_HOSTNAME":"node-{}","_SYSTEMD_UNIT":"{}.service","SYSLOG_IDENTIFIER":"{}","PRIORITY":"{priority}","MESSAGE":"{message}"}}"#,
            ms * 1000 + (i % 1000) as u64,
            s % 3,
            SERVICES[s],
            SERVICES[s],
        ));
        page.push('\n');
        if (i + 1) % BATCH == 0 || i + 1 == lines {
            logs.push(std::mem::take(&mut page));
        }
    }

    // Metric samples: each service scraped once a second.
    let mut scrape_texts = Vec::new();
    let mut ok = [0u64; SERVICES.len()];
    let mut bad = [0u64; SERVICES.len()];
    'scrape: for sec in 0..seconds {
        for s in 0..SERVICES.len() {
            if scrape_texts.len() == scrapes {
                break 'scrape;
            }
            let ms = T0_MS + sec * 1000;
            let slow = s == FAULTY && faulty(ms);
            ok[s] += 50 + rng.below(50);
            if slow {
                bad[s] += 5 + rng.below(20);
            }
            let latency = if slow {
                0.2 + rng.below(300) as f64 / 1000.0
            } else {
                0.005 + rng.below(15) as f64 / 1000.0
            };
            scrape_texts.push((
                ms,
                s,
                format!(
                    "# TYPE http_requests_total counter\nhttp_requests_total{{code=\"200\"}} {}\nhttp_requests_total{{code=\"503\"}} {}\n# TYPE http_request_latency_seconds gauge\nhttp_request_latency_seconds {latency:.3}\n",
                    ok[s], bad[s]
                ),
            ));
        }
    }

    // Change snapshots: each Deployment once a minute of the incident, its image changed at the
    // fault for `payment`.
    let mut snapshots = Vec::new();
    for k in 0..snaps_per {
        let ms = T0_MS + seconds * 1000 * k as u64 / snaps_per as u64;
        for (s, name) in SERVICES.iter().enumerate() {
            let image = if s == FAULTY && faulty(ms) {
                "2.4.1"
            } else {
                "2.4.0"
            };
            let ready = if s == FAULTY && faulty(ms) { 2 } else { 3 };
            snapshots.push((
                ms,
                format!(
                    r#"{{"apiVersion":"apps/v1","kind":"Deployment","metadata":{{"name":"{name}","namespace":"shop","uid":"00000000-0000-4000-8000-00000000000{s}","resourceVersion":"{}","generation":{}}},"spec":{{"replicas":3,"template":{{"spec":{{"containers":[{{"name":"{name}","image":"registry.local/{name}:{image}"}}]}}}}}},"status":{{"replicas":3,"readyReplicas":{ready},"observedGeneration":{}}}}}"#,
                    1000 + k,
                    k + 1,
                    k + 1,
                ),
            ));
        }
    }

    let records = made + lines + scrape_texts.len() * PER_SCRAPE + snapshots.len();
    Wt {
        traces,
        logs,
        scrapes: scrape_texts,
        snapshots,
        profile: PROFILE.to_string(),
        records,
    }
}

/// One OTLP export of the spans held so far, grouped by service.
fn export(by_service: &mut [Vec<String>]) -> String {
    let mut rs = Vec::new();
    for (s, spans) in by_service.iter_mut().enumerate() {
        if spans.is_empty() {
            continue;
        }
        rs.push(format!(
            r#"{{"resource":{{"attributes":[{{"key":"service.name","value":{{"stringValue":"{}"}}}},{{"key":"service.instance.id","value":{{"stringValue":"{}-0"}}}}]}},"scopeSpans":[{{"scope":{{"name":"bench","version":"1"}},"spans":[{}]}}]}}"#,
            SERVICES[s],
            SERVICES[s],
            spans.join(",")
        ));
        spans.clear();
    }
    format!(r#"{{"resourceSpans":[{}]}}"#, rs.join(","))
}

/// What ingesting W-T produced: records read and added, for the digest of a run's work.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Ingested {
    pub spans: usize,
    pub lines: usize,
    pub samples: usize,
    pub snapshots: usize,
    /// Snapshots that changed their object: the fault's, and every first one.
    pub manifests: usize,
    /// Events and samples the substrate took.
    pub added: u64,
}

/// Ingest W-T into a fresh in-memory substrate, as `smysl tel read` does with a store on disk:
/// read each batch, record it, add it. `ingest.tel` is counted by the readers.
pub fn ingest(w: &Wt) -> Ingested {
    let mut sub = Substrate::new(MemBackend::default());
    let mut out = Ingested::default();
    for text in &w.traces {
        let spans = otlp_traces::read_json(text).expect("W-T's spans read");
        out.spans += spans.len();
        let r = trace::record(&spans, "collector", "otlp:bench").expect("W-T's spans record");
        for st in &r.streams {
            out.added += sub
                .add_events(&st.uid, &r.inst, &st.info, &st.events, &trace::tag)
                .expect("W-T's spans add")
                .added;
        }
    }
    for text in &w.logs {
        let entries = journald::read(text).expect("W-T's journal reads");
        out.lines += entries.len();
        let r = logs::record_journald(&entries, "collector", "journald:bench")
            .expect("W-T's journal records");
        for st in &r.streams {
            out.added += sub
                .add_events(&st.uid, &r.inst, &st.info, &st.events, &trace::tag)
                .expect("W-T's journal adds")
                .added;
        }
    }
    for (at, s, text) in &w.scrapes {
        let instance = format!("{}:9100", SERVICES[*s]);
        let labels = [("job", SERVICES[*s]), ("instance", instance.as_str())];
        let scrape = prom::read(text, &labels).expect("W-T's scrape reads");
        out.samples += scrape.samples.len();
        let key = scrape::instrument_key(SERVICES[*s], &instance);
        let inst = smysl_core::canonical_uid(
            &smysl_core::schemas::tel::instrument("scraper", &key).expect("an instrument"),
        );
        let r = {
            let h = SubstrateHistory {
                substrate: &sub,
                instrument: inst,
                scheme: scrape::SCHEME,
            };
            scrape::record(&scrape, *at, &key, &h).expect("W-T's scrape records")
        };
        for ss in r.series {
            out.added += sub
                .add(&ss.uid, &r.inst, &ss.info, &ss.samples)
                .expect("W-T's samples add")
                .added;
        }
    }
    let profile = Profile::parse(&w.profile).expect("W-T's profile");
    let field = snapshot::reader_field(k8s::ID, &profile, &[]);
    let mut heads: BTreeMap<String, (Json, Mid)> = BTreeMap::new();
    for (at, text) in &w.snapshots {
        let read = k8s::read(text, &profile).expect("W-T's snapshot reads");
        for obj in &read.objects {
            out.snapshots += 1;
            let prev = heads.get(&obj.alias).map(|(doc, mid)| Prev {
                doc,
                mid: *mid,
                reader: &field,
            });
            let rec = snapshot::record(obj, prev, &profile, &field, "unknown", None, *at)
                .expect("W-T's snapshot records");
            if let Some(m) = rec.manifest {
                out.manifests += 1;
                let doc = json::parse(std::str::from_utf8(&rec.part.text).unwrap_or(""))
                    .unwrap_or(Json::Null);
                heads.insert(obj.alias.clone(), (doc, m.mid()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_seed_one_incident() {
        let a = generate(2_000, 7);
        assert_eq!(a.digest(), generate(2_000, 7).digest());
        assert_ne!(a.digest(), generate(2_000, 8).digest());
        let r = a.records;
        assert!((1_900..=2_200).contains(&r), "{r} records");
    }

    #[test]
    fn every_record_is_read_and_the_fault_is_a_change() {
        let w = generate(3_000, 11);
        let i = ingest(&w);
        assert_eq!(
            i.spans + i.lines + i.samples + i.snapshots,
            w.records,
            "every record read: {i:?}"
        );
        assert!(i.added > 0);
        // Each Deployment's first snapshot, and `payment`'s image change.
        assert_eq!(i.manifests, SERVICES.len() + 1, "{i:?}");
    }
}

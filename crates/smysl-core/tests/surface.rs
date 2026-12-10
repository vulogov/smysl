//! The SM-P2 gate.
//!
//! Three properties, each of which the format leans on somewhere else:
//!
//! - `surface → CBOR → surface` is lossless modulo formatting, so `fmt` can canonicalise
//!   without touching identity;
//! - a file with one malformed record still yields every other record, plus one
//!   diagnostic with a correct span, because the ingest repair loop resends spans;
//! - the parser does not panic on anything, because its input comes from other agents.

use smysl_core::surface::{parse_surface, write_surface, WriteContext};
use smysl_core::{
    KernelType, Label, Record, SourceKind, SourceRef, Status, Thread, ThreadId, ThreadSchema,
    UnitCoreBuilder,
};

/// The worked example of §6, verbatim.
const RFC_EXAMPLE: &str = r#"@doc smysl/0.1 {
  intent: incident-brief, lang: en
  requires: ["smysl.kernel/0.1", "x.sre/1"]
  granularity: { profile: default }
  roots: [c/auth-p95-regression]
}

@evidence e/trace-jul {
  status: measured
  source: { kind: metric, ref: "grafana://board/12/panel/4", captured: 2026-07-09 }
}
~ Seven days of auth request traces, all shards, 2026-07-02..09.

@claim c/auth-p95-regression {
  status: measured, grounds: [e/trace-jul], deps: [d/p95]
}
~ p95 auth latency tripled after the 4.2 rollout.

Between 2026-07-02 and 2026-07-09, p95 on `POST /auth` rose from 180 ms to
540 ms, confined to the eu-west shard.

--
Per-shard breakdown at hourly resolution, the pool-saturation hypothesis, the
pool metrics supporting it, and the canary result that does not.

@definition d/p95 { status: derived, grounds: [e/trace-jul] }
~ The 95th percentile of request latency over a one-minute window.

@claim c/pool-saturation { status: inferred, grounds: [e/trace-jul] }
~ The eu-west connection pool is saturated.

@claim c/canary-clean { status: measured, source: { kind: metric, ref: "canary.p95" } }
~ The 4.2 canary ran the same pool configuration without the regression.

@rel c/pool-saturation --causes--> c/auth-p95-regression
@rel c/canary-clean    --rebuts--> c/pool-saturation { weight: 0.6 }

@thread t/brief { schema: brief, owner: "model:anthropic/claude-opus-5" }
~ Auth p95 tripled in eu-west; pool saturation is leading but contested.
  bottom-line → c/auth-p95-regression
  support     → c/pool-saturation
  risk        → c/canary-clean
"#;

fn label(s: &str) -> Label {
    Label::new(s).unwrap()
}

/// The §6 example is shape-invalid as printed: its central claim is `measured` with no
/// `source`, which §1.4 forbids. Everything except the test that documents that defect
/// runs against this corrected copy.
fn corpus() -> String {
    RFC_EXAMPLE.replace(
        "status: measured, grounds: [e/trace-jul], deps: [d/p95]",
        "status: measured, grounds: [e/trace-jul], deps: [d/p95]\n  source: { kind: metric, ref: \"grafana://board/12/panel/4\" }",
    )
}

/// The RFC's own worked example does not satisfy the RFC's own rule. `check` catching it
/// is the machinery working, not failing - `measured` without a source is exactly the
/// shape rule M and rule T exist to keep honest.
#[test]
fn the_rfc_section_6_example_is_itself_shape_invalid() {
    let out = parse_surface(RFC_EXAMPLE).unwrap();
    let codes: Vec<smysl_core::Code> = out.diagnostics.iter().map(|d| d.code).collect();
    assert!(
        codes.contains(&smysl_core::Code::E032),
        "expected `measured` without `source` to be caught, got {codes:?}"
    );
}

#[test]
fn the_rfc_example_parses_without_diagnostics() {
    let out = parse_surface(&corpus()).unwrap();
    assert!(
        out.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        out.diagnostics
    );
    assert_eq!(out.recovered, 0);
}

#[test]
fn the_rfc_example_yields_every_record() {
    let out = parse_surface(&corpus()).unwrap();
    let units = out.units().count();
    let rels = out
        .records
        .iter()
        .filter(|r| matches!(r, Record::Relation(_)))
        .count();
    let threads = out
        .records
        .iter()
        .filter(|r| matches!(r, Record::Thread(_)))
        .count();
    assert_eq!((units, rels, threads), (5, 2, 1));
}

#[test]
fn labels_resolve_to_uids() {
    let out = parse_surface(&corpus()).unwrap();
    for l in [
        "e/trace-jul",
        "c/auth-p95-regression",
        "d/p95",
        "c/pool-saturation",
        "c/canary-clean",
    ] {
        assert!(out.uid_of(&label(l)).is_some(), "`{l}` did not resolve");
    }
    assert_eq!(out.labels.len(), 5);
}

/// A unit's uid depends on the uids of everything it points at, so resolution has to run
/// in dependency order rather than document order. `c/auth-p95-regression` grounds on
/// `e/trace-jul` and depends on `d/p95`, which is declared *after* it.
#[test]
fn forward_references_resolve() {
    let out = parse_surface(&corpus()).unwrap();
    let claim = out.uid_of(&label("c/auth-p95-regression")).unwrap();
    let dep = out.uid_of(&label("d/p95")).unwrap();
    let core = out
        .units()
        .find(|u| smysl_core::canonical_uid(u) == claim)
        .unwrap();
    assert!(core.deps.contains(&dep), "the forward dep did not resolve");
}

#[test]
fn the_header_fields_land_where_they_belong() {
    let out = parse_surface(&corpus()).unwrap();
    let uid = out.uid_of(&label("e/trace-jul")).unwrap();
    let e = out
        .units()
        .find(|u| smysl_core::canonical_uid(u) == uid)
        .unwrap();
    assert_eq!(e.status, Status::Measured);
    let s = e.source.as_ref().unwrap();
    assert_eq!(s.reference, "grafana://board/12/panel/4");
    assert_eq!(s.captured.unwrap().to_string(), "2026-07-09");
}

#[test]
fn body_and_detail_are_split_at_the_separator() {
    let out = parse_surface(&corpus()).unwrap();
    let uid = out.uid_of(&label("c/auth-p95-regression")).unwrap();
    let c = out
        .units()
        .find(|u| smysl_core::canonical_uid(u) == uid)
        .unwrap();
    assert!(c.body.as_ref().unwrap().starts_with("Between 2026-07-02"));
    assert!(c.body.as_ref().unwrap().ends_with("eu-west shard."));
    assert!(c
        .detail
        .as_ref()
        .unwrap()
        .starts_with("Per-shard breakdown"));
}

#[test]
fn the_doc_header_becomes_a_view() {
    let out = parse_surface(&corpus()).unwrap();
    let v = out.view.as_ref().unwrap();
    assert_eq!(v.intent, "incident-brief");
    assert_eq!(v.lang.as_str(), "en");
    assert_eq!(v.requires.len(), 2);
    assert_eq!(v.roots.len(), 1);
    assert_eq!(v.granularity.profile, "default");
}

#[test]
fn relations_and_threads_resolve_their_references() {
    let out = parse_surface(&corpus()).unwrap();
    let canary = out.uid_of(&label("c/canary-clean")).unwrap();
    let pool = out.uid_of(&label("c/pool-saturation")).unwrap();

    let rebuts = out
        .records
        .iter()
        .find_map(|r| match r {
            Record::Relation(rel) if rel.kind == smysl_core::RelKind::Rebuts => Some(rel),
            _ => None,
        })
        .unwrap();
    assert_eq!(rebuts.from, canary);
    assert_eq!(rebuts.to, pool);
    assert_eq!(rebuts.weight, Some(614.0 / 1024.0));

    let thread = out
        .records
        .iter()
        .find_map(|r| match r {
            Record::Thread(t) => Some(t),
            _ => None,
        })
        .unwrap();
    assert_eq!(thread.steps.len(), 3);
    assert_eq!(thread.owner.as_str(), "model:anthropic/claude-opus-5");
}

/// The SM-P2 gate: surface -> records -> surface -> records is a fixed point.
#[test]
fn the_round_trip_is_lossless_modulo_formatting() {
    let first = parse_surface(&corpus()).unwrap();
    let ctx = WriteContext::from_labels(&first.labels).with_salience(first.salience.clone());
    let text = write_surface(first.view.as_ref(), &first.records, &ctx);

    let second = parse_surface(&text).unwrap();
    assert!(
        second.diagnostics.is_empty(),
        "re-parsing canonical output produced diagnostics: {:?}",
        second.diagnostics
    );
    assert_eq!(second.records, first.records);
    assert_eq!(second.labels, first.labels);
    assert_eq!(
        second.view.as_ref().map(|v| &v.roots),
        first.view.as_ref().map(|v| &v.roots)
    );
}

/// `fmt` must be idempotent, or `fmt --check` would never settle.
#[test]
fn formatting_is_idempotent() {
    let a = parse_surface(&corpus()).unwrap();
    let once = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&once).unwrap();
    let twice = write_surface(
        b.view.as_ref(),
        &b.records,
        &WriteContext::from_labels(&b.labels),
    );
    assert_eq!(once, twice);
}

/// Reformatting must never change a uid: hashes are computed over CBOR only (§6).
#[test]
fn reformatting_does_not_change_identity() {
    let a = parse_surface(&corpus()).unwrap();
    let text = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&text).unwrap();
    assert_eq!(a.labels, b.labels, "a label bound to a different uid");
}

/// Records also survive the CBOR leg, which is what `surface → CBOR → surface` means.
#[test]
fn records_survive_the_cbor_leg() {
    let out = parse_surface(&corpus()).unwrap();
    let bytes = smysl_core::to_cbor_seq(&out.records);
    let (back, off) = smysl_core::from_cbor_seq(&bytes).unwrap();
    assert_eq!(off, bytes.len());
    assert_eq!(back, out.records);
}

/// The recovery property: one malformed record costs one record, not the file.
#[test]
fn a_malformed_record_does_not_cost_the_others() {
    let src = "@claim c/a { status: speculative }\n~ first\n\n\
               @claim c/b { status: nonsense }\n~ second\n\n\
               @claim c/c { status: speculative }\n~ third\n";
    let out = parse_surface(src).unwrap();
    assert_eq!(out.units().count(), 2, "the good records must survive");
    assert_eq!(out.recovered, 1);
    assert_eq!(out.diagnostics.len(), 1);
    assert!(out.uid_of(&label("c/a")).is_some());
    assert!(out.uid_of(&label("c/c")).is_some());
    assert!(out.uid_of(&label("c/b")).is_none());
}

#[test]
fn a_diagnostic_carries_a_span_that_points_at_the_defect() {
    let src = "@claim c/a { status: speculative }\n~ first\n\n@claim c/b { status: nonsense }\n~ second\n";
    let out = parse_surface(src).unwrap();
    let d = &out.diagnostics[0];
    let span = d.span().expect("a parse diagnostic must carry a span");
    let text = span.slice(src).unwrap();
    assert!(
        text.contains("nonsense"),
        "the span points at `{text}`, not at the defect"
    );
}

#[test]
fn a_missing_gist_is_reported_against_the_header() {
    let src = "@claim c/a { status: speculative }\n\nbody without a gist\n";
    let out = parse_surface(src).unwrap();
    assert_eq!(out.units().count(), 0);
    assert_eq!(out.diagnostics[0].code, smysl_core::Code::E021);
}

#[test]
fn an_unresolvable_reference_is_reported_and_dropped() {
    let src = "@claim c/a { status: inferred, grounds: [e/missing] }\n~ a claim\n";
    let out = parse_surface(src).unwrap();
    assert!(out
        .diagnostics
        .iter()
        .any(|d| d.code == smysl_core::Code::E060));
    // `inferred` with no surviving grounds is E031, so the unit is not produced.
    assert_eq!(out.units().count(), 0);
}

#[test]
fn a_reference_cycle_is_reported_rather_than_hanging() {
    let src = "@claim c/a { status: speculative, deps: [c/b] }\n~ a\n\n\
               @claim c/b { status: speculative, deps: [c/a] }\n~ b\n";
    let out = parse_surface(src).unwrap();
    assert!(out
        .diagnostics
        .iter()
        .any(|d| d.code == smysl_core::Code::E061));
}

#[test]
fn an_unsupported_format_version_is_the_one_hard_error() {
    assert!(parse_surface("@doc smysl/9.9 {}\n").is_err());
    assert!(parse_surface("@doc smysl/0.1 {}\n").is_ok());
}

#[test]
fn an_unsupported_kernel_major_is_refused_not_degraded() {
    let src = "@doc smysl/0.1 { requires: [\"smysl.kernel/9\"] }\n";
    assert!(
        parse_surface(src).is_err(),
        "a consumer MUST NOT silently degrade"
    );
}

#[test]
fn unknown_header_keys_are_preserved_into_payload() {
    let src =
        "@claim c/a { status: speculative, sre_severity: 2, owner_team: platform }\n~ a claim\n";
    let out = parse_surface(src).unwrap();
    let u = out.units().next().unwrap();
    let payload = u.payload.as_ref().expect("unknown keys must reach payload");
    let o = smysl_core::surface::payload_to_object(payload).unwrap();
    assert_eq!(o.get("sre_severity").unwrap().value.as_int(), Some(2));
    assert_eq!(
        o.get("owner_team").unwrap().value.as_str(),
        Some("platform")
    );
}

#[test]
fn unknown_header_keys_survive_a_full_round_trip() {
    let src = "@claim c/a { status: speculative, sre_severity: 2 }\n~ a claim\n";
    let a = parse_surface(src).unwrap();
    let text = write_surface(None, &a.records, &WriteContext::from_labels(&a.labels));
    let b = parse_surface(&text).unwrap();
    assert_eq!(a.records, b.records, "rule X violated on re-emission");
}

#[test]
fn both_arrow_spellings_are_accepted_and_one_is_emitted() {
    let src = "@claim c/a { status: speculative }\n~ a\n\n\
               @thread t/x { schema: brief, owner: \"human:v\" }\n~ g\n  bottom-line -> c/a\n";
    let out = parse_surface(src).unwrap();
    let text = write_surface(None, &out.records, &WriteContext::from_labels(&out.labels));
    assert!(text.contains('\u{2192}'));
    assert!(!text.contains("->"));
}

/// A1: no panics on untrusted input. Every prefix of a valid document, plus a set of
/// deliberately broken ones, must parse or diagnose - never panic.
#[test]
fn the_parser_does_not_panic_on_truncated_input() {
    let src = corpus();
    for i in 0..src.len() {
        if !src.is_char_boundary(i) {
            continue;
        }
        let _ = parse_surface(&src[..i]);
    }
}

#[test]
fn the_parser_does_not_panic_on_adversarial_input() {
    let cases = [
        "",
        "\n\n\n",
        "@",
        "@claim",
        "@claim {",
        "@claim c/a {",
        "@claim c/a { status:",
        "~",
        "~~~",
        "--",
        "@rel",
        "@rel a",
        "@rel a --",
        "@rel a --causes-->",
        "@thread",
        "@thread t/x",
        "@thread t/x {}",
        "@doc",
        "  -> ",
        "@claim c/a {}\n~ g\n  \u{2192}\n",
        "@claim c/a { deps: [] }\n~ g\n",
        "@claim c/a { deps: notanarray }\n~ g\n",
        "@claim \u{4f60}\u{597d} {}\n~ g\n",
        "@claim c/a {}\n~ \u{4f60}\u{597d}\n",
    ];
    for c in cases {
        let _ = parse_surface(c);
    }
}

#[test]
fn an_empty_document_is_an_empty_outcome() {
    let out = parse_surface("").unwrap();
    assert!(out.records.is_empty());
    assert!(out.view.is_none());
    assert!(out.diagnostics.is_empty());
}

#[test]
fn a_gist_only_unit_is_the_minimum_valid_record() {
    let out = parse_surface("@prose p/a {}\n~ just a gist\n").unwrap();
    assert_eq!(out.units().count(), 1);
    let u = out.units().next().unwrap();
    assert!(u.is_gist_only());
    assert_eq!(
        u.status,
        Status::Speculative,
        "status defaults to speculative"
    );
}

#[test]
fn an_at_sign_in_prose_does_not_truncate_a_record() {
    let src = "@claim c/a { status: speculative }\n~ a claim\n\nAsk @vladimir about this.\nAnd @claimant too.\n";
    let out = parse_surface(src).unwrap();
    assert_eq!(out.units().count(), 1);
    let body = out.units().next().unwrap().body.as_ref().unwrap();
    assert!(body.contains("@vladimir"));
    assert!(body.contains("@claimant"));
}

#[test]
fn salience_round_trips_outside_the_core() {
    let src = "@claim c/a { status: speculative, salience: 0.75 }\n~ a claim\n";
    let a = parse_surface(src).unwrap();
    let uid = a.uid_of(&label("c/a")).unwrap();
    assert_eq!(a.salience.get(&uid), Some(&0.75));
    assert!(
        a.units().next().unwrap().payload.is_none(),
        "salience is not identity, so it must not reach payload"
    );

    let ctx = WriteContext::from_labels(&a.labels).with_salience(a.salience.clone());
    let text = write_surface(None, &a.records, &ctx);
    let b = parse_surface(&text).unwrap();
    assert_eq!(b.salience.get(&uid), Some(&0.75));
}

// ---------------------------------------------------------------------------
// Deterministic mutation harness
// ---------------------------------------------------------------------------

/// A tiny xorshift, so the mutation sweep is reproducible. Rule D forbids RNG in library
/// code; a test may use one as long as it is seeded and therefore deterministic.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Guarantee A1, exercised without cargo-fuzz so it runs in ordinary CI.
///
/// The corpus is mutated a few thousand ways - bytes deleted, duplicated, replaced with
/// syntactically loaded characters - and every result must parse or diagnose. A panic
/// here is a crash in a component whose input comes from other agents.
#[test]
fn mutated_documents_never_panic() {
    let base = corpus();
    let interesting = [
        b'{', b'}', b'[', b']', b'"', b'~', b'@', b'-', b'>', b':', b',', b'\n', b'\\', 0, 0xFF,
    ];
    let mut rng = Rng(0x5D_EE_CE_66_D1_25_u64 | 1);

    for _ in 0..3_000 {
        let mut bytes = base.clone().into_bytes();
        let edits = 1 + rng.below(4);
        for _ in 0..edits {
            if bytes.is_empty() {
                break;
            }
            let at = rng.below(bytes.len());
            match rng.below(3) {
                0 => {
                    bytes[at] = interesting[rng.below(interesting.len())];
                }
                1 => {
                    bytes.remove(at);
                }
                _ => {
                    let b = bytes[at];
                    bytes.insert(at, b);
                }
            }
        }
        // Only well-formed UTF-8 reaches the parser; the byte layer is the codec's job.
        if let Ok(src) = String::from_utf8(bytes) {
            let _ = parse_surface(&src);
        }
    }
}

/// Anything the parser accepts must survive emission and re-parsing. This is the property
/// the `surface` fuzz target asserts, checked here over mutations that stay valid.
#[test]
fn every_accepted_mutation_round_trips() {
    let base = corpus();
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    let mut checked = 0usize;

    for _ in 0..2_000 {
        let mut bytes = base.clone().into_bytes();
        let at = rng.below(bytes.len());
        bytes.remove(at);
        let Ok(src) = String::from_utf8(bytes) else {
            continue;
        };
        let Ok(a) = parse_surface(&src) else { continue };
        if a.has_errors() {
            continue;
        }
        let ctx = WriteContext::from_labels(&a.labels).with_salience(a.salience.clone());
        let text = write_surface(a.view.as_ref(), &a.records, &ctx);
        let b = parse_surface(&text).expect("canonical output must re-parse");
        assert_eq!(b.records, a.records, "round trip changed the records");
        checked += 1;
    }
    assert!(
        checked > 0,
        "no mutation stayed valid, so nothing was checked"
    );
}

/// A thread step's target may be a canonical uid, not only a label.
///
/// The note separator in `role -> target: note` is a colon, and a canonical uid contains
/// one — so splitting on the first colon tore `b3:xxxx` into the reference `b3` plus a
/// note, and `SMY-E001: malformed reference `b3`` was the only way a step could ever name
/// a uid. That mattered beyond the syntax: `write_surface` falls back to the canonical uid
/// for any target with no label bound, which is exactly what `merge` produces for a unit
/// none of its inputs named — so the writer emitted documents its own parser rejected.
#[test]
fn a_thread_step_may_target_a_canonical_uid() {
    let uid = "b3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let src = format!(
        "@claim c/a {{ status: speculative }}\n~ a\n\n\
         @thread t/x {{ schema: brief, owner: \"human:v\" }}\n~ g\n  bottom-line -> {uid}\n"
    );
    let out = parse_surface(&src).unwrap();
    assert!(
        !out.has_errors(),
        "canonical uid rejected in a thread step: {:?}",
        out.diagnostics
    );
}

/// The colon that *is* a note separator still separates, whichever form the target takes.
#[test]
fn a_step_note_survives_both_target_forms() {
    let uid = "b3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    for target in [uid, "c/a"] {
        let src = format!(
            "@claim c/a {{ status: speculative }}\n~ a\n\n\
             @thread t/x {{ schema: brief, owner: \"human:v\" }}\n~ g\n  \
             bottom-line -> {target}: the headline\n"
        );
        let out = parse_surface(&src).unwrap();
        assert!(!out.has_errors(), "{target}: {:?}", out.diagnostics);
        let text = write_surface(None, &out.records, &WriteContext::from_labels(&out.labels));
        assert!(
            text.contains("the headline"),
            "note lost for {target}: {text}"
        );
    }
}

/// Whatever `write_surface` emits, `parse_surface` must accept — including for a store
/// whose steps point at units nobody labelled.
#[test]
fn an_unlabelled_step_target_round_trips_through_surface() {
    let uid = "b3:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let src = format!(
        "@claim c/a {{ status: speculative }}\n~ a\n\n\
         @thread t/x {{ schema: brief, owner: \"human:v\" }}\n~ g\n  bottom-line -> {uid}\n"
    );
    let a = parse_surface(&src).unwrap();
    // Without this the test passes vacuously: a setup that failed to parse leaves no
    // thread to emit, so the round-trip below has nothing to get wrong.
    assert!(!a.has_errors(), "setup did not parse: {:?}", a.diagnostics);
    assert!(
        a.records.iter().any(|r| matches!(r, Record::Thread(_))),
        "setup produced no thread record"
    );
    // Emit with an *empty* label map, forcing the canonical-uid fallback on every target.
    let text = write_surface(
        None,
        &a.records,
        &WriteContext::from_labels(&Default::default()),
    );
    let b = parse_surface(&text).unwrap();
    assert!(
        !b.has_errors(),
        "writer emitted what the parser rejects: {text}\n{:?}",
        b.diagnostics
    );
    // Label bindings are excluded deliberately. This emission uses an *empty* label map to
    // force the canonical-uid fallback on every step target, which also strips the unit's
    // own label - so the re-parse has no binding to produce. What is under test is whether
    // a uid-shaped step target survives, not whether labels do; `labels_survive_a_store_
    // round_trip` covers that.
    let semantic = |o: &smysl_core::surface::ParseOutcome| -> Vec<Record> {
        o.records
            .iter()
            .filter(|r| !matches!(r, Record::LabelBinding(_)))
            .cloned()
            .collect()
    };
    assert_eq!(semantic(&a), semantic(&b));
}

// ── Comments (0.2.0) ────────────────────────────────────────────────────────
//
// HJSON headers already accepted `#` and `//` *inside* a record, so rejecting them
// between records made the surface contradict itself. A format whose selling point is
// human review has to let a reviewer annotate what they are reviewing.

/// The case the feature exists for: a note above the record it is about.
#[test]
fn a_comment_between_records_is_not_stray_text() {
    for marker in ["#", "//"] {
        let src = format!(
            "{marker} a note for the reviewer\n\
             @claim c/a {{ status: speculative }}\n~ A claim.\n"
        );
        let out = parse_surface(&src).unwrap();
        assert!(!out.has_errors(), "{marker}: {:?}", out.diagnostics);
        // One unit plus its label binding: a labelled unit now yields two records, because
        // a label has to reach the wire as its own record to stay outside identity.
        assert_eq!(out.units().count(), 1, "{marker}");
        assert_eq!(out.comments, 1, "{marker}: not counted");
    }
}

/// **The bug the first attempt at this shipped.** A body runs from the gist to the next
/// record, so a comment between two records falls inside that range. Keeping it made the
/// comment become the previous unit's body - content invented out of a note, with a
/// granularity warning fired about it.
#[test]
fn a_comment_after_a_gist_does_not_become_the_body() {
    let src = "@claim c/a { status: speculative }\n~ A claim.\n\n\
               // TODO: get the dashboard link\n\
               @claim c/b { status: speculative }\n~ Another claim.\n";
    let out = parse_surface(src).unwrap();
    assert!(!out.has_errors(), "{:?}", out.diagnostics);
    let bodies: Vec<_> = out.units().filter_map(|u| u.body.as_deref()).collect();
    assert!(
        bodies.is_empty(),
        "a comment was absorbed as a body: {bodies:?}"
    );
    assert_eq!(out.comments, 1);
}

/// A comment is a comment wherever it sits, including inside a body. That costs a body
/// the ability to open a line with `#`, and the alternative was worse: a line whose
/// meaning depended on how far it happened to be from the next record.
#[test]
fn a_comment_inside_a_body_is_still_a_comment() {
    let src = "@claim c/a { status: speculative }\n~ A claim.\n\n\
               First paragraph.\n# not a heading, a comment\nSecond paragraph.\n";
    let out = parse_surface(src).unwrap();
    assert!(!out.has_errors(), "{:?}", out.diagnostics);
    let body = out.units().next().unwrap().body.as_deref().unwrap();
    assert!(!body.contains("comment"), "comment kept in body: {body:?}");
    assert!(body.contains("First paragraph."));
    assert!(body.contains("Second paragraph."));
    assert_eq!(out.comments, 1);
}

/// Only at column 0. An indented `#` is inside prose a reader wrote on purpose.
#[test]
fn an_indented_hash_is_not_a_comment() {
    let src = "@claim c/a { status: speculative }\n~ A claim.\n\n\
               A paragraph.\n  # indented, so prose\n";
    let out = parse_surface(src).unwrap();
    let body = out.units().next().unwrap().body.as_deref().unwrap();
    assert!(body.contains("# indented"), "body was {body:?}");
    assert_eq!(out.comments, 0);
}

/// A document of nothing but comments is empty, not malformed.
#[test]
fn a_file_of_only_comments_parses_to_nothing() {
    let out = parse_surface("# just a note\n// and another\n").unwrap();
    assert!(!out.has_errors(), "{:?}", out.diagnostics);
    assert!(out.records.is_empty());
    assert_eq!(out.comments, 2);
}

/// Canonical form cannot carry a comment, so a re-emission must still round trip - the
/// property `fmt` asserts before it writes anything.
#[test]
fn a_commented_document_still_round_trips() {
    let src = "# a note\n@claim c/a { status: speculative }\n~ A claim.\n";
    let a = parse_surface(src).unwrap();
    let text = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&text).unwrap();
    assert_eq!(a.records, b.records);
    assert_eq!(b.comments, 0, "canonical form should carry no comments");
}

// ── Label bindings (0.2.0) ──────────────────────────────────────────────────

/// **The gap this closes.** Before `Record::LabelBinding`, labels survived a parse and not
/// a store round trip: a document that had been through `merge` came back with every
/// reference spelled as a canonical uid. It re-checked clean and no reader could follow it.
#[test]
fn labels_survive_a_cbor_round_trip() {
    use smysl_core::{from_cbor_seq, to_cbor_seq};

    let out = parse_surface(&corpus()).unwrap();
    let bytes = to_cbor_seq(&out.records);
    let (back, _) = from_cbor_seq(&bytes).unwrap();

    let bound: std::collections::BTreeMap<_, _> = back
        .iter()
        .filter_map(|r| match r {
            Record::LabelBinding(b) => Some((b.label.clone(), b.uid)),
            _ => None,
        })
        .collect();

    assert_eq!(
        bound, out.labels,
        "labels did not survive the wire; every reference would come back as a bare uid"
    );
    assert!(!bound.is_empty(), "the corpus binds labels");
}

/// A label is not identity: binding one cannot move the unit it names.
#[test]
fn a_binding_does_not_change_the_uid_it_names() {
    let out = parse_surface(&corpus()).unwrap();
    let uid = out.uid_of(&label("e/trace-jul")).unwrap();
    let core = out
        .units()
        .find(|u| smysl_core::canonical_uid(u) == uid)
        .unwrap();
    // Recomputing from the core alone must agree: nothing about the label is hashed.
    assert_eq!(smysl_core::canonical_uid(core), uid);
}

/// Re-emitting a document must not multiply its bindings.
#[test]
fn bindings_are_not_duplicated_by_a_round_trip() {
    let a = parse_surface(&corpus()).unwrap();
    let text = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&text).unwrap();
    let count = |o: &smysl_core::surface::ParseOutcome| {
        o.records
            .iter()
            .filter(|r| matches!(r, Record::LabelBinding(_)))
            .count()
    };
    assert_eq!(count(&a), count(&b));
    assert_eq!(a.labels, b.labels);
}

// ── Forward compatibility (0.2.0) ───────────────────────────────────────────

/// A unit whose type a later version added must decode, not fail the record.
///
/// Before this, an unrecognised type produced `SMY-E004: malformed envelope` — corruption,
/// not degradation — while an unknown *record* type and an unknown *extension* type both
/// degraded correctly. One kernel type added in a later 0.x made every store carrying it
/// unreadable to an earlier build.
#[test]
fn an_unknown_kernel_type_decodes_and_re_encodes_unchanged() {
    use smysl_core::{from_cbor, to_cbor, SchemaId};

    let core = smysl_core::UnitCoreBuilder::new(
        SchemaId::parse_forward("postmortem").expect("a bare identifier must degrade"),
        "a gist",
        Status::Speculative,
    )
    .build()
    .expect("an unknown type is still a valid unit");

    let bytes = to_cbor(&Record::Unit(core.clone()));
    let (back, n) = from_cbor(&bytes).expect("must decode, not fail the record");
    assert_eq!(n, bytes.len());
    assert_eq!(back.as_unit(), Some(&core), "the type did not survive");
    // Re-encoding must be byte-identical, or identity would move under a reader that
    // happens not to know the type.
    assert_eq!(to_cbor(&back), bytes);
}

/// Surface parsing and decoding need *opposite* behaviour here, and this pins the split.
/// On the wire an unrecognised type is forward compatibility; `parse` still refuses the
/// shapes that are malformed rather than merely unfamiliar.
#[test]
fn parse_forward_admits_bare_identifiers_and_nothing_else() {
    use smysl_core::SchemaId;

    // Degrades: a well-formed bare identifier.
    for s in ["postmortem", "post-mortem", "sev2"] {
        assert!(
            matches!(SchemaId::parse_forward(s), Ok(SchemaId::UnknownKernel(_))),
            "`{s}` should degrade"
        );
        assert!(SchemaId::parse(s).is_err(), "`{s}` must still fail `parse`");
    }
    // Known types are unaffected by either.
    assert!(matches!(
        SchemaId::parse_forward("claim"),
        Ok(SchemaId::Kernel(_))
    ));
    // Malformed, not unfamiliar: still refused by both.
    for s in ["", "Postmortem", "post!mortem", "x.sre", "a/b/c"] {
        assert!(
            SchemaId::parse_forward(s).is_err(),
            "`{s}` is malformed and must still fail"
        );
    }
}

/// The writer must not emit what the parser rejects. `write_surface` emits the exact type
/// string it decoded — it has to, since the type is hashed — so the lexer has to accept it.
#[test]
fn an_unknown_type_survives_a_surface_round_trip() {
    let src = "@postmortem p/a { status: speculative }\n~ a gist\n";
    let a = parse_surface(src).unwrap();
    assert!(!a.has_errors(), "{:?}", a.diagnostics);
    assert_eq!(a.units().count(), 1);

    let text = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&text).unwrap();
    assert!(
        !b.has_errors(),
        "writer emitted what the parser rejects: {text}\n{:?}",
        b.diagnostics
    );
    assert_eq!(a.records, b.records);
}

// ── Nesting bounds (0.3.0) ──────────────────────────────────────────────────
//
// Both parsers walked containers recursively with no depth bound, so deeply nested input
// overflowed the stack and **aborted the process**: measured at ~5 000 levels for the
// surface parser and ~20 000 for the CBOR reader, the latter reached through an unknown key
// — which is to say through rule X, the forward-compatibility mechanism.
//
// An abort is worse than a panic. It cannot be caught, so an embedder cannot contain it, and
// rule A1 promises no panics on untrusted input. A `.smy` file and a CBOR store are both
// untrusted by definition: they are what another agent hands you.
//
// The depths below deliberately exceed the *old* crash thresholds. A test at the limit would
// pass against the unfixed code.

/// Refuses, rather than aborting, at a depth that used to kill the process.
#[test]
fn a_deeply_nested_header_is_refused_not_fatal() {
    for depth in [200usize, 10_000] {
        let src = format!(
            "@claim c/a {{ status: speculative, x/n: {}{} }}\n~ a gist.\n",
            "[".repeat(depth),
            "]".repeat(depth)
        );
        let out = parse_surface(&src).expect("a refusal is a diagnostic, not a hard error");
        assert!(
            out.has_errors(),
            "nesting {depth} was accepted; the bound is not holding"
        );
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.message.contains("nesting")),
            "refused for the wrong reason at {depth}: {:?}",
            out.diagnostics
        );
    }
}

/// The CBOR side, reached the way the crash was: an unknown key, preserved under rule X.
#[test]
fn deeply_nested_cbor_under_an_unknown_key_is_refused_not_fatal() {
    fn nested(depth: usize) -> Vec<u8> {
        let mut b = vec![0x80]; // empty array
        for _ in 0..depth {
            let mut w = vec![0x81]; // array of one, wrapping
            w.extend_from_slice(&b);
            b = w;
        }
        b
    }

    for depth in [200usize, 50_000] {
        // [1, { 0:"claim", 1:"gist", 6:1, 99:<nested> }] — key 99 is unknown, so the
        // reader reaches it through `skip_item`.
        let mut payload = vec![0xA4];
        payload.extend_from_slice(&[0x00, 0x65, b'c', b'l', b'a', b'i', b'm']);
        payload.extend_from_slice(&[0x01, 0x64, b'g', b'i', b's', b't']);
        payload.extend_from_slice(&[0x06, 0x01]);
        payload.extend_from_slice(&[0x18, 0x63]);
        payload.extend_from_slice(&nested(depth));

        let mut rec = vec![0x82, 0x01];
        rec.extend_from_slice(&payload);

        let err = smysl_core::from_cbor(&rec)
            .expect_err("nesting past the bound must be refused")
            .to_string();
        assert!(
            err.contains("nesting"),
            "refused for the wrong reason at {depth}: {err}"
        );
    }
}

/// The bound must not reject anything real. Every shipped fixture is well inside it, and a
/// limit that broke the corpus would be a worse bug than the one it fixed.
#[test]
fn the_nesting_bound_admits_every_shipped_fixture() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/corpus");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).expect("the corpus directory") {
        let path = entry.expect("a readable entry").path();
        if path.extension().is_some_and(|e| e == "smy") {
            let src = std::fs::read_to_string(&path).expect("a readable fixture");
            let out = parse_surface(&src).expect("a fixture must parse");
            assert!(
                !out.diagnostics
                    .iter()
                    .any(|d| d.message.contains("nesting")),
                "{} tripped the nesting bound",
                path.display()
            );
            seen += 1;
        }
    }
    assert!(seen >= 9, "expected the whole corpus, saw {seen}");
}

/// Two labels can name one unit, and only one of them survives the wire.
///
/// Identity is content, so `@claim a/x` and `@claim a/y` with the same gist, status and
/// grounds are a single unit under two names. Surface syntax writes a label as part of the
/// unit declaration and has nowhere to put a second, so a round trip has to drop one — and
/// before this, parser and writer disagreed about *which*, so `parse -> write -> parse`
/// returned different records. Found by fuzzing.
///
/// Both now keep the first in canonical order, and the document is told.
#[test]
fn two_labels_for_one_unit_round_trip_to_the_same_one() {
    let src = "@claim a/y { status: speculative }\n~ same content.\n\n\
               @claim a/x { status: speculative }\n~ same content.\n";
    let a = parse_surface(src).unwrap();

    // The later name is reported rather than silently dropped.
    assert!(
        a.diagnostics
            .iter()
            .any(|d| d.code == smysl_core::Code::W054),
        "a second name for one unit must be reported: {:?}",
        a.diagnostics
    );
    assert_eq!(
        a.labels.keys().map(Label::as_str).collect::<Vec<_>>(),
        vec!["a/x"],
        "the first label in canonical order is the one that survives"
    );

    // And the round trip is a fixed point, which is the property the fuzzer broke.
    let text = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&text).unwrap();
    assert_eq!(a.records, b.records, "round trip changed the records");
    assert_eq!(a.labels, b.labels, "round trip changed which name survived");
}

/// A body line ending in a carriage return survives a round trip unchanged.
///
/// The lexer stripped exactly one `\r` before a `\n`. So `x\r\r\n` parsed to the body line
/// `x\r`, the writer emitted `x\r` + `\n`, and the next parse read that as a plain CRLF and
/// dropped the second one too. Each pass shed a `\r`; the document was never a fixed point.
/// Found by fuzzing, which is the only way anyone was going to find it.
#[test]
fn carriage_returns_at_a_line_end_do_not_erode_across_round_trips() {
    let src = "@claim a/x { status: speculative }\n~ a gist here.\n| line\r\r\r\n| next\n";
    let a = parse_surface(src).unwrap();
    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    let b = parse_surface(&once).unwrap();
    assert_eq!(
        a.records, b.records,
        "a trailing carriage return changed the records on a round trip"
    );

    // Normalised away entirely rather than preserved: line endings are not content. Were
    // they, the same document checked out with CRLF endings would hash differently from one
    // checked out with LF, and identity would depend on a git config.
    let body = a.records.iter().find_map(|r| match r {
        Record::Unit(u) => u.body.clone(),
        _ => None,
    });
    assert_eq!(body.as_deref(), Some("| line\n| next"));

    // A carriage return *inside* a line is ordinary content and stays.
    let mid =
        parse_surface("@claim a/x { status: speculative }\n~ a gist here.\n| a\rb\n").unwrap();
    let mid_body = mid.records.iter().find_map(|r| match r {
        Record::Unit(u) => u.body.clone(),
        _ => None,
    });
    assert_eq!(mid_body.as_deref(), Some("| a\rb"));
}

/// An unknown header key with awkward characters survives a round trip.
///
/// Rule X keeps unknown keys verbatim, and nothing constrains what a peer puts in one. Values
/// were quoted on the way out; keys were not. A key holding a `:`, a `}` or a newline tore the
/// header apart, and the *entire unit* disappeared on re-parse — the writer emitting what its
/// own parser rejects. Found by fuzzing.
#[test]
fn an_unknown_header_key_needing_quotes_survives_a_round_trip() {
    let src = "@claim a/x { status: speculative, \"od:d\": 1, \"has space\": 2, \
               \"br}ace\": 3, \"line\\nbreak\": 4 }\n~ a gist here.\n";
    let a = parse_surface(src).unwrap();
    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    let b = parse_surface(&once).unwrap();
    assert_eq!(
        b.records, a.records,
        "an awkward unknown key did not survive; the writer emitted:\n{once}"
    );
    assert!(
        !b.records.is_empty(),
        "the unit vanished entirely on re-parse"
    );
}

/// A header value carrying a comment marker survives a round trip.
///
/// A header accepts `#` and `//` comments inside a record. An unquoted value containing
/// either had the rest of its line eaten on re-parse — including the closing brace, so the
/// unit itself was lost. Comments landed in 0.2.0 and the writer's quoting rule was never
/// revisited to match. Found by fuzzing.
#[test]
fn a_header_value_containing_a_comment_marker_survives_a_round_trip() {
    let src = "@claim a/x { status: speculative, note: [\"#hash\"], \
               url: \"http://x/y\", \"k#ey\": 1 }\n~ a gist here.\n";
    let a = parse_surface(src).unwrap();
    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    let b = parse_surface(&once).unwrap();
    assert_eq!(
        b.records, a.records,
        "a comment marker in a value ate the rest of the header; the writer emitted:\n{once}"
    );

    // Idempotent, so `fmt` on a formatted file still changes nothing.
    let twice = write_surface(None, &b.records, &WriteContext::from_labels(&b.labels));
    assert_eq!(once, twice, "quoting a comment marker is not idempotent");
}

/// Unknown header text is NFC-normalised before it is hashed.
///
/// Every other text field is normalised once on construction, so the CBOR encoder only
/// asserts the invariant. Unknown keys and their string values reached the encoder straight
/// from the parser, skipping it: a debug build tripped the assertion, and a *release* build
/// silently encoded non-NFC text — so two peers writing the same content in different
/// Unicode forms produced different uids. That is rule D failing in the build people ship.
/// Found by fuzzing.
#[test]
fn unknown_header_text_is_normalised_before_hashing() {
    // U+0341 (combining acute tone mark) folds to U+0301 under NFC, in both key and value.
    let composed = "@claim a/x { status: speculative, \"k\u{301}\": \"v\u{301}\" }\n~ a gist.\n";
    let decomposed = "@claim a/x { status: speculative, \"k\u{341}\": \"v\u{341}\" }\n~ a gist.\n";
    let a = parse_surface(composed).unwrap();
    let b = parse_surface(decomposed).unwrap();
    assert_eq!(
        a.records, b.records,
        "two Unicode forms of one document produced different records, so different uids"
    );

    // And it still round-trips.
    let ctx = WriteContext::from_labels(&b.labels);
    let once = write_surface(None, &b.records, &ctx);
    assert_eq!(parse_surface(&once).unwrap().records, b.records);
}

/// A gist assembled from continuation lines carries no surrounding whitespace.
///
/// `~` alone followed by an indented continuation produced a gist with a leading space. The
/// writer emits `~ ` + gist and the reader strips the sigil *and* the whitespace after it,
/// so that space was eaten on re-parse — and since identity is content, the uid moved with
/// it. Found by fuzzing.
#[test]
fn a_continued_gist_does_not_carry_leading_whitespace() {
    let src = "@claim a/x { status: speculative }\n~\n  the gist\n  continues here\n";
    let a = parse_surface(src).unwrap();
    let gist = a.records.iter().find_map(|r| match r {
        Record::Unit(u) => Some(u.gist.clone()),
        _ => None,
    });
    assert_eq!(gist.as_deref(), Some("the gist continues here"));

    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    assert_eq!(
        parse_surface(&once).unwrap().records,
        a.records,
        "a continued gist did not survive a round trip; the writer emitted:\n{once}"
    );
}

/// A duplicate known-field key does not leak into the unknown-key payload.
///
/// `take` removed only the first entry, and whatever a caller leaves behind becomes the
/// payload under rule X. So a header with two `deps` parsed as one real `deps` plus a
/// second smuggled into the payload — which the writer then emitted as a plain `deps:`
/// line, because that is the key's name. The next parse found only one, took it as the
/// field, and the payload lost a key. Found by fuzzing, in CI rather than locally.
#[test]
fn a_duplicate_known_field_does_not_become_payload() {
    let src = "@claim a/x { status: speculative, deps: [], deps: \"junk\" }\n~ a gist here.\n";
    let a = parse_surface(src).unwrap();
    let payload = a.records.iter().find_map(|r| match r {
        Record::Unit(u) => u.payload.clone(),
        _ => None,
    });
    assert!(
        payload.is_none(),
        "a second `deps` was carried as an unknown key, which surface syntax cannot spell"
    );

    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    assert_eq!(
        parse_surface(&once).unwrap().records,
        a.records,
        "a duplicate key did not survive a round trip; the writer emitted:\n{once}"
    );
}

/// A thread's gist carries no surrounding whitespace either.
///
/// The same defect as `a_continued_gist_does_not_carry_leading_whitespace`, in the sibling
/// path: a thread's gist is collected by the `@thread` parser rather than by
/// `gist_body_detail`, so the 0.4.0 fix never reached it. Found by seeding the fuzzer with
/// the repo's own corpus fixtures, which reach `@thread` in seconds where a cold random
/// search does not — the argument for seeding, made concrete within a minute of trying it.
#[test]
fn a_thread_gist_does_not_carry_leading_whitespace() {
    // A gist marker with nothing after it, then a continuation line — the shape that
    // produced the leading space. The step line keeps the record well-formed.
    let src = "@thread t/x { schema: brief, owner: \"human:v\" }\n\
               ~\n  the thread gist\n  bottom-line \u{2192} c/a\n\
               @claim c/a { status: speculative }\n~ a gist.\n";
    let a = parse_surface(src).unwrap();
    let gist = a.records.iter().find_map(|r| match r {
        Record::Thread(t) => Some(t.gist.clone()),
        _ => None,
    });
    assert_eq!(gist.as_deref(), Some("the thread gist"));

    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    assert_eq!(
        parse_surface(&once).unwrap().records,
        a.records,
        "a thread gist did not survive a round trip; the writer emitted:\n{once}"
    );
}

/// A body line may begin with `#` or `//`, escaped.
///
/// Such a line is a comment wherever it sits — which is what stops a note between two
/// records from being absorbed into the previous unit's body — so before 0.6.0 a body simply
/// could not start a line with either marker, and the line was dropped in silence. That is a
/// real limitation for what this format carries: a Markdown heading and a line of C++ both
/// begin that way. 0.2 documented it and 0.4 fixed the header-value half; this is the rest.
#[test]
fn an_escaped_body_line_may_open_with_a_comment_marker() {
    let src = "@claim a/x { status: speculative }\n~ a gist here.\n\n\
               \\# A heading\n\\// a line of code\nordinary prose\n";
    let a = parse_surface(src).unwrap();
    let body = a.records.iter().find_map(|r| match r {
        Record::Unit(u) => u.body.clone(),
        _ => None,
    });
    assert_eq!(
        body.as_deref(),
        Some("# A heading\n// a line of code\nordinary prose"),
        "the escape should be removed from the content, not kept in it"
    );

    // And it survives, which needs the writer to put the escape back.
    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    assert_eq!(parse_surface(&once).unwrap().records, a.records);
    assert_eq!(
        once,
        write_surface(
            None,
            &parse_surface(&once).unwrap().records,
            &WriteContext::from_labels(&a.labels)
        ),
        "escaping is not idempotent, so `fmt` would not be either"
    );
}

/// A backslash that is not an escape stays a backslash.
///
/// Prose full of Windows paths and LaTeX should need no thought, so only `\#`, `\//` and
/// `\\` at the start of a line mean anything.
#[test]
fn an_ordinary_backslash_is_left_alone() {
    let src = "@claim a/x { status: speculative }\n~ a gist here.\n\n\
               C:\\Users\\gandalf and \\alpha mid-line\n\\\\a literal backslash line\n";
    let a = parse_surface(src).unwrap();
    let body = a.records.iter().find_map(|r| match r {
        Record::Unit(u) => u.body.clone(),
        _ => None,
    });
    assert_eq!(
        body.as_deref(),
        Some("C:\\Users\\gandalf and \\alpha mid-line\n\\a literal backslash line")
    );
    let ctx = WriteContext::from_labels(&a.labels);
    let once = write_surface(None, &a.records, &ctx);
    assert_eq!(parse_surface(&once).unwrap().records, a.records);
}

/// A reference through either of a unit's two names resolves.
///
/// `SMY-W054` says only one name survives a round trip, and that is still true. What was
/// wrong is that the parser *forgot the second name one pass later*: `grounds` and `deps`
/// resolved through every label, while `@rel` endpoints, relation notes, thread steps and
/// `@doc roots` resolved through the map of survivors only — so the same document warned that
/// `e/two` names `e/one`'s unit and then failed `SMY-E060` on a `@rel` naming `e/two`.
///
/// Found by using smysl as a corpus for another project, where merged stores routinely hold
/// the same quote under two labels. The document is unambiguous; the reference should resolve
/// to the one uid, and the writer then spells it with the surviving name.
#[test]
fn a_reference_through_a_second_label_resolves_everywhere() {
    let src = "\
@doc smysl/1.0 {
  id: v/alias
  intent: triage
  lang: en
  roots: [c/x, e/two]
}

@evidence e/one { status: measured, source: { kind: metric, ref: \"m\" } }
~ The same fact.

@evidence e/two { status: measured, source: { kind: metric, ref: \"m\" } }
~ The same fact.

@claim c/x { status: derived, grounds: [e/two] }
~ A claim grounded through the second label.

@rel e/two --backs--> c/x { note: e/two }

@thread t/brief { schema: brief, owner: \"human:a\" }
~ One step, named through the second label.
  bottom-line → e/two
";
    let a = parse_surface(src).unwrap();
    let e060: Vec<_> = a
        .diagnostics
        .iter()
        .filter(|d| d.code == smysl_core::Code::E060)
        .collect();
    assert!(
        e060.is_empty(),
        "a second name must resolve, not dangle: {e060:?}"
    );
    assert!(
        a.diagnostics
            .iter()
            .any(|d| d.code == smysl_core::Code::W054),
        "the round-trip warning is still owed"
    );

    let one = a.labels[&Label::new("e/one").unwrap()];
    let rel = a
        .records
        .iter()
        .find_map(|r| match r {
            Record::Relation(rel) => Some(rel.clone()),
            _ => None,
        })
        .expect("the @rel must be emitted, not dropped");
    assert_eq!(rel.from, one, "endpoint through the alias");
    assert_eq!(rel.note, Some(one), "note through the alias");
    let steps: Vec<smysl_core::Uid> = a
        .records
        .iter()
        .find_map(|r| match r {
            Record::Thread(t) => Some(t.steps.iter().map(|s| s.unit).collect()),
            _ => None,
        })
        .expect("the thread must be emitted");
    assert_eq!(steps, vec![one], "thread step through the alias");
    assert!(
        a.view
            .as_ref()
            .expect("the @doc is a view")
            .roots
            .contains(&one),
        "view root through the alias"
    );

    // Only the survivor is bound, so the round trip stays a fixed point.
    assert_eq!(
        a.labels.keys().map(Label::as_str).collect::<Vec<_>>(),
        vec!["c/x", "e/one"]
    );
    let text = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&text).unwrap();
    assert_eq!(a.records, b.records, "round trip changed the records");
}

/// One name on two different units is reported, and every reference agrees on its owner.
///
/// The other half of `SMY-W054`, described by its registry entry and never emitted. Within a
/// document the earlier unit lost its name silently. Worse, the parts disagreed about who won:
/// `grounds` resolved to the last declaration, relations to whichever uid sorted first, and the
/// writer bound the name by uid order too — so a round trip could move a name between units.
#[test]
fn a_name_reused_on_a_different_unit_is_reported_and_resolved_consistently() {
    // Both declaration orders. Whether the relation and the writer used to agree with `grounds`
    // depended on how the two uids happen to sort, so a single order passes or fails by the luck
    // of a hash — the first version of this test passed with the fix removed.
    let (a_fact, b_fact) = (
        "@evidence e/same { status: measured, source: { kind: metric, ref: \"a\" } }\n~ First fact.\n",
        "@evidence e/same { status: measured, source: { kind: metric, ref: \"b\" } }\n~ Second fact.\n",
    );
    let tail = "\n@claim c/x { status: derived, grounds: [e/same] }\n~ Grounded through the reused name.\n\n@rel e/same --backs--> c/x\n";
    for (first, second) in [(a_fact, b_fact), (b_fact, a_fact)] {
        let src = format!("{first}\n{second}{tail}");
        let a = parse_surface(&src).unwrap();
        let w054: Vec<_> = a
            .diagnostics
            .iter()
            .filter(|d| d.code == smysl_core::Code::W054)
            .collect();
        assert_eq!(
            w054.len(),
            1,
            "the earlier declaration is the one that loses: {w054:?}"
        );

        let owner = a.labels[&Label::new("e/same").unwrap()];
        let (grounds, from) = a.records.iter().fold((None, None), |(g, f), r| match r {
            Record::Unit(u) if u.gist.starts_with("Grounded") => {
                (u.grounds.iter().next().copied(), f)
            }
            Record::Relation(rel) => (g, Some(rel.from)),
            _ => (g, f),
        });
        assert_eq!(
            grounds,
            Some(owner),
            "grounds resolve to the bound owner\n{src}"
        );
        assert_eq!(
            from,
            Some(owner),
            "the @rel resolves to the same owner\n{src}"
        );

        let text = write_surface(
            a.view.as_ref(),
            &a.records,
            &WriteContext::from_labels(&a.labels),
        );
        let b = parse_surface(&text).unwrap();
        assert_eq!(
            a.records, b.records,
            "round trip changed the records\n{src}"
        );
        assert_eq!(a.labels, b.labels, "round trip moved the name\n{src}");
    }
}

/// A malformed label says what a label is, and offers a candidate when one is obvious.
///
/// Surface ingest sends diagnostics back verbatim as the repair turn. A model that wrote
/// `claim-nodejs-c-produce` was told three times its label was malformed and never what a
/// label looks like, and the whole chunk degraded to raw prose. The candidate is only offered
/// when it parses: a malformed suggestion would spend the repair turn it exists to save.
#[test]
fn a_malformed_label_suggests_the_rule_and_a_candidate_that_parses() {
    let cases = [
        ("claim-nodejs-c-produce", Some("claim/nodejs-c-produce")),
        ("C/Pool", Some("c/pool")),
        ("c/x/y", Some("c/x-y")),
        ("decision_use.json", Some("decision/use-json")),
        // Nothing obvious: no separator to promote, or a side that cannot start with a letter.
        ("claim", None),
        ("c/1x", None),
    ];
    for (bad, candidate) in cases {
        let src = format!("@claim {bad} {{ status: speculative }}\n~ a gist here.\n");
        let out = parse_surface(&src).unwrap();
        let d = out
            .diagnostics
            .iter()
            .find(|d| d.code == smysl_core::Code::E001)
            .unwrap_or_else(|| panic!("`{bad}` was accepted"));
        let s = d
            .suggestion
            .as_deref()
            .unwrap_or_else(|| panic!("`{bad}`: no suggestion"));
        assert!(s.contains("kind/name"), "`{bad}`: the rule is missing: {s}");
        match candidate {
            Some(c) => {
                assert!(
                    s.contains(&format!("`{c}`")),
                    "`{bad}`: expected `{c}` in: {s}"
                );
                Label::new(c).expect("a suggested candidate must itself parse");
            }
            None => assert!(!s.contains("e.g."), "`{bad}`: offered a candidate: {s}"),
        }
    }
}

/// `@schema` is a `SchemaDecl`, and a document holding one is a fixed point.
///
/// Surface text had no spelling for a declaration until 1.3, so an extension relation in a
/// `.smy` file could never be declared and warned `SMY-W013` on every check. The record itself
/// has been type 8 on the wire since 0.1; this is only a way to write it.
#[test]
fn a_schema_declaration_parses_writes_and_round_trips() {
    let src = "\
@schema x.code/v1 { version: 2, types: [x.code/commit], relations: [x.code/touches, x.code/introduces] }

@claim c/a { status: speculative }
~ A.

@claim c/b { status: speculative }
~ B.

@rel c/a --x.code/touches--> c/b
";
    let a = parse_surface(src).unwrap();
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    let d = a
        .records
        .iter()
        .find_map(|r| match r {
            Record::SchemaDecl(d) => Some(d.clone()),
            _ => None,
        })
        .expect("no SchemaDecl was emitted");
    assert_eq!(d.id.as_str(), "x.code/v1");
    assert_eq!(d.version, 2);
    assert_eq!(
        d.relations.iter().map(|r| r.as_str()).collect::<Vec<_>>(),
        vec!["x.code/touches", "x.code/introduces"],
        "order as written"
    );
    assert_eq!(
        d.types.iter().map(|t| t.as_str()).collect::<Vec<_>>(),
        vec!["x.code/commit"]
    );

    let text = write_surface(
        a.view.as_ref(),
        &a.records,
        &WriteContext::from_labels(&a.labels),
    );
    let b = parse_surface(&text).unwrap();
    assert_eq!(
        a.records, b.records,
        "round trip changed the records:\n{text}"
    );
    assert_eq!(
        text,
        write_surface(
            b.view.as_ref(),
            &b.records,
            &WriteContext::from_labels(&b.labels)
        )
    );

    // Written first however the record stream is ordered, or the second pass would move it.
    let mut shuffled = a.records.clone();
    shuffled.rotate_left(1);
    let text2 = write_surface(None, &shuffled, &WriteContext::from_labels(&a.labels));
    assert!(text2.starts_with("@schema x.code/v1"), "{text2}");
}

/// Every mistake in a declaration is an error, because every one is silent otherwise.
///
/// A misspelled `relation:` passed over would leave the kind warning SMY-W013 under a file that
/// visibly declares it — the problem the record exists to solve, reintroduced by a typo.
#[test]
fn a_schema_declaration_refuses_what_it_would_otherwise_lose() {
    let refused = [
        (
            "a misspelled key",
            "@schema x.code/v1 { relation: [x.code/touches] }\n",
        ),
        (
            "an id that is not a schema id",
            "@schema code { relations: [x.code/touches] }\n",
        ),
        (
            "a relation that does not parse",
            "@schema x.code/v1 { relations: [Not A Kind] }\n",
        ),
        (
            "relations not a list",
            "@schema x.code/v1 { relations: x.code/touches }\n",
        ),
        ("a negative version", "@schema x.code/v1 { version: -1 }\n"),
    ];
    for (what, src) in refused {
        let out = parse_surface(src).unwrap();
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code == smysl_core::Code::E001),
            "{what}: accepted: {:?}",
            out.diagnostics
        );
        assert!(
            !out.records
                .iter()
                .any(|r| matches!(r, Record::SchemaDecl(_))),
            "{what}: a declaration was emitted anyway"
        );
    }
}

/// A declaration surface text cannot hold is left out of the text, not written smaller.
#[test]
fn a_schema_declaration_with_a_payload_shape_has_no_surface_form() {
    let mut d = smysl_core::SchemaDecl::new(smysl_core::SchemaId::parse("x.code/v1").unwrap(), 1);
    assert!(smysl_core::surface::schema_decl_has_surface_form(&d));
    d.payload_shape = Some(vec![0xa0]);
    assert!(!smysl_core::surface::schema_decl_has_surface_form(&d));
    let text = write_surface(None, &[Record::SchemaDecl(d)], &WriteContext::default());
    assert!(
        !text.contains("@schema"),
        "a declaration was written without its payload shape"
    );
}

/// `@withdraw` and `@resolve` (1.4) spell records 11 and 12, naming an edge by its endpoints or its
/// rid and a contention by its id, and a document holding them is a fixed point.
#[test]
fn withdrawals_and_resolutions_parse_write_and_round_trip() {
    let src = "\
@claim c/pool { status: speculative }
~ The pool saturated.

@claim c/half { status: speculative }
~ The pool never exceeded half its size.

@claim c/why { status: speculative }
~ The model matched two statements that are not opposed.

@rel c/half --rebuts--> c/pool

@withdraw c/half --rebuts--> c/pool { agent: human:reviewer, ts: [7, 1], reason: c/why }

@resolve c/half --rebuts--> c/pool { agent: \"human:second\", ts: [8, 0] }

@resolve k/ccm3actwjjti65famnoe6mapo5d { agent: human:reviewer, ts: [9, 0], note: c/why }
";
    let a = parse_surface(src).unwrap();
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    let (uhalf, upool, uwhy) = (
        a.labels[&Label::new("c/half").unwrap()],
        a.labels[&Label::new("c/pool").unwrap()],
        a.labels[&Label::new("c/why").unwrap()],
    );
    let rid = smysl_core::Relation::new(smysl_core::RelKind::Rebuts, uhalf, upool).uid();

    let withdrawals: Vec<&smysl_core::Withdrawal> = a
        .records
        .iter()
        .filter_map(|r| match r {
            Record::Withdrawal(w) => Some(w),
            _ => None,
        })
        .collect();
    assert_eq!(withdrawals.len(), 1);
    assert_eq!(
        withdrawals[0].relation, rid,
        "the edge by its endpoints is its rid"
    );
    assert_eq!(withdrawals[0].reason, Some(uwhy));
    assert_eq!(
        (withdrawals[0].ts.wall_ms, withdrawals[0].ts.counter),
        (7, 1)
    );
    assert_eq!(withdrawals[0].ts.agent, withdrawals[0].agent);

    let targets: Vec<smysl_core::ResolutionTarget> = a
        .records
        .iter()
        .filter_map(|r| match r {
            Record::Resolution(x) => Some(x.target.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        targets,
        vec![
            smysl_core::ResolutionTarget::Relation(rid),
            smysl_core::ResolutionTarget::Contention(
                smysl_core::ContentionId::new("k/ccm3actwjjti65famnoe6mapo5d").unwrap()
            ),
        ]
    );

    let ctx = WriteContext::from_labels(&a.labels);
    let text = write_surface(a.view.as_ref(), &a.records, &ctx);
    assert!(
        text.contains("@withdraw c/half --rebuts--> c/pool { agent: human:reviewer, ts: [7, 1], reason: c/why }"),
        "{text}"
    );
    let b = parse_surface(&text).unwrap();
    assert_eq!(
        a.records, b.records,
        "round trip changed the records:\n{text}"
    );
    assert_eq!(
        text,
        write_surface(
            b.view.as_ref(),
            &b.records,
            &WriteContext::from_labels(&b.labels)
        )
    );

    // The edge by rid, when the writer does not know the relation, reads back as the same record.
    let lone: Vec<Record> = a
        .records
        .iter()
        .filter(|r| matches!(r, Record::Withdrawal(_)))
        .cloned()
        .collect();
    // No labels either: this text holds no unit for `c/why` to name, so it says the uid.
    let rid_text = write_surface(None, &lone, &WriteContext::default());
    assert!(
        rid_text.starts_with(&format!("@withdraw {} {{", rid.canonical())),
        "{rid_text}"
    );
    let c = parse_surface(&rid_text).unwrap();
    assert!(
        matches!(&c.records[..], [Record::Withdrawal(w)] if w.relation == rid),
        "{:?} / {:?}",
        c.records,
        c.diagnostics
    );
}

/// Every mistake is an error, and a record with something surface text cannot hold is left out of
/// the text rather than written as something else.
#[test]
fn withdrawals_and_resolutions_refuse_what_they_would_otherwise_lose() {
    let edge = "@claim c/a { status: speculative }\n~ A.\n\n@claim c/b { status: speculative }\n~ B.\n\n@rel c/a --rebuts--> c/b\n\n";
    let refused = [
        ("no header", "@withdraw c/a --rebuts--> c/b\n"),
        ("no agent", "@withdraw c/a --rebuts--> c/b { ts: [1, 0] }\n"),
        ("no ts", "@resolve c/a --rebuts--> c/b { agent: human:r }\n"),
        (
            "a misspelled key",
            "@withdraw c/a --rebuts--> c/b { agent: human:r, ts: [1, 0], note: c/a }\n",
        ),
        (
            "a contention on a withdrawal",
            "@withdraw k/cabc { agent: human:r, ts: [1, 0] }\n",
        ),
        (
            "a target that is nothing",
            "@resolve nothing { agent: human:r, ts: [1, 0] }\n",
        ),
    ];
    for (what, bad) in refused {
        let out = parse_surface(&format!("{edge}{bad}")).unwrap();
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code == smysl_core::Code::E001),
            "{what}: accepted: {:?}",
            out.diagnostics
        );
        assert!(
            !out.records
                .iter()
                .any(|r| matches!(r, Record::Withdrawal(_) | Record::Resolution(_))),
            "{what}: a record was emitted anyway"
        );
    }

    // A clock belonging to a different agent than the record's has no surface spelling.
    let who = smysl_core::AgentId::new("human:r").unwrap();
    let other = smysl_core::AgentId::new("tool:clock").unwrap();
    let w = smysl_core::Withdrawal::new(
        smysl_core::Uid::from_bytes([1; 32]),
        who,
        smysl_core::Hlc::new(1, 0, other),
    );
    assert!(!smysl_core::surface::withdrawal_has_surface_form(&w));
    assert_eq!(
        write_surface(None, &[Record::Withdrawal(w)], &WriteContext::default()),
        ""
    );
}

/// A timestamp outside `u64`/`u32` is refused rather than wrapped.
///
/// Found by the surface fuzzer, which asserts parse → write → parse is identical.
/// `as u64` on a negative integer wraps: `ts: [-882868553, 0]` became a wall clock near
/// `u64::MAX`, was written back as that huge number, and re-parsed to something else
/// again — so the round trip changed the records. A value out of range is not a
/// timestamp, and refusing it is the only answer that keeps the guarantee.
#[test]
fn a_timestamp_out_of_range_is_refused_not_wrapped() {
    let doc = |ts: &str| {
        format!(
            "@doc smysl/0.1 {{\n  id: v/t\n  intent: test\n  lang: en\n  roots: [d/e]\n}}\n\n\
             @decision d/e {{ status: speculative }}\n~ A decision to settle.\n\n\
             @commit d/e {{ level: canonical, agent: human:vu, ts: [{ts}, 0] }}\n"
        )
    };

    // A well-formed clock still parses, and still round-trips.
    let ok = parse_surface(&doc("1726500000001")).expect("a valid timestamp parses");
    let ctx = WriteContext::from_labels(&ok.labels);
    let again = parse_surface(&write_surface(ok.view.as_ref(), &ok.records, &ctx))
        .expect("what was written parses");
    assert_eq!(again.records, ok.records, "a valid clock must round-trip");

    // A negative clock is refused. The parser recovers rather than fails (rule I), so the
    // refusal is a diagnostic and a dropped record, not an `Err` — and what remains must
    // still round-trip, which is the guarantee the fuzzer actually checks.
    for bad in ["-882868553", "-1"] {
        let out = parse_surface(&doc(bad)).expect("the parser recovers rather than fails");
        assert!(
            !out.records.iter().any(|r| matches!(r, Record::Commit(_))),
            "ts {bad} must be refused rather than wrapped into a huge clock"
        );
        assert!(
            !out.diagnostics.is_empty(),
            "ts {bad} must be reported, not silently dropped"
        );
        let ctx = WriteContext::from_labels(&out.labels);
        let back = parse_surface(&write_surface(out.view.as_ref(), &out.records, &ctx))
            .expect("what was written parses");
        assert_eq!(back.records, out.records, "ts {bad} broke the round trip");
    }
}

/// A `source { }` accepts exactly the keys it defines, and refuses the unit otherwise.
///
/// `source` is inside `UnitCore` and therefore inside the uid. A key this parser ignored was a
/// key that never reached the encoder, so the unit written back was a *different unit* from the
/// one the document described — with a uid nothing else refers to. The in-code comment used to
/// claim an author writing a fourth key "gets a parse error"; nothing iterated the object, so
/// they got silence. Forward compatibility inside `source` is the wire's business, where
/// `SourceRef::extra` preserves what it does not know; surface text has an author to tell.
#[test]
fn a_source_key_this_build_does_not_define_refuses_the_unit() {
    let doc = |src: &str| {
        format!(
            "@doc smysl/0.1 {{\n  id: v/t\n  intent: test\n  lang: en\n  roots: [c/x]\n}}\n\n\
             @claim c/x {{ status: cited, source: {src} }}\n\
             ~ A claim with a source, long enough to clear the body length check comfortably.\n"
        )
    };

    // The control: every defined key, in one source. `published` joined them in 1.10 — it was
    // the *refused* case here until TX-P3 step 1, chosen because A-2 had reserved the name for
    // a later phase, and a key moving from one list to the other is exactly what this test is
    // for. `span` and `manifest` are the two still reserved, and one of them takes its place
    // below.
    let ok = parse_surface(&doc(
        "{ kind: doc, ref: \"x://y\", captured: 2026-07-05, observed: 1726500000000, \
         published: \"1920~\" }",
    ))
    .expect("the parser recovers rather than failing");
    assert!(
        ok.records.iter().any(|r| matches!(r, Record::Unit(_))),
        "every defined key together must still produce the unit"
    );

    for bad in [
        "{ kind: doc, ref: \"x://y\", bogus: 1 }",
        "{ kind: doc, ref: \"x://y\", span: [0, 1] }",
    ] {
        let out = parse_surface(&doc(bad)).expect("the parser recovers rather than failing");
        assert!(
            !out.records.iter().any(|r| matches!(r, Record::Unit(_))),
            "{bad}: the unit must be refused, not emitted without its source"
        );
        assert!(
            !out.diagnostics.is_empty(),
            "{bad}: and the author must be told which key"
        );
    }
}

/// A malformed `captured` or `observed` refuses the unit rather than vanishing.
///
/// Both used to be read with `.and_then(…).ok()`, so a value the parser could not make sense of
/// simply was not there — and the unit it produced carried a source the author did not write.
#[test]
fn a_malformed_source_value_refuses_the_unit() {
    let doc = |src: &str| {
        format!(
            "@doc smysl/0.1 {{\n  id: v/t\n  intent: test\n  lang: en\n  roots: [c/x]\n}}\n\n\
             @claim c/x {{ status: cited, source: {src} }}\n\
             ~ A claim with a source, long enough to clear the body length check comfortably.\n"
        )
    };

    for bad in [
        "{ kind: doc, ref: \"x://y\", captured: \"not-a-date\" }",
        "{ kind: doc, ref: \"x://y\", observed: -5 }",
    ] {
        let out = parse_surface(&doc(bad)).expect("the parser recovers rather than failing");
        assert!(
            !out.records.iter().any(|r| matches!(r, Record::Unit(_))),
            "{bad}: a value that cannot be read is not a value to drop"
        );
    }
}

/// Refusing a source still advances the parser.
///
/// The record loop does not move the cursor for a `RecordStart` — `unit` owns that, and does it
/// while consuming the body — so a refusal that returns before the body is consumed leaves the
/// parser on the same line forever. Every other refusal in `unit` calls `recover` first; the
/// strict-source path has to as well, or a malformed document *hangs* the parser instead of
/// being rejected by it. The assertion here is simply that this returns at all.
#[test]
fn a_refused_source_does_not_stall_the_parser() {
    let src = "@doc smysl/0.1 {\n  id: v/t\n  intent: test\n  lang: en\n  roots: [c/a]\n}\n\n\
               @claim c/a { status: cited, source: { kind: doc, ref: \"x://y\", bogus: 1 } }\n\
               ~ The first claim, refused, and the parser must carry on past it to the second.\n\n\
               @claim c/b { status: speculative }\n\
               ~ The second claim, which proves the parser reached the end of the document.\n";

    let out = parse_surface(src).expect("the parser recovers rather than failing");
    assert_eq!(
        out.records
            .iter()
            .filter(|r| matches!(r, Record::Unit(_)))
            .count(),
        1,
        "the good unit survives and the bad one does not"
    );
}

/// A record that cannot be spelled travels as CBOR instead of being written wrong.
///
/// The writer used to emit a unit, a thread and a commitment regardless. Everything checked here
/// is inside `UnitCore` and therefore inside the uid, so each case had the same ending: text that
/// parses back to something else, and a uid that moved without anyone being told.
#[test]
fn a_record_with_no_surface_form_is_not_written() {
    use smysl_core::surface::{
        commit_has_surface_form, thread_has_surface_form, unit_has_surface_form,
    };

    // The control.
    let plain = UnitCoreBuilder::new(
        KernelType::Claim,
        "an ordinary claim with nothing unusual",
        Status::Speculative,
    )
    .build()
    .unwrap();
    assert!(
        unit_has_surface_form(&plain),
        "an ordinary unit is writable"
    );

    // A key a later version added: the writer has nowhere to put it.
    let mut with_extra = plain.clone();
    with_extra.extra.insert(31, vec![0x01]);
    assert!(
        !unit_has_surface_form(&with_extra),
        "a unit carrying an unknown core key has no surface form"
    );
    assert_eq!(
        write_surface(None, &[Record::Unit(with_extra)], &WriteContext::default()),
        "",
        "and is not written"
    );

    // An unknown source kind has no spelling: `kind:` parses against the named set.
    let unknown_src = UnitCoreBuilder::new(
        KernelType::Claim,
        "a claim whose source kind is from later",
        Status::Cited,
    )
    .source(
        SourceRef::new(SourceKind::Doc, "x://y")
            .with_unknown_kind(9)
            .unwrap(),
    )
    .build()
    .unwrap();
    assert!(
        !unit_has_surface_form(&unknown_src),
        "1.9 opened the enumeration on the wire, not in the grammar"
    );

    // A thread whose schema or role this build cannot name.
    let who = smysl_core::AgentId::new("human:vu").unwrap();
    let th = Thread::new(
        ThreadId::new("t/x").unwrap(),
        ThreadSchema::Analysis,
        who.clone(),
        "a thread whose schema is from a later release",
        smysl_core::Hlc::new(1, 0, who),
    )
    // 9, not 7: TX-P8 step 2 assigned 7 to `dialogue` (SMYSL-2.3 A-8.2).
    .with_unknown_schema(9)
    .unwrap();
    assert!(
        !thread_has_surface_form(&th),
        "an unknown schema has no spelling"
    );

    // A commitment carrying an unknown key.
    let a = smysl_core::AgentId::new("human:vu").unwrap();
    let mut c = smysl_core::Commit::new(
        smysl_core::Uid::from_bytes([1; 32]),
        smysl_core::Commitment::Canonical,
        a.clone(),
        smysl_core::Hlc::new(1, 0, a),
    );
    assert!(
        commit_has_surface_form(&c),
        "an ordinary commitment is writable"
    );
    c.extra.insert(31, vec![0x01]);
    assert!(
        !commit_has_surface_form(&c),
        "one carrying an unknown key is not"
    );
}

// ---------------------------------------------------------------------------
// @manifest (1.10, SMYSL-2.3 A-10)
// ---------------------------------------------------------------------------

/// The keys a manifest requires have no defensible default, so each one is named.
///
/// `part-policy` is the one that matters most: the default part size changes when GE-T14
/// measures it at the end of TX-P2, and a manifest that recorded no policy would silently
/// mean a different cut of the same text afterwards. A missing `lang` is not `und` either —
/// `und` is a claim that nobody knows, which differs from nobody having said.
#[test]
fn a_manifest_names_every_key_it_requires() {
    for (src, missing) in [
        (
            "@manifest kjv { reader: osis/1, licence: unknown, carry: none, part-policy: none }",
            "lang",
        ),
        (
            "@manifest kjv { lang: en, licence: unknown, carry: none, part-policy: none }",
            "reader",
        ),
        (
            "@manifest kjv { lang: en, reader: osis/1, carry: none, part-policy: none }",
            "licence",
        ),
        (
            "@manifest kjv { lang: en, reader: osis/1, licence: unknown, part-policy: none }",
            "carry",
        ),
        (
            "@manifest kjv { lang: en, reader: osis/1, licence: unknown, carry: none }",
            "part-policy",
        ),
    ] {
        let out = parse_surface(src).unwrap();
        assert!(
            out.diagnostics.iter().any(|d| d.message.contains(missing)),
            "a manifest with no `{missing}` must say so: {:?}",
            out.diagnostics
        );
        assert!(
            !out.records.iter().any(|r| matches!(r, Record::Manifest(_))),
            "and must not produce a manifest"
        );
    }
}

/// A reader field with parameters survives the surface round trip.
///
/// TX-P2 step 2 made key 3 "a reader id **and its parameters**" — `whatsapp/1 date-format=dmy`
/// — because `03/04/2024` is two different days and the file does not say which. The field now
/// holds a space, which is the one character the surface form of a brace header has an opinion
/// about: the writer has to quote it and the parser has to give it back unquoted, or a manifest
/// that `text add` wrote could not be printed and read again. Checked both directions, because
/// the failure mode is asymmetric — a writer that forgot the quotes produces a line that
/// parses as something else rather than failing.
#[test]
fn a_reader_field_with_parameters_round_trips_through_the_surface_form() {
    const FIELD: &str = "whatsapp/1 date-format=dmy tz=+0300";
    let src = format!(
        "@manifest chat {{ lang: mul, reader: \"{FIELD}\", licence: CC0-1.0, carry: text, \
         part-policy: none }}"
    );
    let out = parse_surface(&src).unwrap();
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    let manifest = out
        .records
        .iter()
        .find_map(|r| match r {
            Record::Manifest(m) => Some(m.clone()),
            _ => None,
        })
        .expect("a manifest");
    assert_eq!(manifest.reader, FIELD);

    let written = write_surface(None, &out.records, &WriteContext::default());
    let again = parse_surface(&written).unwrap();
    assert!(again.diagnostics.is_empty(), "{:?}", again.diagnostics);
    let back = again
        .records
        .iter()
        .find_map(|r| match r {
            Record::Manifest(m) => Some(m.clone()),
            _ => None,
        })
        .expect("a manifest");
    assert_eq!(back.reader, FIELD, "the written form is: {written}");
    assert_eq!(back.mid(), manifest.mid(), "one manifest, one identity");
}

/// A key the parser does not define is an error, not something to skip.
///
/// The likeliest stray key is a misspelling of one of the required five, and passed over
/// quietly that writes a manifest claiming a policy and a licence the author did not state.
#[test]
fn an_unknown_manifest_key_is_an_error() {
    let out = parse_surface(
        "@manifest kjv { lang: en, reader: osis/1, licence: unknown, carry: none, \
         part-policy: none, part_policy: none }",
    )
    .unwrap();
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.message.contains("part_policy")),
        "{:?}",
        out.diagnostics
    );
}

/// An alias is lowercase ASCII (A-3), and the parser is where that is enforced.
///
/// Not the decoder's job: a later version may widen the grammar, and refusing a store over an
/// alias is refusing to open it. Surface text has an author to tell.
#[test]
fn a_malformed_alias_is_refused_at_the_surface() {
    let out = parse_surface(
        "@manifest KJV/1769 { lang: en, reader: osis/1, licence: unknown, carry: none, \
         part-policy: none }",
    )
    .unwrap();
    assert!(
        out.diagnostics.iter().any(|d| d.message.contains("alias")),
        "{:?}",
        out.diagnostics
    );
}

/// `lossy: false` has no spelling, because it has no encoding.
///
/// The wire writes key 15 only when true, so admitting the word at the surface would give one
/// manifest two documents and two mids.
#[test]
fn a_false_lossy_flag_is_refused_at_the_surface() {
    let base = "@manifest kjv { lang: en, reader: osis/1, licence: unknown, carry: none, \
                part-policy: none";
    let yes = parse_surface(&format!("{base}, lossy: true }}")).unwrap();
    assert!(yes.diagnostics.is_empty(), "{:?}", yes.diagnostics);

    let no = parse_surface(&format!("{base}, lossy: false }}")).unwrap();
    assert!(
        no.diagnostics.iter().any(|d| d.message.contains("lossy")),
        "{:?}",
        no.diagnostics
    );
}

/// `parent` and `parent-kind` are required together at the surface as on the wire.
#[test]
fn a_parent_needs_its_kind_at_the_surface() {
    let mid = smysl_core::Mid::of(b"p").canonical();
    let base = "@manifest kjv { lang: en, reader: osis/1, licence: unknown, carry: none, \
                part-policy: none";

    let both = parse_surface(&format!(
        "{base}, parent: {mid}, parent-kind: translation }}"
    ))
    .unwrap();
    assert!(both.diagnostics.is_empty(), "{:?}", both.diagnostics);

    for tail in [
        format!(", parent: {mid} }}"),
        ", parent-kind: translation }".to_string(),
    ] {
        let out = parse_surface(&format!("{base}{tail}")).unwrap();
        assert!(
            out.diagnostics.iter().any(|d| d.message.contains("parent")),
            "{tail}: {:?}",
            out.diagnostics
        );
    }
}

/// A manifest carrying the reader's own raw metadata has no surface form.
///
/// `raw` is opaque CBOR — whatever a reader found and could not place in a named key — so
/// spelling it would mean the writer deciding what the bytes mean. The manifest travels as
/// CBOR and is counted among the records a surface rendering cannot hold, rather than written
/// back smaller than it was read.
#[test]
fn a_manifest_with_raw_metadata_has_no_surface_form() {
    let mut m = smysl_core::Manifest::new(
        "kjv",
        smysl_core::LangTag::new("en").unwrap(),
        "osis/1",
        "unknown",
        "none",
    );
    assert!(smysl_core::surface::manifest_has_surface_form(&m));
    m.raw = Some(vec![0xA0]);
    assert!(
        !smysl_core::surface::manifest_has_surface_form(&m),
        "opaque reader metadata has no spelling"
    );

    let mut m2 = smysl_core::Manifest::new(
        "kjv",
        smysl_core::LangTag::new("en").unwrap(),
        "osis/1",
        "unknown",
        "none",
    );
    m2.extra.insert(31, vec![0x01]);
    assert!(
        !smysl_core::surface::manifest_has_surface_form(&m2),
        "nor does a key from a later version"
    );
    assert_eq!(
        write_surface(None, &[Record::Manifest(m2)], &WriteContext::default()),
        "",
        "and the writer emits nothing rather than something smaller"
    );
}

/// Every EDTF shape a manifest's `published` can carry survives the round trip.
///
/// `published` is **as recorded** (A-5 key 8): a string this build does not yet parse, because
/// EDTF arrives in TX-P3. So the surface has to carry shapes the writer's quoting rules were
/// not designed for, and two of these would have been plausible losses — `0001` read as an
/// integer comes back as `1`, and `[1769,1770]` unquoted is an array. Neither happens, and this
/// is what keeps it that way when the EDTF parser lands and starts producing them.
#[test]
fn every_edtf_shape_of_published_is_a_fixed_point() {
    for v in [
        "1769",
        "1769-01",
        "1769-01-12",
        "1769/1770",
        "19XX",
        "-0500",
        "1769?",
        "1769~",
        "[1769,1770]",
        "0001",
    ] {
        let src = format!(
            "@manifest kjv {{ lang: en, reader: osis/1, licence: unknown, carry: none, \
             part-policy: none, published: \"{v}\" }}\n"
        );
        let out = parse_surface(&src).unwrap();
        assert!(out.diagnostics.is_empty(), "{v}: {:?}", out.diagnostics);
        let Some(Record::Manifest(m)) = out.records.first() else {
            panic!("{v}: no manifest")
        };
        assert_eq!(
            m.published.as_deref(),
            Some(v),
            "{v} was not carried as written"
        );

        let text = write_surface(None, &out.records, &WriteContext::default());
        let again = parse_surface(&text).unwrap();
        assert!(again.diagnostics.is_empty(), "{v}: {:?}", again.diagnostics);
        assert_eq!(
            again.records, out.records,
            "{v} changed through a round trip"
        );
        assert_eq!(
            write_surface(None, &again.records, &WriteContext::default()),
            text,
            "{v}: the second write moved the document"
        );
    }
}

/// `spans` runs parallel to `records`, and `refs` gives each written reference its place and
/// target (1.20, RFC SMYSL-6): what an editor needs to put a check finding on a line and to go
/// from a reference to its definition.
#[test]
fn spans_and_refs_point_back_into_the_text() {
    let src = "@doc smysl/0.1 { id: v/s }\n\n\
               @evidence e/a { status: measured, source: { kind: metric, ref: \"m\" } }\n~ A measured thing.\n\n\
               @claim c/b { status: derived, grounds: [e/a] }\n~ A claim on it.\n\n\
               @rel c/b --elaborates--> e/a\n";
    let out = smysl_core::surface::parse_surface(src).unwrap();
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(out.spans.len(), out.records.len());
    let a = out.uid_of(&"e/a".parse().unwrap()).unwrap();
    let b = out.uid_of(&"c/b".parse().unwrap()).unwrap();
    let at = |uid| {
        out.records
            .iter()
            .zip(&out.spans)
            .find(|(r, _)| {
                r.as_unit()
                    .is_some_and(|u| smysl_core::canonical_uid(u) == uid)
            })
            .and_then(|(_, s)| *s)
            .unwrap()
    };
    assert!(src[at(a).start..at(a).end].starts_with("@evidence e/a"));
    assert!(src[at(b).start..at(b).end].starts_with("@claim c/b"));
    let named: Vec<(&str, smysl_core::Uid)> = out
        .refs
        .iter()
        .map(|(s, u)| (&src[s.start..s.end], *u))
        .collect();
    assert_eq!(named, vec![("e/a", a), ("c/b", b), ("e/a", a)]);
}

/// A label may contain `--` (`ident` allows any run of `-`), and `@rel` writes it before the
/// arrow. The parser took the first `--` for the arrow, so `c/a--b --rebuts--> c/x` read back as
/// `c/a` with a kind `b --rebuts`, and the edge was lost. Found by the `surface` fuzz target.
#[test]
fn a_label_with_a_double_hyphen_survives_an_edge() {
    let src = r#"@doc smysl/0.1 {
  intent: triage
  lang: en
  roots: [c/cause]
}

@evidence e/x { status: measured, source: { kind: file, ref: "deploy/manifest", captured: 2026-07-22 } }
~ Retries rose eleven-fold.

@claim c/cause { status: inferred, grounds: [e/x] }
~ The timeout regressed.

@claim c/not--culprit { status: derived, grounds: [e/x] }
~ Retries came first.

@rel c/not--culprit --rebuts--> c/cause { weight: 0.6 }
"#;
    let first = parse_surface(src).expect("parses");
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    assert_eq!(
        first
            .records
            .iter()
            .filter(|r| matches!(r, Record::Relation(_)))
            .count(),
        1
    );
    let text = write_surface(
        first.view.as_ref(),
        &first.records,
        &WriteContext::from_labels(&first.labels),
    );
    let again = parse_surface(&text).expect("re-parses");
    assert!(again.diagnostics.is_empty(), "{:?}", again.diagnostics);
    assert_eq!(again.records, first.records);

    // An unspaced edge still reads with the first `--` as the arrow.
    let tight = src.replace(
        "@rel c/not--culprit --rebuts--> c/cause",
        "@rel c/cause--rebuts-->c/not--culprit",
    );
    let t = parse_surface(&tight).expect("parses");
    assert!(t.diagnostics.is_empty(), "{:?}", t.diagnostics);
}

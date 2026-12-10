//! `smysl-check` - the check pipeline (§17).
//!
//! Passes run in dependency order and **MUST NOT short-circuit**. A full diagnostic set is
//! more useful than a first error, and the ingest repair loop (§22.3) needs all of them at
//! once: it resends the offending spans, so one pass reporting and the rest staying silent
//! would turn a one-round repair into several.
//!
//! `check` verifies consistency, never correctness (N13). It can tell you a claim's status
//! exceeds its weakest ground; it cannot tell you whether the claim is true.
//!
//! SM-P5 adds rules M and T and the extension pass. Retraction integrity lands with merge
//! in SM-P6; hash verification is the store's, and runs through `Store::verify_against`.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

pub mod incremental;
pub mod passes;

use std::collections::BTreeMap;
use std::sync::Arc;

use smysl_core::types::PartResolver;
use smysl_core::{Error, GranularityProfile, Label, ProfileEstimator, Severity, Uid};
use smysl_graph::StoreRead;

pub use passes::extension::{fidelity, ConsumerProfile, FidelityReport};
pub use smysl_core::diag::{Code, Diagnostic, Report, Span, Subject};

/// The ten passes of §17. A pass that has not landed yet reports itself as unavailable
/// rather than silently doing nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Pass {
    /// 1 - envelope and codec. Runs at read time, not here.
    Codec,
    /// 2 - reference integrity.
    Integrity,
    /// 3 - shape.
    Shape,
    /// 4 - rule L closure.
    Closure,
    /// 5 - granularity.
    Granularity,
    /// 6 - rule M epistemics.
    Epistemics,
    /// 7 - rule T trust ceiling.
    Trust,
    /// 8 - retraction integrity.
    Retraction,
    /// 9 - extension and conformance.
    Extension,
    /// 10 - hash verification.
    Hashes,
    /// 11 - commitment support (1.7). Appended last: `Pass` is matched in declaration order by
    /// every caller that lists it, and a variant inserted mid-enum would renumber nothing here
    /// but would reorder every report that iterates `ALL`.
    CommitmentSupport,
    /// 12 - the library (1.10, RFC SMYSL-2.4 §4.3.3). Appended for the reason above.
    Library,
    /// 13 - time, rule E (1.10, RFC SMYSL-2.4 §4.3, TX-P3 step 3).
    ///
    /// In `ALL` unconditionally and in [`Pass::IMPLEMENTED`] only under the `text` feature,
    /// because rule E's engine lives in `smysl-text`. A build without it reports the pass as
    /// not run, which is a sentence a caller can read — the alternative, a `Pass` enumeration
    /// that changes shape with a feature, would make `--pass time` an unknown name in one
    /// build and a known one in another.
    Time,
}

impl Pass {
    pub const ALL: &'static [Pass] = &[
        Pass::Codec,
        Pass::Integrity,
        Pass::Shape,
        Pass::Closure,
        Pass::Granularity,
        Pass::Epistemics,
        Pass::Trust,
        Pass::Retraction,
        Pass::Extension,
        Pass::Hashes,
        Pass::CommitmentSupport,
        Pass::Library,
        Pass::Time,
    ];

    /// The passes this build actually runs.
    #[cfg(feature = "text")]
    pub const IMPLEMENTED: &'static [Pass] = &[
        Pass::Integrity,
        Pass::Shape,
        Pass::Closure,
        Pass::Granularity,
        Pass::Epistemics,
        Pass::Trust,
        Pass::Extension,
        Pass::CommitmentSupport,
        Pass::Library,
        Pass::Time,
    ];

    /// The passes this build actually runs. Without the `text` feature, `Time` is not one:
    /// rule E's engine is in `smysl-text`.
    #[cfg(not(feature = "text"))]
    pub const IMPLEMENTED: &'static [Pass] = &[
        Pass::Integrity,
        Pass::Shape,
        Pass::Closure,
        Pass::Granularity,
        Pass::Epistemics,
        Pass::Trust,
        Pass::Extension,
        Pass::CommitmentSupport,
        Pass::Library,
    ];

    pub const fn number(self) -> u8 {
        match self {
            Pass::Codec => 1,
            Pass::Integrity => 2,
            Pass::Shape => 3,
            Pass::Closure => 4,
            Pass::Granularity => 5,
            Pass::Epistemics => 6,
            Pass::Trust => 7,
            Pass::Retraction => 8,
            Pass::Extension => 9,
            Pass::Hashes => 10,
            Pass::CommitmentSupport => 11,
            Pass::Library => 12,
            Pass::Time => 13,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Pass::Codec => "codec",
            Pass::Integrity => "integrity",
            Pass::Shape => "shape",
            Pass::Closure => "closure",
            Pass::Granularity => "granularity",
            Pass::Epistemics => "epistemics",
            Pass::Trust => "trust",
            Pass::Retraction => "retraction",
            Pass::Extension => "extension",
            Pass::Hashes => "hashes",
            Pass::CommitmentSupport => "commitment",
            Pass::Library => "library",
            Pass::Time => "time",
        }
    }

    pub fn parse(s: &str) -> Option<Pass> {
        Pass::ALL.iter().copied().find(|p| p.as_str() == s)
    }

    pub fn is_implemented(self) -> bool {
        Pass::IMPLEMENTED.contains(&self)
    }
}

impl core::fmt::Display for Pass {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {}", self.number(), self.as_str())
    }
}

/// What to check, and against what.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct CheckOptions {
    /// The granularity the units were produced under. Taken from the store's view when
    /// absent; granularity constrains production, not the store, so a caller may override
    /// it (D-5).
    pub granularity: Option<GranularityProfile>,
    /// Label bindings, so a body that references a unit by name can be closure-checked.
    /// Labels have no wire record, so only a caller that parsed the surface text has them.
    pub labels: BTreeMap<Label, Uid>,
    /// Restrict to these passes. Empty means every implemented pass.
    pub only: Vec<Pass>,
    /// What the consumer implements, for the `--as` degradation report. Absent means no
    /// `SMY-W010` is emitted: nobody asked what a particular consumer would lose.
    pub consumer: Option<ConsumerProfile>,
    /// Count the granularity bounds with this estimator instead of the profile's own (F-2,
    /// `check --estimator`). It overrides whichever profile is in force, because the question
    /// a caller is asking is "would these units fit under *that* count".
    pub estimator: Option<ProfileEstimator>,
    /// Where a part's bytes can be fetched from, so the `Library` pass can verify them
    /// (1.10). Absent means the object half of that pass is skipped and the report says so:
    /// a log holds no text (OQ-39), so without this there is nothing to check against, and
    /// reporting every manifest as unverified would be a complaint about the caller's
    /// arguments rather than about the store.
    ///
    /// `RefUnwindSafe` is in the bound because leaving it out **took `CheckOptions`'s own
    /// `UnwindSafe` away**, and that is a major semver break by auto-trait leakage —
    /// `make semver` says so, and it had been saying so since the field landed, because the
    /// sweep that runs the other eleven gates did not run that one. A resolver reads bytes
    /// and hands them back; none of the three implementations has interior mutability, so
    /// the bound costs nothing and buys back a trait a consumer may have been relying on.
    pub parts: Option<Arc<dyn PartResolver + Send + Sync + core::panic::RefUnwindSafe>>,
}

impl CheckOptions {
    /// Everything this build can check.
    pub fn strict() -> CheckOptions {
        CheckOptions::default()
    }

    pub fn with_granularity(mut self, g: GranularityProfile) -> CheckOptions {
        self.granularity = Some(g);
        self
    }

    pub fn with_labels(mut self, labels: BTreeMap<Label, Uid>) -> CheckOptions {
        self.labels = labels;
        self
    }

    pub fn only(mut self, passes: impl IntoIterator<Item = Pass>) -> CheckOptions {
        self.only = passes.into_iter().collect();
        self
    }

    pub fn as_consumer(mut self, p: ConsumerProfile) -> CheckOptions {
        self.consumer = Some(p);
        self
    }

    /// Hand the `Library` pass an object store, so `SMY-E446` and `SMY-E401` are checked.
    pub fn with_parts(
        mut self,
        parts: Arc<dyn PartResolver + Send + Sync + core::panic::RefUnwindSafe>,
    ) -> CheckOptions {
        self.parts = Some(parts);
        self
    }

    fn runs(&self, p: Pass) -> bool {
        p.is_implemented() && (self.only.is_empty() || self.only.contains(&p))
    }
}

/// The profile a store's units are checked against when the caller names none.
///
/// It was `store.views().next()` — the view whose id sorts first. In a store merged from
/// documents produced under different profiles, that judged every unit by whichever document
/// happened to have the alphabetically smallest `id`: rationale units written under `fine`
/// (bodies 20..60 tokens) warned `SMY-W041` as "under the default range 40..120" because
/// another document in the merge was called `v/other`, and renaming it `v/zzz` made the
/// warnings disappear. Nothing about the units had changed.
///
/// A store records no link from a unit to the document that produced it, so there is no
/// right profile to pick per unit — and D-5 says mixed granularity in one store is legal. When
/// the views agree, their profile is used, as before. When they disagree, units are checked
/// against the widest envelope any of them allows: the largest `l0_max`, the smallest
/// `l1_min`, the largest `l1_max`, and `topical` admission if any view uses it. A unit outside
/// that is outside every profile present, which is a warning worth having; a unit inside it is
/// not flagged on the strength of a sort order.
pub fn store_granularity(store: &(impl StoreRead + ?Sized)) -> GranularityProfile {
    widest(&distinct_profiles(store))
}

/// The views' profiles, each once, in the order the views come.
pub(crate) fn distinct_profiles(store: &(impl StoreRead + ?Sized)) -> Vec<GranularityProfile> {
    let mut distinct: Vec<GranularityProfile> = Vec::new();
    for v in store.views() {
        if !distinct.contains(&v.granularity) {
            distinct.push(v.granularity.clone());
        }
    }
    distinct
}

/// [`store_granularity`] of a store whose views have these profiles.
pub(crate) fn widest(distinct: &[GranularityProfile]) -> GranularityProfile {
    let distinct: Vec<&GranularityProfile> = distinct.iter().collect();
    match distinct.as_slice() {
        [] => GranularityProfile::default(),
        [only] => (*only).clone(),
        many => {
            let mut g = (*many[0]).clone();
            let mut names: Vec<&str> = many.iter().map(|p| p.profile.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            g.profile = format!("widest of {}", names.join(", "));
            for p in &many[1..] {
                g.l0_max = g.l0_max.max(p.l0_max);
                g.l1_min = g.l1_min.min(p.l1_min);
                g.l1_max = g.l1_max.max(p.l1_max);
                // Widest also means: any admission that is not `single-assertion` disables
                // the single-assertion check, and from 1.10 that includes one this build
                // cannot name (A-8.1). Keeping `single-assertion` in the merged profile
                // because the only other view used an unknown code would check units against
                // a rule no view in the store stated.
                if g.admission == smysl_core::Admission::SingleAssertion
                    && p.admission != smysl_core::Admission::SingleAssertion
                {
                    g.admission = p.admission;
                }
            }
            g
        }
    }
}

/// Run the pipeline.
///
/// Never short-circuits: every requested pass runs, whatever the earlier ones found.
pub fn check(store: &(impl StoreRead + ?Sized), opts: CheckOptions) -> Report {
    let _op = smysl_core::perf::span(smysl_core::perf::Stage::Check);
    smysl_core::perf::done(smysl_core::perf::Stage::Check, store.unit_count() as u64, 0);
    let granularity = effective_granularity(|| store_granularity(store), &opts);
    let mut report = Report::new();
    run_passes(store, passes::Scope::All, &opts, &granularity, &mut report);
    report.sort();
    report
}

/// The profile units are checked against: the caller's, else the store's, with the caller's
/// estimator over either.
pub(crate) fn effective_granularity(
    from_store: impl FnOnce() -> GranularityProfile,
    opts: &CheckOptions,
) -> GranularityProfile {
    let mut granularity = opts.granularity.clone().unwrap_or_else(from_store);
    if let Some(e) = opts.estimator.clone() {
        granularity.estimator = e;
    }
    granularity
}

/// The passes, over what `scope` says. Integrity and rule E look at the whole store only: a
/// kept check keeps their findings itself (`incremental`).
pub(crate) fn run_passes(
    store: &(impl StoreRead + ?Sized),
    scope: passes::Scope<'_>,
    opts: &CheckOptions,
    granularity: &GranularityProfile,
    report: &mut Report,
) {
    if opts.runs(Pass::Integrity) && scope.is_all() {
        passes::integrity::run(store, report);
    }
    if opts.runs(Pass::Shape) {
        passes::shape::run_scoped(store, scope, granularity, report);
    }
    if opts.runs(Pass::Closure) {
        passes::closure::run_scoped(store, scope, &opts.labels, report);
    }
    if opts.runs(Pass::Granularity) {
        passes::granularity::run_scoped(store, scope, granularity, report);
    }
    if opts.runs(Pass::Epistemics) {
        passes::epistemics::run_scoped(store, scope, report);
    }
    if opts.runs(Pass::Trust) {
        passes::trust::run_scoped(store, scope, report);
    }
    if opts.runs(Pass::Extension) {
        passes::extension::run_scoped(store, scope, opts.consumer.as_ref(), report);
    }
    if opts.runs(Pass::CommitmentSupport) {
        passes::commitment::run_scoped(store, scope, report);
    }
    if opts.runs(Pass::Library) {
        passes::library::run_scoped(store, scope, opts.parts.as_deref(), report);
    }
    #[cfg(feature = "text")]
    if opts.runs(Pass::Time) && scope.is_all() {
        passes::time::run(store, report);
    }
}

/// Whether a store is consumable at a conformance class, and why not if it is not.
///
/// The classes of §11 are about implementations, but a *store* can put a conforming
/// implementation in an impossible position: a consumer at C-Consume must enforce rules M
/// and R, so a store that violates rule M cannot be consumed at that class however
/// correct the consumer is.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConformanceVerdict {
    pub class: ConformanceClass,
    pub passed: bool,
    /// Codes present in the store that this class forbids.
    pub blocking: Vec<Code>,
}

impl core::fmt::Display for ConformanceVerdict {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.passed {
            write!(f, "{}: pass", self.class)
        } else {
            let codes: Vec<String> = self.blocking.iter().map(ToString::to_string).collect();
            write!(f, "{}: fail ({})", self.class, codes.join(", "))
        }
    }
}

/// Assess a report against a conformance class.
pub fn conformance(report: &Report, class: ConformanceClass) -> ConformanceVerdict {
    let mut blocking: Vec<Code> = report
        .iter()
        .filter(|d| d.is_error() && class.forbids(d.code))
        .map(|d| d.code)
        .collect();
    blocking.sort();
    blocking.dedup();
    ConformanceVerdict {
        class,
        passed: blocking.is_empty(),
        blocking,
    }
}

/// `check` plus the failure decision, for callers that want one call.
pub fn check_and_fail_on(
    store: &(impl StoreRead + ?Sized),
    opts: CheckOptions,
    severity: Severity,
) -> Result<Report, Error> {
    let r = check(store, opts);
    r.fail_on(severity)?;
    Ok(r)
}

/// The granularity distribution of a store.
///
/// Mixed granularity in a merged store is legal, not an error (D-5). `check --granularity`
/// reports the distribution so a reader can see what they are looking at rather than being
/// told off for it.
pub fn granularity_distribution(store: &(impl StoreRead + ?Sized)) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for v in store.views() {
        *out.entry(v.granularity.profile.clone()).or_insert(0) += 1;
    }
    out
}

/// The conformance classes of §11. A minimal downstream agent needs `Consume`; the
/// reference implementation targets `Full`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ConformanceClass {
    Read,
    Consume,
    Produce,
    Merge,
    Full,
    /// C-Library (1.10, D-8). Appended at the end, like `Pass::Library`, and for the same
    /// reason: `ALL` is iterated in declaration order.
    Library,
}

impl ConformanceClass {
    pub const ALL: &'static [ConformanceClass] = &[
        ConformanceClass::Read,
        ConformanceClass::Consume,
        ConformanceClass::Produce,
        ConformanceClass::Merge,
        ConformanceClass::Full,
        ConformanceClass::Library,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            ConformanceClass::Read => "C-Read",
            ConformanceClass::Consume => "C-Consume",
            ConformanceClass::Produce => "C-Produce",
            ConformanceClass::Merge => "C-Merge",
            ConformanceClass::Full => "C-Full",
            ConformanceClass::Library => "C-Library",
        }
    }

    pub fn parse(s: &str) -> Option<ConformanceClass> {
        ConformanceClass::ALL
            .iter()
            .copied()
            .find(|c| c.as_str().eq_ignore_ascii_case(s))
    }

    /// Every class builds on C-Read (§11).
    pub const fn requires_read(self) -> bool {
        true
    }

    /// Whether a store carrying this code is unusable at this class.
    ///
    /// C-Read only has to parse and verify hashes, so a rule M violation does not stop it
    /// reading. C-Consume must enforce rules M and R when packing, so the same violation
    /// makes the store unconsumable - the constraint is on what the class *promises*, not
    /// on how careful the reader is.
    pub fn forbids(self, code: Code) -> bool {
        let structural = matches!(
            code,
            Code::E001
                | Code::E002
                | Code::E003
                | Code::E004
                | Code::E080
                | Code::E081
                | Code::E070
                | Code::E071
                | Code::E060
                | Code::E061
                | Code::E011
        );
        let epistemic = matches!(code, Code::E030 | Code::E033 | Code::E034 | Code::E012);
        let shape = matches!(
            code,
            Code::E020
                | Code::E021
                | Code::E022
                | Code::E023
                | Code::E031
                | Code::E032
                | Code::E040
                // `E410` since TX-P3 step 3, and in *shape* rather than in the library family
                // below. A-13 gives C-Produce the obligation "write only well-formed EDTF", so
                // a store carrying a malformed value was not produced conformantly — while
                // C-Library's obligation is to derive effective time and report contested
                // subjects, which it can do perfectly well with one unreadable date in the
                // store. The code is reported either way; what this decides is which promise
                // the store makes impossible to keep.
                | Code::E410
        );
        let lifecycle = matches!(code, Code::E050 | Code::E051);
        let render = matches!(code, Code::E210);
        // The library family (1.10, D-8). `E452` is in it and §4.3.3's list does not name it:
        // a log that holds a part text is the one thing OQ-39 decided a log never does, and a
        // consumer promising C-Library would be reading text from the one place the format
        // says text never lives. `E402` is *not* in it — a licence that refuses to let text
        // travel is a correct store, not a defective one.
        let library = matches!(code, Code::E401 | Code::E403 | Code::E446 | Code::E452);

        match self {
            ConformanceClass::Read => structural,
            ConformanceClass::Consume => structural || epistemic,
            ConformanceClass::Produce => structural || epistemic || shape,
            ConformanceClass::Merge => structural || epistemic || lifecycle,
            ConformanceClass::Full => {
                structural || epistemic || shape || lifecycle || render || library
            }
            ConformanceClass::Library => structural || epistemic || library,
        }
    }
}

impl core::fmt::Display for ConformanceClass {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.pad(self.as_str())
    }
}

/// §7's conformance table, which had no test at all.
///
/// Mutation testing in 0.11 flipped every `||` in `ConformanceClass::forbids` to `&&` — four
/// mutants, all surviving. Nothing anywhere asked what a class forbids, so the table was
/// whatever the code said and no more.
///
/// The property that makes this worth pinning rather than trusting is that the classes are
/// **not a ladder**. C-Merge adds lifecycle to C-Consume; it does not subsume C-Produce, and a
/// shape error that blocks producing does not block merging. An `||` quietly becoming `&&`
/// would make every class forbid almost nothing, which reads as "this store is fine at every
/// class" — the most dangerous possible direction for this particular answer to be wrong in.
#[cfg(test)]
mod conformance_table {
    use super::*;

    /// One representative per family, named so a failure says which family moved.
    const STRUCTURAL: Code = Code::E060;
    const EPISTEMIC: Code = Code::E030;
    const SHAPE: Code = Code::E020;
    const LIFECYCLE: Code = Code::E050;
    const RENDER: Code = Code::E210;
    const LIBRARY: Code = Code::E403;

    /// The whole table, written out. Each row is `(class, what it forbids)`; anything absent
    /// from a row must be permitted at that class.
    const TABLE: &[(ConformanceClass, &[Code])] = &[
        (ConformanceClass::Read, &[STRUCTURAL]),
        (ConformanceClass::Consume, &[STRUCTURAL, EPISTEMIC]),
        (ConformanceClass::Produce, &[STRUCTURAL, EPISTEMIC, SHAPE]),
        (ConformanceClass::Merge, &[STRUCTURAL, EPISTEMIC, LIFECYCLE]),
        (
            ConformanceClass::Full,
            &[STRUCTURAL, EPISTEMIC, SHAPE, LIFECYCLE, RENDER, LIBRARY],
        ),
        (ConformanceClass::Library, &[STRUCTURAL, EPISTEMIC, LIBRARY]),
    ];

    const ALL_FAMILIES: &[Code] = &[STRUCTURAL, EPISTEMIC, SHAPE, LIFECYCLE, RENDER, LIBRARY];

    #[test]
    fn each_class_forbids_exactly_its_row() {
        for (class, forbidden) in TABLE {
            for code in ALL_FAMILIES {
                let want = forbidden.contains(code);
                assert_eq!(
                    class.forbids(*code),
                    want,
                    "{class:?} and {code:?}: expected forbids = {want}"
                );
            }
        }
    }

    /// The property the table exists to express, stated separately so it cannot be lost in a
    /// refactor of the rows above.
    /// C-Library branches the same way C-Merge does, and the branch is the claim: a store
    /// with a shape error is perfectly readable as a library, and a store with a malformed tid
    /// is perfectly producible from. Collapsing either into the other would turn the table
    /// into a ladder, which it has never been.
    #[test]
    fn library_is_a_branch_and_not_a_rung() {
        assert!(!ConformanceClass::Library.forbids(SHAPE));
        assert!(!ConformanceClass::Library.forbids(LIFECYCLE));
        assert!(!ConformanceClass::Library.forbids(RENDER));
        assert!(!ConformanceClass::Produce.forbids(LIBRARY));
        assert!(!ConformanceClass::Merge.forbids(LIBRARY));
        assert!(ConformanceClass::Full.forbids(LIBRARY));
    }

    /// `SMY-E410` is a **shape** code, not a library one, and the placement is the claim.
    ///
    /// A-13 gives C-Produce "write only well-formed EDTF", so a store carrying a malformed
    /// date was not produced conformantly. C-Library's obligation is to derive effective time
    /// and report contested subjects, and it can do that with one unreadable date in the
    /// store — the date is reported and skipped. So the code blocks producing and does not
    /// block reading as a library, which is the same shape as every other row in this table.
    #[test]
    fn a_malformed_date_blocks_producing_and_not_reading_as_a_library() {
        assert!(ConformanceClass::Produce.forbids(Code::E410));
        assert!(ConformanceClass::Full.forbids(Code::E410));
        assert!(!ConformanceClass::Library.forbids(Code::E410));
        assert!(!ConformanceClass::Read.forbids(Code::E410));
        assert!(!ConformanceClass::Merge.forbids(Code::E410));
        // And the warnings rule E reports block nothing at all: a contested subject is a fact
        // about a corpus, not a defect in it.
        for code in [Code::W411, Code::W412, Code::W413, Code::W449] {
            for class in ConformanceClass::ALL {
                assert!(
                    !class.forbids(code),
                    "{class} must not be blocked by {code}"
                );
            }
        }
    }

    /// The family, written out. Four codes and one of them is `SMY-E452`, which §4.3.3's list
    /// omits; the omission is the thing worth pinning, because a store whose log holds text is
    /// exactly what C-Library must not accept. `SMY-E402` is outside the family on purpose: a
    /// licence refusing to let text travel describes a correct store.
    #[test]
    fn the_library_family_is_four_codes() {
        for code in [Code::E401, Code::E403, Code::E446, Code::E452] {
            assert!(
                ConformanceClass::Library.forbids(code),
                "{code} must block C-Library"
            );
        }
        assert!(
            !ConformanceClass::Library.forbids(Code::E402),
            "a licence that refuses carry is a correct store"
        );
        assert!(
            !ConformanceClass::Library.forbids(Code::W418),
            "a fork is a warning about a corpus, not a store that cannot be read"
        );
    }

    #[test]
    fn merge_is_not_produce_and_neither_subsumes_the_other() {
        assert!(
            !ConformanceClass::Merge.forbids(SHAPE),
            "a shape error must not block merging; C-Merge is not above C-Produce"
        );
        assert!(
            !ConformanceClass::Produce.forbids(LIFECYCLE),
            "a lifecycle error must not block producing; C-Produce is not above C-Merge"
        );
        assert!(
            ConformanceClass::Full.forbids(SHAPE) && ConformanceClass::Full.forbids(LIFECYCLE),
            "C-Full is the one that is above both"
        );
    }

    /// The control. If `forbids` returned `true` for everything the rows above would pass in
    /// one direction only, and this catches the other.
    #[test]
    fn a_class_permits_something() {
        assert!(!ConformanceClass::Read.forbids(EPISTEMIC));
        assert!(!ConformanceClass::Read.forbids(RENDER));
        assert!(!ConformanceClass::Consume.forbids(SHAPE));
        // And a code in no family at all is forbidden by nobody.
        assert!(!ConformanceClass::Full.forbids(Code::W010));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smysl_core::{KernelType, Record, Status, UnitCoreBuilder, View, ViewId};
    use smysl_graph::Store;

    fn claim(gist: &str) -> Record {
        Record::Unit(
            UnitCoreBuilder::new(KernelType::Claim, gist, Status::Speculative)
                .build()
                .unwrap(),
        )
    }

    #[test]
    fn six_conformance_classes_with_stable_names() {
        assert_eq!(ConformanceClass::ALL.len(), 6);
        assert_eq!(ConformanceClass::Read.to_string(), "C-Read");
        assert_eq!(ConformanceClass::Full.to_string(), "C-Full");
        for c in ConformanceClass::ALL {
            assert!(c.as_str().starts_with("C-"));
            assert!(c.requires_read());
            assert_eq!(ConformanceClass::parse(c.as_str()), Some(*c));
        }
        assert_eq!(
            ConformanceClass::parse("c-full"),
            Some(ConformanceClass::Full)
        );
        assert_eq!(ConformanceClass::parse("C-Nonsense"), None);
    }

    #[test]
    fn thirteen_passes_numbered_as_in_section_17() {
        // Thirteen as of TX-P3 step 3, with `time`. The number is the position, so a variant
        // inserted mid-enum would renumber every pass after it and change what `--pass 7`
        // means in a report somebody has already read; appending is why `Time` is last.
        assert_eq!(Pass::ALL.len(), 13);
        for (i, p) in Pass::ALL.iter().enumerate() {
            assert_eq!(p.number() as usize, i + 1);
            assert_eq!(Pass::parse(p.as_str()), Some(*p));
        }
    }

    /// A pass that has not landed reports itself unavailable rather than passing
    /// silently, which is the difference between "checked and clean" and "not checked".
    #[test]
    fn only_the_landed_passes_are_implemented() {
        let implemented: Vec<&str> = Pass::ALL
            .iter()
            .filter(|p| p.is_implemented())
            .map(|p| p.as_str())
            .collect();
        // `time` is here only under the `text` feature, because rule E's engine lives in
        // `smysl-text`. Asserted both ways rather than only the one this build has: a feature
        // that silently dropped a pass from `IMPLEMENTED` would make `check` report "clean"
        // for a store it had not looked at.
        let mut want = vec![
            "integrity",
            "shape",
            "closure",
            "granularity",
            "epistemics",
            "trust",
            "extension",
            "commitment",
            "library",
        ];
        if cfg!(feature = "text") {
            want.push("time");
        }
        assert_eq!(implemented, want);
        assert!(
            !Pass::Retraction.is_implemented(),
            "lands with merge in SM-P6"
        );
        assert!(
            !Pass::Hashes.is_implemented(),
            "hash verification belongs to the store, via Store::verify_against"
        );
    }

    #[test]
    fn a_clean_store_produces_an_empty_report() {
        let store = Store::from_records(vec![claim("p95 auth latency tripled")]);
        let r = check(&store, CheckOptions::default());
        assert!(r.is_empty(), "{r}");
        assert!(r.fail_on(Severity::Warn).is_ok());
    }

    /// The pipeline must not short-circuit: a store with defects in several passes
    /// reports all of them in one run.
    #[test]
    fn every_pass_runs_whatever_the_earlier_ones_found() {
        let dangling =
            UnitCoreBuilder::new(KernelType::Claim, "x".repeat(200), Status::Speculative)
                .deps([Uid::from_bytes([9; 32])])
                .body("- one\n- two")
                .build()
                .unwrap();
        let store = Store::from_records(vec![Record::Unit(dangling)]);
        let r = check(&store, CheckOptions::default());

        assert_eq!(r.count(Code::E060), 1, "pass 2 ran");
        assert_eq!(r.count(Code::E022), 1, "pass 3 ran");
        assert_eq!(r.count(Code::E040), 1, "pass 5 ran");
        assert_eq!(r.count(Code::W041), 1, "pass 5 ran twice");
    }

    #[test]
    fn passes_can_be_selected_individually() {
        let bad = UnitCoreBuilder::new(KernelType::Claim, "x".repeat(200), Status::Speculative)
            .deps([Uid::from_bytes([9; 32])])
            .build()
            .unwrap();
        let store = Store::from_records(vec![Record::Unit(bad)]);

        let only_shape = check(&store, CheckOptions::default().only([Pass::Shape]));
        assert_eq!(only_shape.count(Code::E022), 1);
        assert_eq!(only_shape.count(Code::E060), 0);

        let only_integrity = check(&store, CheckOptions::default().only([Pass::Integrity]));
        assert_eq!(only_integrity.count(Code::E060), 1);
        assert_eq!(only_integrity.count(Code::E022), 0);
    }

    /// Selecting a pass that has not landed must not silently report clean.
    #[test]
    fn selecting_an_unimplemented_pass_runs_nothing() {
        let store = Store::from_records(vec![claim("a claim")]);
        let r = check(&store, CheckOptions::default().only([Pass::Epistemics]));
        assert!(r.is_empty());
    }

    #[test]
    fn the_granularity_comes_from_the_view_when_not_given() {
        let body = "x".repeat(400); // 100 tokens: inside `default`, outside `fine`
        let core = UnitCoreBuilder::new(KernelType::Claim, "a claim", Status::Speculative)
            .body(body)
            .build()
            .unwrap();
        let view = View::new(ViewId::new("v/x").unwrap(), "i")
            .with_granularity(GranularityProfile::fine());
        let store = Store::from_records(vec![Record::Unit(core), Record::View(view)]);

        assert_eq!(
            check(&store, CheckOptions::default()).count(Code::W041),
            1,
            "the view's profile should apply"
        );
        assert_eq!(
            check(
                &store,
                CheckOptions::default().with_granularity(GranularityProfile::standard())
            )
            .count(Code::W041),
            0,
            "an explicit profile should override the view"
        );
    }

    #[test]
    fn the_report_is_sorted_and_therefore_reproducible() {
        let bad = UnitCoreBuilder::new(KernelType::Claim, "x".repeat(200), Status::Speculative)
            .deps([Uid::from_bytes([9; 32])])
            .build()
            .unwrap();
        let store = Store::from_records(vec![Record::Unit(bad)]);
        let a = check(&store, CheckOptions::default());
        let b = check(&store, CheckOptions::default());
        assert_eq!(a.diagnostics, b.diagnostics);
    }

    #[test]
    fn fail_on_projects_the_report_into_a_result() {
        let bad = UnitCoreBuilder::new(KernelType::Claim, "a claim", Status::Speculative)
            .deps([Uid::from_bytes([9; 32])])
            .build()
            .unwrap();
        let store = Store::from_records(vec![Record::Unit(bad)]);
        assert!(check_and_fail_on(&store, CheckOptions::default(), Severity::Error).is_err());

        let clean = Store::from_records(vec![claim("a claim")]);
        assert!(check_and_fail_on(&clean, CheckOptions::default(), Severity::Warn).is_ok());
    }

    /// The two halves of the anti-laundering guarantee run in the same pass list, and a
    /// store can violate both at once.
    #[test]
    fn rules_m_and_t_both_run() {
        use smysl_core::{
            canonical_uid, AgentId, Attestation, Hlc, Op, Rung, SourceKind, SourceRef, Status,
        };
        let guess = UnitCoreBuilder::new(KernelType::Hypothesis, "a guess", Status::Speculative)
            .build()
            .unwrap();
        let ug = canonical_uid(&guess);
        let promoted = UnitCoreBuilder::new(KernelType::Claim, "promoted", Status::Derived)
            .grounds([ug])
            .build()
            .unwrap();
        let up = canonical_uid(&promoted);
        let ag = AgentId::new("model:openai/gpt").unwrap();

        let store = Store::from_records(vec![
            Record::Unit(guess),
            Record::Unit(promoted),
            Record::Attestation(Attestation::new(
                up,
                ag.clone(),
                Op::Authored,
                Rung::Model,
                Hlc::zero(ag),
            )),
        ]);
        let r = check(&store, CheckOptions::default());
        assert_eq!(r.count(Code::E030), 1, "rule M: derived on speculative");
        assert_eq!(
            r.count(Code::E033),
            1,
            "rule T: a model cannot claim derived"
        );
        let _ = SourceRef::new(SourceKind::Doc, "x");
    }

    #[test]
    fn conformance_verdicts_differ_by_class() {
        use smysl_core::{canonical_uid, Status};
        let guess = UnitCoreBuilder::new(KernelType::Hypothesis, "a guess", Status::Speculative)
            .build()
            .unwrap();
        let ug = canonical_uid(&guess);
        let promoted = UnitCoreBuilder::new(KernelType::Claim, "promoted", Status::Derived)
            .grounds([ug])
            .build()
            .unwrap();
        let store = Store::from_records(vec![Record::Unit(guess), Record::Unit(promoted)]);
        let report = check(&store, CheckOptions::default());

        // A rule M violation does not stop a reader parsing, but it does stop a consumer
        // promising rules M and R.
        assert!(conformance(&report, ConformanceClass::Read).passed);
        let consume = conformance(&report, ConformanceClass::Consume);
        assert!(!consume.passed);
        assert_eq!(consume.blocking, vec![Code::E030]);
        assert!(!conformance(&report, ConformanceClass::Full).passed);
    }

    #[test]
    fn a_clean_store_conforms_at_every_class() {
        let store = Store::from_records(vec![claim("a claim")]);
        let report = check(&store, CheckOptions::default());
        for c in ConformanceClass::ALL {
            let v = conformance(&report, *c);
            assert!(v.passed, "{v}");
            assert_eq!(v.to_string(), format!("{c}: pass"));
        }
    }

    /// A dangling reference blocks every class, because nothing can be done with a store
    /// whose references do not resolve.
    #[test]
    fn a_structural_defect_blocks_every_class() {
        let bad = UnitCoreBuilder::new(KernelType::Claim, "a claim", Status::Speculative)
            .deps([Uid::from_bytes([9; 32])])
            .build()
            .unwrap();
        let store = Store::from_records(vec![Record::Unit(bad)]);
        let report = check(&store, CheckOptions::default());
        for c in ConformanceClass::ALL {
            assert!(!conformance(&report, *c).passed, "{c}");
        }
    }

    /// Warnings never block: degraded fidelity is a fact about a consumer, not a defect
    /// in the store.
    #[test]
    fn warnings_do_not_block_conformance() {
        use smysl_core::SchemaId;
        let store = Store::from_records(vec![Record::Unit(
            UnitCoreBuilder::new(
                SchemaId::parse("x.sre/incident").unwrap(),
                "an incident",
                Status::Speculative,
            )
            .build()
            .unwrap(),
        )]);
        let report = check(
            &store,
            CheckOptions::default().as_consumer(ConsumerProfile::default()),
        );
        assert_eq!(report.count(Code::W010), 1);
        assert!(conformance(&report, ConformanceClass::Full).passed);
    }

    /// Mixed granularity is legal (D-5), so it is reported as a distribution rather than
    /// as a defect.
    #[test]
    fn the_granularity_distribution_is_reported_not_rejected() {
        let store = Store::from_records(vec![
            Record::View(
                View::new(ViewId::new("v/a").unwrap(), "a")
                    .with_granularity(GranularityProfile::fine()),
            ),
            Record::View(
                View::new(ViewId::new("v/b").unwrap(), "b")
                    .with_granularity(GranularityProfile::coarse()),
            ),
        ]);
        let d = granularity_distribution(&store);
        assert_eq!(d.get("fine"), Some(&1));
        assert_eq!(d.get("coarse"), Some(&1));
        assert!(check(&store, CheckOptions::default()).is_empty());
    }
}

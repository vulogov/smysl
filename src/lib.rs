//! `smysl` - an AI<->AI<->Human data interchange format, library, and CLI.
//!
//! The library is the product; the CLI is its first consumer (principle P8). Rule A
//! holds throughout: no CLI capability may be unreachable from here, and no code path may
//! be CLI-only.
//!
//! # Feature shape
//!
//! With `default-features = false` this crate is a fully synchronous library with no
//! async runtime, no HTTP client, and no argument parser in its dependency tree
//! (rule B, verified by `xtask check-purity` in CI). Model access is opt-in behind
//! `local` or `remote`.
//!
//! # Guarantees to embedders (§12.3)
//!
//! - **A1** No panics on untrusted input.
//! - **A2** No global state, no implicit I/O. A meter the caller installs for a scope
//!   ([`perf::observe`]) is the caller's, on that thread, for that closure: not global state.
//! - **A3** No hidden async - only `smysl-provider` needs a runtime.
//! - **A4** Typed, `#[non_exhaustive]` errors.
//! - **A5** Determinism is part of the API: making `pack`, `merge`, `derive_thread`,
//!   `salience`, or `render` non-reproducible is a breaking change regardless of
//!   signature.
//! - **A6** No hidden allocation cliffs.
//!
//! # Build status
//!
//! This is SM-P1 (deterministic codec). The public surface below grows phase by phase
//! toward the full contract of §12.2; each phase stabilises its library API before the
//! matching CLI subcommand is wired to it.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

// ---- core: identifiers, kernel types, codec, identity ----------------------
/// Every error this crate can raise, in one enum, with the CLI's exit code attached.
///
/// Exported as `AnyError` rather than `Error`, which is what it is called in `smysl-core`.
/// Inside a crate that name is idiomatic; through a facade that flattens eleven error types
/// into one namespace it is not — `Error` sitting beside `CodecError` and `ParseError` reads
/// as a twelfth sibling rather than as the enum that wraps the other eleven.
pub use smysl_core::Error as AnyError;
// What this crate promises, and what it merely exposes.
//
// `Documentation/API_CONTRACT.md` has the reasoning; the short version belongs here, because a
// consumer reads the crate and not the repository.
//
// **Contract.** The kernel vocabulary — `Uid`, `UnitCore`, `Status`, `RelKind`, `Record` and
// their neighbours — and the twelve operations over it: `parse_surface`, `write_surface`,
// `to_cbor`, `from_cbor`, `canonical_uid`, `check`, `pack`, `merge`, `salience`,
// `derive_thread`, `trace`, `compact`. Their errors, inputs and outputs go with them. These
// are the format, three other implementations model them, and guarantee A5 already promises
// something stronger than semver about the operations: making one non-reproducible is
// breaking whatever the signature says.
//
// **A seam, not a promise.** The provider machinery (`ProviderConfig`, `Request`,
// `Completion`, `Usage`, `StructuredMode`, `Capabilities`), and render and retrieval (`Bm25`,
// `Hybrid`, `Semantic`, `EmbedModel`, `Query`, `Hit`, `Retriever`). These are public because
// the contract needs them, not because anyone designed them to be built on — `Hybrid` changed
// shape twice inside 0.7 alone. Build on them by all means; expect them to move, and pin a
// version if that matters.
//
// The distinction is not enforced by anything. It is stated so that a consumer who relies on
// the second group has been told, rather than finding out at an upgrade.

pub use smysl_core::surface;
pub use smysl_core::surface::{parse_surface, write_surface, ParseOutcome, WriteContext};
pub use smysl_core::{
    canonical_uid, format_version_supported, from_cbor, from_cbor_seq, hash_bytes, json_escape,
    kernel_major, quantise, to_cbor, to_cbor_seq, tokens, unit_core_bytes, verify, Admission,
    AgentId, AgentKind, Attestation, Code, CodecError, Commit, Commitment, Contention,
    ContentionId, ContentionStatus, Date, DecError, Decimal, Detected, DetectionKind, Diagnostic,
    DropReason, ExitCode, Extra, Fidelity, GranularityProfile, Group, Hlc, IdError, IntegrityError,
    KernelType, Label, LabelBinding, LangTag, Lod, NonDetReason, Op, Optimality, PackInfo,
    PackMode, ParseError, ProfileEstimator, Record, RelKind, Relation, Report, Resolution,
    ResolutionTarget, Role, Rung, SchemaDecl, SchemaId, Severity, ShapeError, SourceKind,
    SourcePolicy, SourceRef, Span, Status, Step, Subject, Thread, ThreadId, ThreadSchema,
    TokenEstimator, Uid, UidPrefix, Unit, UnitCore, UnitCoreBuilder, View, ViewId, Withdrawal,
    FORMAT_VERSIONS_SUPPORTED, FORMAT_VERSION_DEFAULT, KERNEL_MAJOR, KERNEL_SCHEMA,
};

/// The library records, and the four identities over them (RFC SMYSL-2.4, TX-P1).
///
/// Unconditional, where [`text`] is behind a feature, and the line between them is the line
/// the RFC draws: a manifest, a part text and a reading are *the format*, decoded by the
/// envelope and held by a `Store` in any build, while reading a file into them needs a reader.
///
/// Step 1 added these types and nothing re-exported them, which made `Record::Manifest`'s
/// payload unnameable through this crate: a consumer could match the variant and not write
/// down what it had. Found in step 5, when a test in this repository had to reach past the
/// facade to the crate that defines them — the clearest possible statement that rule A was
/// not being met.
///
/// `Redaction` (TX-P2 step 4) and the dating types (TX-P3 step 1) are here for the same
/// reason, and the second omission was found by looking rather than by tripping over it: every
/// variant of `Record` has a payload, and a variant whose payload cannot be named is a variant
/// a consumer can only count.
pub use smysl_core::ids::{Did, Mid, Rdid, Tid};
pub use smysl_core::types::{
    Allen, Axis, Calendar, Carry, Dating, DatingTarget, DatingValue, Manifest, ParentKind,
    PartEntry, PartReading, PartResolver, PartText, Redaction, Resolved,
};

/// EDTF — the date syntax `source.published` and a dating's absolute value carry (A-2.3).
///
/// A module rather than a handful of names, because it is a parser with an AST: `Edtf`, the
/// `Date` and `DateTime` it holds, `Year`, `Part`, `Qualifier`, `Zone` and `End`. `Date` would
/// collide with the kernel's own `Date` — the `YYYY-MM-DD` of `source.captured` — if it were
/// re-exported flat, and the two are genuinely different things: one is a calendar day, the
/// other is what a source said about when something happened.
pub use smysl_core::edtf;

/// The registered extension schemas (spec §5.1, RFC SMYSL-2.3 A-11).
///
/// A module rather than flat names, for the reason `edtf` is one: `text::ID`, `text::FIELDS` and
/// `text::entity` are only unambiguous under the schema they belong to, and `Field` flat beside
/// the kernel's types would read as a kernel concept, which is the one thing A-11 says a
/// registered schema is not.
pub use smysl_core::schemas;

/// Schema evolution: FC-9 decoding, schema sets, revision inference and the lens engine (RFC
/// SMYSL-2.5 §3.8–§3.10, TX-P12). A module beside `schemas`: that one holds the declarations
/// this build registers, this one reads any declaration a store holds.
pub use smysl_core::schema;

// ---- check ----------------------------------------------------------------
/// A store's check kept as derived state, so a batch is checked against it (AC-8).
pub use smysl_check::incremental;
pub use smysl_check::{
    check, check_and_fail_on, conformance, fidelity, granularity_distribution, CheckOptions,
    ConformanceClass, ConformanceVerdict, ConsumerProfile, FidelityReport, Pass,
};

// ---- pack -----------------------------------------------------------------
pub use smysl_pack::{
    pack, verify as verify_pack, Constraints, Estimator, Pack, PackError, PackRequest, Reason,
    Selection, Violation,
};

// ---- thread ---------------------------------------------------------------
// `Role` and `ThreadSchema` are wire format and come from the kernel above.
pub use smysl_thread::definition as schema_definition;
pub use smysl_thread::{
    derivable, derive_thread, role_weight, role_weights, salience_seed, satisfies_rule_l,
    DeriveOptions, DeriveReport, Matcher, SchemaDef,
};

// ---- render ---------------------------------------------------------------
pub use smysl_render::{
    build as build_ir, emit as emit_artifact, Artifact, Backend, Block, BuildOptions, Connectives,
    Contentions, Ir, LodPlan, Note, NoteKind, Person, Profile, Provenance, Register, RenderError,
    RenderMeta, Show, StatusDisplay, Target, Verbosity,
};

// ---- graph ----------------------------------------------------------------
pub use smysl_graph::compact::{compact, Compacted};
pub use smysl_graph::relink::{relink, supersession_heads, Relinked};
pub use smysl_graph::{
    closure, cycles, dependents, dependents_via, diff, effective_status, hop_diff, label_bindings,
    label_index, labels_of, membership, merge, plan_retraction, plan_retraction_admitted,
    rebuttals_of, resolve_label, rests_on, reverse_closure, review, review_with, salience, topo,
    trace, trace_via, view_roots, withdrawal_authorised, Adjacency, AgentActivity, AnyStore,
    AppendReport, AttestationAdmission, BundleReport, Cached, DetectionContext, Edge, EdgeKind,
    EdgeSet, EffectiveStatus, Entry, HopDiff, HotKind, HotRecords, Index, IndexError, LabelError,
    Lineage, LineageNode, MergeError, MergeOptions, MergeReport, NodeId, OpenReport, Overlay,
    RecipeChange, RecipeChangeKind, RetractionAuthority, RetractionPlan, RetractionPolicy,
    ReviewItem, ReviewOptions, ReviewSubject, SalienceReport, SalienceRequest, SalienceTerms,
    SalienceWeights, Scratch, Store, StoreDiff, StoreLibrary, StoreOptions, StoreRead, StoreWrite,
    SupersessionPolicy, TopoOrder, TraceKind, UnknownRecords, Via,
};

/// Proposition classes (SMYSL-2.3 A-12.4, SMYSL-2.4 §3.6).
///
/// `strict` is the one policy whose answer is normative, because the number of classes is the
/// number of propositions, and every corpus measure is divided by it. Re-exported as a module
/// rather than flattened: `Policy` and `Class` are common words, and `proposition::Policy` beside
/// `part::Policy` is the pair that would otherwise need renaming.
///
/// It lives in `smysl-graph` and not in `smysl-text`, where SMYSL-2.4's tree puts the engines
/// that propose the edges — counting the classes needs only a `Store`, and `smysl-check` has to
/// reach it: `C-Library` is obliged to derive `strict` classes and may not depend on
/// `smysl-text`.
pub use smysl_graph::proposition;
/// The unit store on disk (SMYSL-2.8 §3.5): `RedbStore`, a `StoreRead` whose cores stay in the
/// log until asked for, and its options. Feature `store-redb`.
#[cfg(feature = "store-redb")]
pub use smysl_graph::redb;

// ---- retrieve -------------------------------------------------------------
// Pure, and deliberately so: the default engine is BM25 with one transitive dependency, no
// model and no runtime, so retrieval is a bit-reproducible function of the store and the
// query. `Retriever` is the seam an impure semantic backend would sit behind.
/// The analyzer and postings seams (1.10, SMYSL-2.4 §4.3.5).
///
/// Re-exported because `find --analyzer` is the command that names an analyzer and `find
/// --library` is the command that scores a table it did not build — rule A says both reach them
/// through here. `analyze` comes as a module: its `ID_PLAIN` would be a second `ID_PLAIN` beside
/// `smysl_text::analyze`'s, and the two name different analyses.
pub use smysl_retrieve::{analyze as retrieve_analyze, Analyze, Bm25View, MemPostings, Postings};
pub use smysl_retrieve::{
    fold_suffix, tokenize as retrieve_tokenize, Bm25, Hit, PayloadFilter, Query, Retriever,
    Tokenizer,
};

// ---- semantic retrieval (feature-gated) -----------------------------------
// Impure, and outside the pure crates on purpose: it needs a model, and a model is something
// outside the format deciding the answer. Same tier as the providers, for the same reason.
#[cfg(feature = "semantic")]
pub use smysl_embed::{Hybrid, Model as EmbedModel, Semantic};
// S1 (TX-P10 step 3): a transformer encoder, its pooling and the vector cache. `Encoder` is
// renamed as S0's `Model` is, so neither reads as the only one.
#[cfg(feature = "semantic-candle")]
pub use smysl_embed_candle::{
    CandleSemantic, Encoder as CandleEncoder, Error as CandleError, Pooling, TextRole, VectorCache,
};

// ---- ingest / providers (feature-gated) -----------------------------------
#[cfg(feature = "stage")]
pub use smysl_ingest::ceiling::ceiling;
#[cfg(feature = "ingest")]
pub use smysl_ingest::path::choose as choose_ingest_path;
#[cfg(feature = "stage")]
pub use smysl_ingest::recipe::short as recipe_short;
#[cfg(feature = "ingest")]
pub use smysl_ingest::{
    attest, AttestOptions, AttestReport, IngestOptions, IngestPath, IngestReport, Ingestor,
    Judgement, LangPolicy, PivotLang, What, DEFAULT_REPAIR_ATTEMPTS,
};
// Consensus extraction (§3.4). `Passes` is `IngestOptions::with_passes`'s argument, so without
// it the option is set-able only by a caller who depends on `smysl-ingest` directly — the rule A
// violation the `import` block below records. `Agreement` is what `IngestReport` hands back,
// and the module itself for `consensus::agreement`, which a caller measuring GE-T2 over a
// corpus it already extracted needs and no ingest run can give it.
#[cfg(feature = "ingest")]
pub use smysl_ingest::{consensus, Agreement, Passes};
// Windowing and span attachment (§3.4, TX-P5 step 3). The module rather than its items: a
// caller does not pick one of these out — windowing produces the `TextWindow` that attachment
// consumes, and the two are used together or not at all. Gated on both features because that
// is what the code needs: `ingest` for the crate and `text` for the library layer a window is
// cut from.
#[cfg(all(feature = "ingest", feature = "text"))]
pub use smysl_ingest::text as ingest_text;
// The text ingest itself (§4.2, TX-P5 step 4). Rule A: `smysl ingest --text` is built out of
// these four names and nothing else, so a library consumer can do what the CLI does.
#[cfg(all(feature = "ingest", feature = "text"))]
pub use smysl_ingest::text::{Target as TextTarget, TextIngest, TextReport};
// Staging same-as proposals (§3.6, TX-P7 step 2). The module rather than its items, for the
// same reason `ingest_text` is: `propose` returns a `Proposals` whose fields are the thing a
// caller reads, and the engines it is given live in `text::proposition`.
#[cfg(all(feature = "ingest", feature = "text"))]
pub use smysl_ingest::same_as;
#[cfg(feature = "stage")]
pub use smysl_ingest::{migrate, stage, Attesting, Staged};
// The answer step of `ask --answer` (TX-P8 step 3). The module, for `Member`, `render` and
// `admit` beside `Ingestor::answer`: a caller builds the lines from its own dossier, and rule A
// says the CLI may not reach past the facade to do it.
#[cfg(feature = "ingest")]
pub use smysl_ingest::answer;
// `smysl import` is the only producer of `measured` units and the only unit-producing command
// that consults no model. Until 0.13 `cmd_import` reached into `smysl_ingest::import` directly
// and none of these three names was re-exported, so a consumer holding the facade could not do
// what the command does — a rule A violation that stood because nothing checked rule A.
// `Imported` is here because it is `from_csv`'s return type: without it the function is
// callable and its result unnameable.
#[cfg(feature = "stage")]
pub use smysl_ingest::import::{from_csv, ImportOptions, Imported};
// A caller's own extraction prompt and schema. Here rather than left in the hidden `prompt`
// module because the point of it is library use: a pipeline that wants its own question but
// the quote check, rule T and staging that `ingest` applies to the answer. `resolve_prompt`,
// which this replaces, was documented as a hook to override and could not be.
#[cfg(feature = "ingest")]
pub use smysl_ingest::prompt::PromptOverride;
// The quote check, for a caller that builds units itself and sends them to `stage::prepare`
// rather than through `Ingestor`. Without it the choice was reimplementing it — a second
// definition of "loose" and "absent" drifting from the first. Its normalisation is stated in
// full on `smysl_core::quote`, because it is now part of what a minor version may not change.
// Ungated since 1.3: it does no I/O, so it lives in core and needs no feature.
pub use smysl_core::quote::{
    support as quote_support, support_in as quote_support_in,
    support_in_span as quote_support_in_span, support_span as quote_support_span,
    support_span_with as quote_support_span_with, support_with as quote_support_with,
    Normaliser as QuoteNormaliser, Support as QuoteSupport, QUOTE_KEY,
};
// The script check, on the same reasoning as the quote check above and for the same caller: a
// pipeline that builds its own units still wants to know whether the model answered in the
// language it was asked in. Ungated — it is a table of code points and does no I/O.
pub use smysl_core::lang::{
    script_of, script_of_lang, verify as lang_verify, Script, Scripts, ABSENT_PERCENT, MIN_LETTERS,
};
/// The string-valued entries of a unit's payload (1.6). What `Query::with_payload` filters on, and
/// what a caller reads to answer "what kind of thing does this extension schema say this is".
pub use smysl_core::surface::payload::payload_strings;
#[cfg(feature = "providers")]
pub use smysl_provider::usage::{GroupBy, Totals};
#[cfg(feature = "providers")]
pub use smysl_provider::{
    config::ProviderConfig, map::build as build_provider, Capabilities, Completion, Ledger,
    LedgerEntry, Message, Probe, Provider, ProviderConfigFile, ProviderError, ProviderId, Registry,
    Request, StreamMsg, StructuredMode, Task, TokenCount, Usage,
};

/// The terminal browser, whole, under the feature that brings it in.
///
/// Re-exported as a module rather than name by name because the browser is one capability with
/// several entry points — `run`, `App`, `render_to_string` for testing a frame without a
/// terminal — and picking a few of them would be the same rule A gap in a smaller form. The
/// `ratatui` and `crossterm` cost stays behind `--features tui`, exactly as before.
#[cfg(feature = "tui")]
pub use smysl_tui as tui;

/// Import and export (RFC SMYSL-2.7): files into a library and the library out as a
/// collection, the index a collection describes itself with, and the checks that it round-trips.
///
/// Rule A: `lib` reaches the crate through this name and no other. A module, and not names at
/// the root, because the root already has an `ImportOptions` — `import`'s, for tabular
/// readings — and this crate's would collide with it (SMYSL-2.7 §2.8). Behind `text`, as the
/// library it writes into is.
#[cfg(feature = "text")]
pub use smysl_lib as lib;
/// Measures as derived data units (RFC SMYSL-2.6): recipes, the text-level measures T1–T7, and
/// the unit writer.
///
/// Rule A: `measure` reaches the crate through this name and no other. A module for the reason
/// `query` is one — the command needs the registry, the recipe, the text substrate and the
/// unit writer, which is most of the crate. Behind `text`: every measure this build has reads a
/// library's text.
#[cfg(feature = "text")]
pub use smysl_measure as measure;
/// The query language (RFC SMYSL-2.9) and its planner (SMYSL-2.5 §3.2), whole.
///
/// Rule A: `src/main.rs` reaches every crate through this file, and `q` needs the parser, the
/// planner, the executor, both scope implementations and the explain writers — most of the
/// crate's surface. Re-exported as a module rather than name by name for the reason `text` is.
pub use smysl_query as query;

/// `Translator` over a provider (SMYSL-2.5 §3.15, TX-P10 step 5).
///
/// The port and the check are `smysl-query`'s, which links no provider; this is the adapter,
/// here because the facade is the one crate that has both (rule A: the CLI reaches a provider
/// only through the facade). Any configured provider serves — a local Ollama model or a hosted
/// one — since the call is one `Provider::complete` and nothing about it is provider-specific.
///
/// Performance data (RFC SMYSL-11 §5): `smysl_core::perf`, and the one clock the library
/// offers for it.
///
/// ```
/// use std::sync::Arc;
/// use smysl::perf::{monotonic, observe, Recorder, Stage};
///
/// let rec = Arc::new(Recorder::new(monotonic()));
/// observe(rec.clone(), || {
///     // … the work: ingest, append, check, query …
///     smysl::perf::done(Stage::Check, 1, 0);
/// });
/// let snap = rec.snapshot();
/// assert_eq!(snap.stage(Stage::Check).map(|s| s.units), Some(1));
/// ```
///
/// In `lib.rs` rather than a file of its own, as [`translate`] is: rule A reads every other
/// file under `src/` as the CLI's.
pub mod perf {
    pub use smysl_core::perf::*;

    /// A monotonic clock for a [`Recorder`]: nanoseconds since this call. The library never
    /// reads a clock on its own (guarantee A2); this is one a caller may choose to pass in.
    pub fn monotonic() -> Clock {
        let origin = std::time::Instant::now();
        Box::new(move || u64::try_from(origin.elapsed().as_nanos()).unwrap_or(u64::MAX))
    }

    /// The job label [`to_series`] gives a program's own performance series.
    #[cfg(feature = "tel")]
    pub const JOB: &str = "smysl";

    /// A program's performance as smysl telemetry (RFC SMYSL-11 §5.4): `snapshot` read as one
    /// Prometheus scrape of [`Snapshot::to_prometheus`], taken at `now_ms` from the target
    /// `job="smysl"`, `instance=instance`, and recorded as `prom` series after `history`, as
    /// `smysl tel read` records a scrape. One series per stage and measure, a sample each.
    ///
    /// The time is the caller's (guarantee A2), and so is the store: writing the series into
    /// one is the program's choice (G4). The scrape is read by smysl's own reader, so under an
    /// observing meter it is `ingest.tel` work like any other. [`Unrecorded`] is the history of
    /// a program's first scrape; after that, the substrate it records into
    /// (`smysl::tel::scrape::SubstrateHistory`).
    #[cfg(feature = "tel")]
    pub fn to_series(
        snapshot: &Snapshot,
        now_ms: u64,
        instance: &str,
        history: &impl smysl_tel::scrape::History,
    ) -> Result<smysl_tel::scrape::Scraped, smysl_tel::scrape::ScrapeError> {
        use smysl_tel::readers::prom;
        use smysl_tel::scrape::{self, ScrapeError};
        let text = snapshot.to_prometheus();
        let read = prom::read(&text, &[("instance", instance), ("job", JOB)])
            .map_err(|e| ScrapeError::Unit(e.to_string()))?;
        let mut out = scrape::record(
            &read,
            now_ms,
            &scrape::instrument_key(JOB, instance),
            history,
        )?;
        out.measured_at("exporter", &scrape::origin_key(JOB, instance))?;
        Ok(out)
    }

    /// The history of a series nothing has recorded yet: no sample before, none live.
    #[cfg(feature = "tel")]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Unrecorded;

    #[cfg(feature = "tel")]
    impl smysl_tel::scrape::History for Unrecorded {
        fn before(
            &self,
            _series: &smysl_core::Uid,
            _t_ms: u64,
        ) -> Result<Option<smysl_series::Sample>, smysl_series::Error> {
            Ok(None)
        }

        fn live(&self, _t_ms: u64) -> Result<Vec<(smysl_core::Uid, String)>, smysl_series::Error> {
            Ok(Vec::new())
        }
    }
}

/// In `lib.rs` rather than a file of its own: rule A reads every other file under `src/` as the
/// CLI's, and this is the facade's.
#[cfg(feature = "providers")]
pub mod translate {
    use smysl_provider::{Provider, Request};
    use smysl_query::nl::{
        prompt, TranslateContext, TranslateError, Translator, PROMPT_ID, PROMPT_VERSION,
    };

    /// A translator that asks `provider` for the query, with `model` (the provider's default when
    /// empty) at temperature 0.
    pub struct ProviderTranslator<'p> {
        provider: &'p dyn Provider,
        model: String,
    }

    /// Enough for any query a question needs; a reply that runs past it is cut, fails to parse,
    /// and is refused as `SMY-E474` like any other.
    const MAX_OUTPUT: usize = 512;

    impl<'p> ProviderTranslator<'p> {
        pub fn new(provider: &'p dyn Provider, model: impl Into<String>) -> ProviderTranslator<'p> {
            let model = model.into();
            let model = if model.is_empty() {
                provider.caps().model
            } else {
                model
            };
            ProviderTranslator { provider, model }
        }

        /// The model the calls name.
        pub fn model(&self) -> &str {
            &self.model
        }
    }

    impl Translator for ProviderTranslator<'_> {
        /// BLAKE3 over the provider id, the model name and the prompt's id and version, each
        /// length-prefixed. A hosted model has no file to hash, so this names it — which is what a
        /// saved query needs to say *which* translator wrote it, and all it can honestly say.
        fn model_hash(&self) -> [u8; 32] {
            let mut b = Vec::new();
            for part in [
                "smysl/translator/1",
                self.provider.id().as_str(),
                &self.model,
                PROMPT_ID,
                &PROMPT_VERSION.to_string(),
            ] {
                b.extend_from_slice(&(part.len() as u64).to_le_bytes());
                b.extend_from_slice(part.as_bytes());
            }
            smysl_core::hash::hash_bytes(&b)
        }

        fn translate(
            &self,
            question: &str,
            ctx: &TranslateContext,
        ) -> Result<String, TranslateError> {
            let p = prompt(question, ctx);
            let request = Request::new(&self.model, p.user)
                .with_system(p.system)
                .with_max_output(MAX_OUTPUT);
            smysl_provider::complete(self.provider, &request)
                .map(|c| c.text)
                .map_err(|e| TranslateError::Provider(e.to_string()))
        }
    }
}
/// The library layer: a catalog and an object store, the readers, and everything that
/// *interprets* the records [`Manifest`] and friends describe (RFC SMYSL-2.4 §4.3.6).
///
/// A module rather than a list of names, for the reason `tui` is one: a library is one
/// capability with several entry points, and `Library` without `Locator`, `Structure` or the
/// reader registry would be rule A's gap in a smaller form.
///
/// Behind `text`, which `cli` turns on. Not in the library's default tree, deliberately: the
/// readers bring `quick-xml`, `pulldown-cmark` and `serde_json`, and the claim that a
/// `--no-default-features` build of this crate carries no serde stack is one the purity gate
/// checks. An embedder who wants to read files asks for it.
#[cfg(feature = "text")]
pub use smysl_text as text;

/// Telemetry (RFC SMYSL-3): exact JSON, canonical leaf values, profiles, the canonical diff,
/// the `k8s/1` and `zabbix/1` readers and the snapshot recorder. Behind `tel`, which `cli`
/// turns on.
#[cfg(feature = "tel")]
pub use smysl_tel as tel;

/// The series substrate (RFC SMYSL-3 §19): chunks, windows and the value in force at an
/// instant, over redb. Behind `tel`.
#[cfg(feature = "tel")]
pub use smysl_series as series;

/// The Bund2 bridge (RFC SMYSL-4): a Bund2 script over a snapshot of a store or a library, run
/// in a separate `bund2` process, sandboxed where the platform allows. Behind `bund`.
#[cfg(feature = "bund")]
pub use smysl_bund as bund;

/// The language server (RFC SMYSL-6): diagnostics for `.smy` and `.sq` documents over LSP 3.17,
/// served by `smysl lsp-server`. Behind `lsp`.
#[cfg(feature = "lsp")]
pub use smysl_lsp as lsp;

/// Detached attestation signatures (RFC SMYSL-7): Ed25519 in `COSE_Sign1`, kept beside a store,
/// verified against a key file. Pure. Behind `sign`.
#[cfg(feature = "sign")]
pub use smysl_sign as sign;

/// Benchmark workloads and their runner (RFC SMYSL-11, Part A): W-S, a seeded store, and the
/// ledger step, `check` and `pack` over it, timed by a clock the caller passes in. Pure. Behind
/// `bench`, which `cli` turns on; `smysl bench` is the command.
#[cfg(feature = "bench")]
pub use smysl_bench as bench;

/// The crate version, as a convenience for embedders recording provenance.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facade_reexports_the_diagnostic_registry() {
        // 51 as of 0.6.0: `SMY-W306` was deleted rather than emitted. It described a usage
        // threshold that does not exist and never did, and had sat "documented as
        // unreachable" for two releases — which is a holding pattern, not a decision. A code
        // nobody can trigger is worse than a missing one, because a reader waits for it.
        // 52 as of 1.3.0, with `SMY-W309`; 53 as of 1.4.0, with `SMY-W056`; 54 as of 1.6.0,
        // with `SMY-E203`; 55, 56 and 57 as of 1.7.0, with `SMY-W111`, `SMY-W057` and
        // `SMY-W058`; 58 as of 1.9.0, with `SMY-W409` — the four enumerations opened in 1.9
        // survive an unknown code, and this is how a reader hears that they met one. 1.10
        // opened the fifth, `admission`, and needed no new code for it: the warning already
        // said what it means, which is what an open enumeration costs when the first four were
        // done properly. 59 with
        // `SMY-W434`: a bundle keeps records it cannot interpret, and the sender is told. 60
        // with `SMY-W432`, the warning that has to ship a release before `lang` becomes a core
        // key, because the lint is the whole migration. 61 with `SMY-W435`: a chunk that
        // succeeded on a later attempt used to throw the earlier error away, which is the one
        // a reader needs to know the model got it wrong first. 62 with `SMY-W433`: an input
        // carrying a marker this crate sends is reported rather than assumed innocent — the
        // fence it would collide with is derived per input, so the collision is survivable, and
        // a reader still wants to know the document tried. 63 with `SMY-W025`: a granularity
        // profile may now name the estimator its bounds are counted with (F-2), and one this
        // build does not have makes `l0_max` unevaluable rather than evaluable under some
        // other count. 64 as of 1.10.0, with `SMY-W436`: `LangPolicy::Source` says a gist is
        // written in the language of its passage, and nothing checked it — the S0 spike found a
        // model answering Russian passages in English in 78.6% of its gists, staged without a
        // remark. The check is by script rather than by language, and by the passage rather than
        // by a declared tag, because `View::lang` defaults to `en` and ingest never sets it.
        // 69, also 1.10.0, with the library's first five: `SMY-E401`, `SMY-E402`, `SMY-E440`,
        // `SMY-E445` and `SMY-E446`, raised by `smysl-text` (RFC SMYSL-2.4, TX-P1 step 2).
        // Five of that RFC's twelve allocations, because these are the five this build can
        // trigger — the rest arrive with the readers, the ingest path and the check pass that
        // raise them. 70 with `SMY-E452`, which TX-P1 step 4 made raisable: a log offered a
        // record 15 or 18 refuses it, because text lives in the object store (OQ-39). 72 with
        // `SMY-E403` and `SMY-W418`, raised by step 5's `Library` pass. Step 5's plan named
        // four more and two of those read `SourceRef.span`, which arrives in TX-P5, so
        // `SMY-E404` and `SMY-W405` are not registered here: a code nothing can raise is the
        // one thing this count is kept for. 73 with `SMY-E450`, which TX-P2 step 3 made
        // raisable — `text append` to a pseudonymised expression with no key — and which step 2
        // deliberately left out for exactly this reason: `--pseudonymise` existed, and nothing
        // could refuse an append until there was an append. 74 with `SMY-E410`, which TX-P3
        // step 1 made raisable: `@date` and `source { published: … }` both carry EDTF text, so
        // the surface parser now has two places to meet a malformed value. The three other
        // codes that step allocates — `SMY-W411`, `SMY-W412`, `SMY-W413` — and `SMY-W449` all
        // need an interval computed from that text, and nothing computes one before step 2.
        // 76 as of step 2, with `SMY-W412` and `SMY-W413`: the time engine exists, so a live
        // dating that did not move a bound and a set of records that cannot all be true are
        // both things something can now say. They are also A-8.2's two `DetectionKind` values,
        // and `DetectionKind::code()` is total, so kind and code had to land together.
        // 78 as of step 3, with `SMY-W411` and `SMY-W449`, which the `Time` check pass raises:
        // an `observed` outside the `published` interval beside it, and an EDTF value outside
        // the millisecond range, indexed as an open bound rather than clamped. That is all of
        // RFC SMYSL-2.4's range but `SMY-E404` and `SMY-W405`, which read `source.span`.
        // 79 as of TX-P4 step 4, with `SMY-W451`: `text align` exists, so a locator an
        // alignment scheme does not cover is a finding something can make. Step 1 could not
        // have made it — there was no command that aligned two expressions, and the code would
        // have sat in the registry unraisable, which is what this count is kept for.
        // 81 as of TX-P5 step 1, with `SMY-E404` and `SMY-W405`: FC-3 gives a unit a `span` and
        // the manifest it is an offset into, so the library pass can now compare a span against
        // the part it names and a locator against the span beside it. Both were allocated in
        // TX-P1 step 5 and left unregistered on purpose — the field they read did not exist —
        // which is what this count is for.
        // 84 as of TX-P5 step 3, with `SMY-W419`, `SMY-W441` and `SMY-W447`: windowing a
        // reading and attaching a span to a quote exist, so a node named twice over, a quote
        // the window does not hold and a node too large to show at once are all findings
        // something can make. `W419` had been allocated since draft 3 with nothing behind it.
        // 87 as of TX-P5 step 4, with `SMY-E442`, `SMY-W443` and `SMY-W444`: a text ingest
        // sends a ledger digest, so a reference has a scope to be outside of; it fences the
        // digest as well as the window, so a marker inside one can be neutralised; and it
        // writes the provenance itself, so a field the answer had no business filling is
        // dropped rather than believed.
        // 88 with `SMY-W453`, raised by the pivot policy's pass: a model asked for one line per
        // unit and one line does not come back, so a unit stays in the language of its passage
        // under a recipe that says otherwise. Reported rather than left to a count, because the
        // silent version is the failure F-6's policy exists to rule out. The wrong-*language*
        // case takes no number of its own — it is `SMY-W436` measured against the language that
        // was asked for rather than the passage's.
        // 91 with `SMY-E427`, `SMY-E460` and `SMY-W510`, raised by the `sq/1` parser (TX-P6
        // step 1, RFC SMYSL-2.9): a `using` clause naming a version this build does not speak,
        // a syntax error or an unbound parameter, and a string literal that is not in NFC. The
        // last is a warning rather than an error because the grammar keeps a literal's bytes
        // exactly as written — a quote has to match a corpus byte for byte — and the hazard
        // that creates is a quote that looks right and matches nothing, which is worth saying
        // out loud rather than failing on.
        // 98 with `SMY-W464` (TX-P6 step 5): a supersession fork in scope, where the pass
        // declines to choose a head and keeps every successor.
        // 99 with `SMY-W415` (TX-P6 step 6): a unit excluded from a time-scoped result for
        // having no time on the axis asked. Draft 3 allocated it and nothing could raise it
        // until a query could name a time, and it is a count beside the answer rather than a
        // refusal because an undated unit did not fail the test — A-2.4 rule 5 makes it
        // neither early nor late, so it was never in the comparison.
        // 97 with `SMY-W463` and `SMY-E512` (TX-P6 step 4). `W463` is SMYSL-2.5's, withheld
        // until something walked a graph with a depth: a traversal that stopped at the depth
        // asked while the graph went on. `E512` is new: an operator that does not apply to the type of
        // the field it names, such as `>` on `kind`, which the grammar cannot refuse because a
        // grammar does not know a field's type.
        // 95 with `SMY-E461`, `SMY-E462`, `SMY-E466` and `SMY-E511`, raised by the planner
        // (TX-P6 step 2): a stage this build does not lower, a traversal naming a relation
        // kind nothing in scope declares, a `using` pin with no matching declaration in the
        // store, and a scope naming something the environment does not hold. The first three
        // were allocated by SMYSL-2.5 and withheld until a planner could raise them. `E421`
        // and `E422` were absent for that same reason: field resolution needs declared field
        // types, which arrive with FC-9 in TX-P12 (`E422` came with its lens engine, step 2;
        // `E421` waits for field resolution, step 3).
        // 103 with `SMY-W417`, `SMY-E468`, `SMY-E477` and `SMY-W478` (TX-P8 step 3), raised by
        // `ask`: a subject naming two entities, a question no intent rule matches, a template
        // set this build does not carry, and an answer unit grounding outside its dossier.
        // 105 with `SMY-W483` and `SMY-E489` (TX-P8 M1), raised by `smysl-measure`'s unit writer
        // and registry, which the facade does not expose until the `measure` command (M7).
        // 108 with `SMY-W408`, `SMY-E480` and `SMY-W485` (TX-P8 M2), raised by T1 and T4.
        // 109 with `SMY-E484` (TX-P8 M3), raised by T6.
        // 111 with `SMY-E481` and `SMY-E482` (TX-P9 N1), raised by A2 and A3; 112 with
        // `SMY-E407` (TX-P9 N2), raised by A8; 114 with `SMY-W487` and `SMY-W488` (TX-P9
        // N6), raised by `assess score`; 118 with `SMY-W425`, `SMY-W490`, `SMY-W495` and
        // `SMY-W497` (TX-P11 step 2), raised by `smysl-lib`'s exporter; 119 with `SMY-E494`
        // (TX-P11 step 3), raised by its `verify`; 122 with `SMY-E493`, `SMY-W496` and
        // `SMY-W423` (TX-P11 step 4), raised by its import; 123 with `SMY-W414` (TX-P11
        // step 6), raised when import drops a redacted part's text; 124 with `SMY-W498`
        // (TX-P11 step 7), raised by `--as-of`; 126 with `SMY-W428` and `SMY-E424` (TX-P11
        // step 10), raised by the surface format; 133 with `SMY-W430`, `SMY-W429` and
        // `SMY-W469` (TX-P12 step 1, FC-9 decoding) and `SMY-E470`, `SMY-E471`, `SMY-E422` and
        // `SMY-W420` (step 2, the lens engine), in a thirteenth group; 135 with `SMY-W491` and
        // `SMY-E492` (TX-P12 step 13), raised by `lib export --target-revision`; 136 with
        // `SMY-E421` (TX-P12 step 3), raised by field resolution in `sq`; 137 with `SMY-E426`
        // (step 5), raised by `schema check`; 139 with `SMY-W472` and `SMY-E473` (step 6),
        // raised by `migrate`; 140 with `SMY-W475` (step 8), raised by `pointer(…)`; 143 with
        // `SMY-W501`, `SMY-E503` and `SMY-W504` (TX-P13b step 1), raised by the redb unit
        // store, in a fourteenth group; 144 with `SMY-W500` (TX-P13c step 1), raised by a
        // union of shards when a reference waits on one not loaded; 145 with `SMY-E505` (TX-P13d),
        // raised by `lib migrate` and `lib verify --primary`; 146 with `SMY-W476` (TX-P10
        // step 3), raised by S1's vector cache; 148 with `SMY-E416` and `SMY-W467` (step 4),
        // raised by `--seed-check` and by a rerun under another model; 149 with `SMY-E474`
        // (step 5), raised by `q --from-question`; 150 with `SMY-W448` (1.14.0), raised by a
        // text ingest for a reply naming a message the expression does not hold; 151 with
        // `SMY-W454` (1.14.0, OQ-74), raised by a consensus run whose provider did not
        // reproduce at temperature 0; 152 with `SMY-W437` (1.15.0), raised by a chunk whose
        // answer came from a model other than the one its recipe names; 153 with `SMY-W438`
        // (1.15.0), raised by a span the model declined as a matter of policy; 155 with
        // `SMY-W455` and `SMY-W456` (1.15.0), an output limit spent on reasoning before any
        // answer, and a temperature set for a provider that takes none; 156 with `SMY-W457`
        // (1.16.0), an answer gist over the bound, cut to it with the claim whole in the body;
        // 158 with `SMY-E611` and `SMY-E612` (1.17, SMYSL-3 TL-P1), a derived-only contention
        // and a reserved number, raised by `check`'s extension pass; 159 with `SMY-E602` (TL-P1
        // step 2), a non-canonical `dec`, refused by `smysl_core::Decimal`'s decoder; 160 with
        // `SMY-E607` (step 3), a series or instrument unit breaking the entity-like rule; 162
        // with `SMY-W608` and `SMY-W613` (TL-P2 step 3), raised by `smysl_tel::diff`; 163 with
        // `SMY-W610` (step 5), a profile changed within one snapshot chain; 166 with `SMY-W614`,
        // `SMY-W615` and `SMY-W616` (TL-P4 step 1), window evidence and samples; 169 with
        // `SMY-E603`, `SMY-E604` and `SMY-W605` (step 3), rule TW and recomputation; 170 with
        // `SMY-W606` (TL-P6 step 2), rule TQ; 171 with `SMY-W609` (TL-P7 step 1), a series with
        // no origin instrument; 172 with `SMY-W617` (TL-P9 step 2), one span id held twice;
        // 176 with `SMY-E701`, `SMY-E702`, `SMY-W703` and `SMY-W704` (1.18, SMYSL-5 TI-P0),
        // information measures over telemetry, in a sixteenth group.
        assert_eq!(Code::ALL.len(), 176);
        assert_eq!(Code::E030.severity(), Severity::Error);
    }

    /// Rule A for `smysl import`, expressed as behaviour rather than as a grep.
    ///
    /// `cargo xtask check-purity` proves the CLI names no sibling crate. It cannot prove the
    /// facade can do what the CLI does — a `cmd_import` that stopped importing would satisfy
    /// it just as well. So this does the import through facade names only, which is what rule
    /// A actually promises a library consumer.
    ///
    /// Written when the gate found `cmd_import` reaching into `smysl_ingest::import` for the
    /// CSV reader. `Imported` is named deliberately: it is `from_csv`'s return type, and
    /// re-exporting the function without it would leave the result unnameable.
    #[cfg(feature = "stage")]
    #[test]
    fn the_import_capability_is_reachable_from_the_facade() {
        let agent = AgentId::new("tool:test").unwrap();
        let opts = ImportOptions::new("latency.csv", agent.clone(), Hlc::zero(agent));
        let out: Imported = from_csv("host,ms\nweb-1,12\nweb-2,31\n", &opts);

        assert_eq!(out.units.len(), 2, "one unit per row");
        assert!(!out.is_empty());
        // The attestation is the licence for `measured`, not a decoration — a unit without
        // one would not be permitted the status at all.
        assert_eq!(
            out.attestations.len(),
            out.units.len(),
            "every imported unit carries its `op: Imported` attestation"
        );
        assert!(
            out.units.iter().all(|u| u.status == Status::Measured),
            "import is the only producer of `measured`; that is what it is for"
        );
    }

    #[test]
    fn facade_reexports_version_constants() {
        // Every declared version must be accepted, not merely the first. The list grew to two
        // in 0.14 and an assertion about `[0]` would have kept passing while the second went
        // unchecked — which is the shape of gap this repository keeps finding.
        for v in FORMAT_VERSIONS_SUPPORTED {
            assert!(
                format_version_supported(v),
                "`{v}` is declared but not accepted"
            );
        }
        assert!(
            FORMAT_VERSIONS_SUPPORTED.contains(&FORMAT_VERSION_DEFAULT),
            "the version we write must be one we can read"
        );
        assert_eq!(kernel_major(KERNEL_SCHEMA), Some(KERNEL_MAJOR));
    }

    /// A tripwire, not a tautology. `VERSION` is `env!("CARGO_PKG_VERSION")`, so it cannot
    /// fail to be the cargo version — what the literal pins is *which release this is
    /// meant to be*, so a bump has to be an edit somebody made on purpose rather than
    /// something that drifted in with a dependency update. Update it when you bump the
    /// manifest, and the diff will say what you decided.
    #[test]
    fn the_crate_version_is_the_one_we_intend_to_ship() {
        assert_eq!(VERSION, "1.23.0");
    }

    /// A crate major bump MUST NOT imply a format break, and vice versa (§11). The two
    /// axes are independent, so they are asserted independently.
    #[test]
    fn crate_and_format_versions_are_independent_axes() {
        assert_ne!(VERSION, FORMAT_VERSIONS_SUPPORTED[0]);
    }

    /// The canonical consumer shape of §12.2, as far as SM-P1 reaches: build a core,
    /// hash it, encode it, read it back.
    #[test]
    fn a_unit_round_trips_through_the_facade_alone() {
        let core = UnitCoreBuilder::new(
            KernelType::Claim,
            "p95 auth latency tripled",
            Status::Speculative,
        )
        .build()
        .unwrap();
        let uid = canonical_uid(&core);
        let bytes = to_cbor(&Record::Unit(core.clone()));
        let (decoded, n) = from_cbor(&bytes).unwrap();
        assert_eq!(n, bytes.len());
        assert_eq!(decoded.as_unit(), Some(&core));
        assert!(verify(decoded.as_unit().unwrap(), &uid).is_ok());
    }
}

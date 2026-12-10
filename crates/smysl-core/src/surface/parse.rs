//! The surface parser (§15.3, Appendix A).
//!
//! **The parser never returns `Err` for a malformed record.** It emits a diagnostic with a
//! byte span and recovers to the next record start. A hard error is returned only for an
//! unparseable `@doc` header, because without it nothing downstream knows what it is
//! reading.
//!
//! That is not politeness. The ingest repair loop resends only the offending region
//! (§22.3), which requires per-span diagnostics; a fail-fast parser would force
//! whole-chunk retries and turn one bad unit into a lost chunk.
//!
//! References are authored as labels, so parsing is two-pass: collect raw units, then
//! resolve labels to uids in dependency order, because a unit's uid depends on the uids of
//! everything it points at.

use std::collections::{BTreeMap, BTreeSet};

use crate::diag::{Code, Diagnostic, Span, Subject};
use crate::error::ParseError;
use crate::hash::canonical_uid;
use crate::ids::{
    is_alias, AgentId, ContentionId, Did, Label, LangTag, Mid, Rdid, SchemaId, ThreadId, Tid, Uid,
    ViewId,
};
use crate::surface::hjson::{parse_object_prefix, HObject, HValue, Spanned};
use crate::surface::lex::{arrow_len, find_arrow, lex, Line, LineClass};
use crate::surface::payload::object_to_payload;
use crate::types::annex::SchemaDecl;
use crate::types::epistemics::{Date, SourceKind, SourcePolicy, SourceRef, Status};
use crate::types::library::{
    Allen, Axis, Calendar, Carry, Dating, DatingTarget, DatingValue, Manifest, ParentKind,
    PartEntry, Redaction,
};
use crate::types::lifecycle::{Commit, Commitment, Resolution, ResolutionTarget, Withdrawal};
use crate::types::provenance::Hlc;
use crate::types::relation::{RelKind, Relation};
use crate::types::thread::{Role, Step, Thread, ThreadSchema};
use crate::types::unit::{UnitCore, UnitCoreBuilder};
use crate::types::view::{Admission, GranularityProfile, View};
use crate::types::Record;

/// The result of parsing a surface document.
///
/// `labels` and `salience` are here rather than on the records because neither is part of
/// a unit's identity (§1.2) - but both are authored in surface syntax, so a round trip
/// would lose them if the outcome did not carry them.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ParseOutcome {
    /// The format version the document declared.
    ///
    /// Kept rather than discarded as of 0.14. §8.5 records why it had to be: the wire carries
    /// no version, a parser validated the declared one and dropped it, and `write_surface`
    /// reconstructed the header from the first supported version. With one supported version
    /// that was correct by coincidence; with two it is a relabelling bug, and a document
    /// declaring the second would be read and written back claiming to be the first.
    ///
    /// `tests/versioning.rs` was written in 0.10 to fail the moment the list grew, which is
    /// how this field came to exist.
    pub format_version: String,
    pub view: Option<View>,
    pub records: Vec<Record>,
    pub labels: BTreeMap<Label, Uid>,
    pub salience: BTreeMap<Uid, f32>,
    pub diagnostics: Vec<Diagnostic>,
    /// Records skipped by error recovery.
    pub recovered: usize,
    /// Comment lines seen and dropped.
    ///
    /// Comments are not part of any record, so nothing downstream can carry them and a
    /// re-emission cannot reproduce them. Counted so that a *writer* can say so instead of
    /// deleting a reviewer's notes in silence - the manual recommends `fmt --write` as a
    /// pre-commit habit, which makes silent loss the difference between a formatter and a
    /// hazard.
    pub comments: usize,
    /// Where each record was written, parallel to `records`: the record's byte span in the
    /// text, or `None` for one with no single place (a label binding, a manifest, the view). Empty when the outcome did not come from text. Added in 1.20 for
    /// an editor (RFC SMYSL-6): a check finding names a unit or a record, and this is how it
    /// finds its way back to a line.
    pub spans: Vec<Option<Span>>,
    /// Every reference written in the text that resolved, with its span and the uid it names:
    /// a unit's `deps` and `grounds`, a relation's ends and note, a thread's steps, a
    /// commitment's target and the view's roots. In text order within each kind. Added in 1.20
    /// with `spans` (RFC SMYSL-6), for going to a definition and finding references.
    pub refs: Vec<(Span, Uid)>,
}

/// Undo the leading-backslash escape on a body or detail line.
///
/// A line beginning `#` or `//` at column 0 is a comment wherever it sits, which is what
/// stops a note between two records from being absorbed into the previous unit's body. The
/// cost was that a body could never *start* a line with either marker — a real limitation
/// for exactly the content this format carries, since a Markdown heading and a line of C++
/// both do.
///
/// `\#`, `\//` and `\\` at column 0 are the escape. Only those three: a backslash before
/// anything else is an ordinary backslash, so prose full of Windows paths and LaTeX needs no
/// thought. `\\` is escapable because otherwise a body line starting with a literal
/// backslash could not round-trip.
fn unescape_body_line(line: &str) -> std::borrow::Cow<'_, str> {
    match line.strip_prefix('\\') {
        Some(rest) if rest.starts_with('#') || rest.starts_with("//") || rest.starts_with('\\') => {
            std::borrow::Cow::Borrowed(rest)
        }
        _ => std::borrow::Cow::Borrowed(line),
    }
}

impl Default for ParseOutcome {
    /// A parse of nothing declares what this build would write.
    ///
    /// Derived `Default` would give `format_version: ""`, which is not a version and would
    /// reach `write_doc` as an empty `@doc` header. The CBOR path builds a `ParseOutcome`
    /// this way — the wire has no version to carry — so the honest default is the one this
    /// build emits, not the absence of one.
    fn default() -> ParseOutcome {
        ParseOutcome {
            format_version: crate::FORMAT_VERSION_DEFAULT.to_string(),
            view: None,
            records: Vec::new(),
            labels: BTreeMap::new(),
            salience: BTreeMap::new(),
            diagnostics: Vec::new(),
            recovered: 0,
            comments: 0,
            spans: Vec::new(),
            refs: Vec::new(),
        }
    }
}

impl ParseOutcome {
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    pub fn units(&self) -> impl Iterator<Item = &UnitCore> {
        self.records.iter().filter_map(Record::as_unit)
    }

    /// The uid a label resolved to.
    pub fn uid_of(&self, label: &Label) -> Option<Uid> {
        self.labels.get(label).copied()
    }
}

/// A reference as authored: a label, or a full uid.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ref {
    Label(Label),
    Uid(Uid),
}

/// Where an edge's `--kind-->` opens in `from --kind--> to`.
///
/// A label may itself contain `--` (`ident` allows any run of `-`, Appendix A), so the first
/// `--` is not necessarily the arrow: `c/a--b --rebuts--> c/x` read that way names `c/a` and
/// a kind `b --rebuts`. Labels and uids hold no whitespace, so a `--` after whitespace is the
/// arrow whenever there is one, and that is how `write_surface` spells every edge; the first
/// `--` remains the reading for the unspaced `a--kind-->b`. Found by the `surface` fuzz target,
/// which wrote such a label back into an `@rel` and read a different edge.
fn arrow_open(s: &str) -> Option<usize> {
    s.match_indices("--")
        .find(|&(i, _)| s[..i].ends_with(char::is_whitespace))
        .map(|(i, _)| i)
        .or_else(|| s.find("--"))
}

fn parse_ref(s: &str) -> Option<Ref> {
    if s.starts_with("b3:") {
        return Uid::parse(s).ok().map(Ref::Uid);
    }
    Label::new(s).ok().map(Ref::Label)
}

struct RawUnit {
    label: Option<Label>,
    schema: SchemaId,
    gist: String,
    body: Option<String>,
    detail: Option<String>,
    deps: Vec<Spanned<Ref>>,
    grounds: Vec<Spanned<Ref>>,
    status: Status,
    source: Option<SourceRef>,
    payload: Option<Vec<u8>>,
    salience: Option<f32>,
    /// Core key 9 (A-1). `None` when the header did not write one *unquoted* — a quoted
    /// `"lang":` stays in the payload, which is A-10 item 2's whole content.
    lang: Option<crate::ids::LangTag>,
    span: Span,
}

struct RawRelation {
    kind: RelKind,
    from: Spanned<Ref>,
    to: Spanned<Ref>,
    weight: Option<f32>,
    note: Option<Spanned<Ref>>,
    span: Span,
}

/// What `@withdraw` or `@resolve` names, as authored.
enum RawTarget {
    /// `from --kind--> to`, resolved to a rid once every label is known.
    Edge {
        kind: RelKind,
        from: Spanned<Ref>,
        to: Spanned<Ref>,
    },
    /// A rid, written out — or a did on `@withdraw` (A-6), which is the same 32 bytes in key 0.
    Rid(Uid),
    /// A contention id (`@resolve` only).
    Contention(ContentionId),
}

struct RawLifecycle {
    withdraw: bool,
    target: RawTarget,
    agent: AgentId,
    ts: Hlc,
    /// `reason:` on a withdrawal, `note:` on a resolution.
    unit: Option<Spanned<Ref>>,
    span: Span,
}

/// `@commit <unit> { level: …, agent: …, ts: […] }` (1.7).
struct RawCommit {
    target: Spanned<Ref>,
    level: Commitment,
    agent: AgentId,
    ts: Hlc,
    note: Option<Spanned<Ref>>,
    span: Span,
}

/// `@redact <tid> { agent: …, ts: […] }` (1.10, rule Z).
///
/// Raw for one reason only: `reason` names a unit, and a unit the document declares is not
/// known by uid until the labels are resolved. The *target* needs no resolution — it is a tid,
/// which is a hash of bytes and spelled in full.
struct RawRedaction {
    tid: Tid,
    agent: AgentId,
    ts: Hlc,
    reason: Option<Spanned<Ref>>,
    span: Span,
}

/// A dating before its references are resolved (record 17).
///
/// Raw for the same reason a redaction is: `target` may be a unit the document declares and
/// `basis` always is, and neither is known by uid until the labels resolve. A tid, a mid and a
/// window need no resolution — each is spelled in full.
struct RawDating {
    target: DateTarget,
    axis: Axis,
    value: RawValue,
    basis: Option<Spanned<Ref>>,
    agent: AgentId,
    ts: Hlc,
    span: Span,
}

/// A dating's target, with a unit still spelled as the document spelled it.
///
/// Not `RawTarget`, which is what `@withdraw` and `@resolve` name — an edge, a rid or a
/// contention id. The two have no case in common, and one enum covering both would offer every
/// reader of either eight variants of which four are impossible.
enum DateTarget {
    Part(Tid),
    Manifest(Mid),
    Window { tid: Tid, from_ms: u64, to_ms: u64 },
    Unit(Spanned<Ref>),
}

/// A dating's value, with a relative target still unresolved.
enum RawValue {
    Absolute(String),
    Offset(i64),
    Relative { allen: Allen, target: DateTarget },
}

struct RawThread {
    id: ThreadId,
    schema: ThreadSchema,
    owner: AgentId,
    gist: String,
    steps: Vec<(Role, Spanned<Ref>, Option<String>)>,
    ts: Hlc,
    span: Span,
}

struct RawView {
    id: ViewId,
    roots: Vec<Spanned<Ref>>,
    threads: BTreeSet<ThreadId>,
    requires: BTreeSet<SchemaId>,
    granularity: GranularityProfile,
    intent: String,
    lang: LangTag,
}

/// Parse surface text.
pub fn parse_surface(src: &str) -> Result<ParseOutcome, ParseError> {
    parse_surface_with(src, &ParseOptions::default())
}

/// What a caller can tell the parser that the text itself does not say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseOptions {
    /// A source to give units, and how it combines with one a record already has. Applied
    /// before any unit is built, since `source` is inside the uid; see [`SourcePolicy`].
    pub source: Option<(SourceRef, SourcePolicy)>,
}

impl ParseOptions {
    pub fn with_source(mut self, source: SourceRef, policy: SourcePolicy) -> ParseOptions {
        self.source = Some((source, policy));
        self
    }
}

/// [`parse_surface`], with options.
pub fn parse_surface_with(src: &str, opts: &ParseOptions) -> Result<ParseOutcome, ParseError> {
    let mut p = Parser {
        opts: opts.clone(),
        src,
        lines: lex(src),
        i: 0,
        out: ParseOutcome::default(),
        units: Vec::new(),
        relations: Vec::new(),
        threads: Vec::new(),
        schemas: Vec::new(),
        schema_spans: Vec::new(),
        lifecycle: Vec::new(),
        commits: Vec::new(),
        redactions: Vec::new(),
        datings: Vec::new(),
        manifests: Vec::new(),
        view: None,
    };
    p.run()?;
    Ok(p.finish())
}

struct Parser<'a> {
    opts: ParseOptions,
    src: &'a str,
    lines: Vec<Line<'a>>,
    i: usize,
    out: ParseOutcome,
    units: Vec<RawUnit>,
    relations: Vec<RawRelation>,
    threads: Vec<RawThread>,
    schemas: Vec<SchemaDecl>,
    /// Where each of `schemas` was written, in the same order.
    schema_spans: Vec<Span>,
    lifecycle: Vec<RawLifecycle>,
    commits: Vec<RawCommit>,
    redactions: Vec<RawRedaction>,
    datings: Vec<RawDating>,
    manifests: Vec<Manifest>,
    view: Option<RawView>,
}

impl<'a> Parser<'a> {
    fn line(&self) -> Option<&Line<'a>> {
        self.lines.get(self.i)
    }

    fn err(&mut self, code: Code, span: Span, msg: impl Into<String>) {
        self.out
            .diagnostics
            .push(Diagnostic::at(code, span).with_message(msg));
    }

    /// Skip to the next record start, counting one recovered record.
    fn recover(&mut self) {
        self.out.recovered += 1;
        self.i += 1;
        while let Some(l) = self.line() {
            if l.class.starts_record() {
                return;
            }
            self.i += 1;
        }
    }

    fn run(&mut self) -> Result<(), ParseError> {
        while self.i < self.lines.len() {
            let l = self.lines[self.i];
            match l.class {
                LineClass::Blank => self.i += 1,
                // A comment between records carries nothing the graph can hold, so it is
                // skipped rather than diagnosed - but counted, so a writer can report that
                // re-emitting the document will not reproduce it.
                LineClass::Comment => {
                    self.out.comments += 1;
                    self.i += 1;
                }
                LineClass::DocHeader => self.doc_header()?,
                LineClass::RecordStart => {
                    if let Some(u) = self.unit() {
                        self.units.push(u);
                    }
                }
                LineClass::RelLine => {
                    if let Some(r) = self.relation() {
                        self.relations.push(r);
                    }
                    self.i += 1;
                }
                LineClass::ThreadStart => {
                    if let Some(t) = self.thread() {
                        self.threads.push(t);
                    }
                }
                LineClass::SchemaStart => {
                    let start = l.span.start;
                    if let Some(d) = self.schema_decl() {
                        self.schemas.push(d);
                        let end = self.current_offset().max(start);
                        self.schema_spans.push(Span::new(start, end));
                    }
                }
                LineClass::WithdrawStart | LineClass::ResolveStart => {
                    let withdraw = l.class == LineClass::WithdrawStart;
                    if let Some(r) = self.lifecycle_record(withdraw) {
                        self.lifecycle.push(r);
                    }
                }
                LineClass::CommitStart => {
                    if let Some(c) = self.commit_record() {
                        self.commits.push(c);
                    }
                }
                LineClass::ManifestStart => {
                    if let Some(m) = self.manifest_record() {
                        self.manifests.push(m);
                    }
                }
                LineClass::RedactStart => {
                    if let Some(r) = self.redact_record() {
                        self.redactions.push(r);
                    }
                }
                LineClass::DateStart => {
                    if let Some(d) = self.date_record() {
                        self.datings.push(d);
                    }
                }
                _ => {
                    self.err(
                        Code::E001,
                        l.span,
                        format!("stray {:?} outside a record", l.class),
                    );
                    self.recover();
                }
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // @schema
    // -----------------------------------------------------------------------

    /// `@schema <id> { version: N, types: [...], relations: [...], fields: {...}, lenses: [...] }`,
    /// a `SchemaDecl` (`fields` and `lenses` since A-10 item 4, TX-P12 step 7).
    ///
    /// The declaration `check` has always consulted for `SMY-W013` and had no surface spelling,
    /// so an extension relation written in a `.smy` file warned on every check forever — the
    /// manual called the undeclared case "the realistic one" for exactly that reason. It is a
    /// spelling for record type 8, which has been on the wire since 0.1; nothing about the
    /// encoding changes.
    ///
    /// Whether a declaration *redefines* the kernel is `check`'s to report (`SMY-E012`), not the
    /// parser's: the record is well formed, and refusing it here would hide it from the pass
    /// that explains what is wrong with it.
    fn schema_decl(&mut self) -> Option<SchemaDecl> {
        let l = self.lines[self.i];
        let rest = l.text.strip_prefix("@schema").unwrap_or("").trim_start();
        let id_txt = rest
            .split(|c: char| c.is_whitespace() || c == '{')
            .next()
            .unwrap_or("");
        let Ok(id) = SchemaId::parse(id_txt) else {
            self.err(
                Code::E001,
                l.span,
                format!(
                    "`{id_txt}` is not a schema id; a declaration names one, such as `x.code/v1`"
                ),
            );
            self.recover();
            return None;
        };
        let Ok((mut header, header_span)) = self.header_object(l) else {
            self.recover();
            return None;
        };
        self.advance_past(header_span.end.max(l.span.end));

        let mut decl = SchemaDecl::new(id, 1);
        if let Some(v) = header.take("version") {
            match v.value.as_int().and_then(|n| u32::try_from(n).ok()) {
                Some(n) => decl.version = n,
                None => {
                    self.err(Code::E001, v.span, "`version` is a non-negative integer");
                    return None;
                }
            }
        }
        if let Some(v) = header.take("types") {
            decl.types = self.strict_list(&v, "types", |s: &str| SchemaId::parse(s).ok())?;
        }
        if let Some(v) = header.take("relations") {
            decl.relations = self.strict_list(&v, "relations", |s: &str| RelKind::parse(s).ok())?;
        }
        // A-7's field table and Appendix B's lens steps, spelled with their keys as names (A-10
        // item 4), encoded here to the canonical bytes keys 4 and 5 hold.
        for (key, parse) in [
            ("fields", super::schema::parse_fields as fn(&_) -> _),
            ("lenses", super::schema::parse_lenses as fn(&_) -> _),
        ] {
            if let Some(v) = header.take(key) {
                match parse(&v) {
                    Ok(bytes) => {
                        if key == "fields" {
                            decl.payload_shape = Some(bytes);
                        } else {
                            decl.lenses = Some(bytes);
                        }
                    }
                    Err(super::schema::Bad(span, message)) => {
                        self.err(Code::E001, span, message);
                        return None;
                    }
                }
            }
        }
        // Any other key is an error rather than something to carry or skip. The likeliest
        // stray one is a misspelling — `relation:` for `relations:` — which, passed over
        // quietly, would leave the kind warning SMY-W013 under a file that visibly declares
        // it: the problem this record exists to solve.
        if let Some((k, _)) = header.iter().next() {
            self.err(
                Code::E001,
                k.span,
                format!(
                    "`@schema` has no key `{}`; it takes `version`, `types`, `relations`, \
                     `fields` and `lenses`",
                    k.value
                ),
            );
            return None;
        }
        Some(decl)
    }

    /// `@withdraw <edge> { agent, ts[, reason] }` and `@resolve <item> { agent, ts[, note] }` (1.4).
    ///
    /// The edge is `from --kind--> to`, as `@rel` writes it, or its rid; a resolution may name a
    /// contention id instead. `agent` and `ts` are required — a withdrawal or a review is an act
    /// by someone at some time, and a default for either would invent one — and, as for `@thread`,
    /// `ts` is `[wall_ms, counter]` with the agent as the clock's. Any other key is an error: the
    /// likeliest one is `note:` on a withdrawal, which, passed over, would drop the reason.
    /// `@commit <unit> { level: canonical, agent: human:vu, ts: [1726500000000, 0] }` (1.7).
    ///
    /// Its own function rather than a third arm of `lifecycle_record`: a commitment names a unit
    /// rather than an edge or a contention, and its header key is `level` rather than a reason.
    /// Threading a third case through the edge parsing would have made both harder to read.
    fn commit_record(&mut self) -> Option<RawCommit> {
        let l = self.lines[self.i];
        let rest = l.text.strip_prefix("@commit").unwrap_or("").trim_start();
        let target_txt = match rest.find('{') {
            Some(p) => rest[..p].trim(),
            None => {
                self.err(
                    Code::E001,
                    l.span,
                    "`@commit` needs a header with `level`, `agent` and `ts`",
                );
                self.recover();
                return None;
            }
        };
        // A dating, by did (A-6, OQ-73): key 0 is its 32 bytes, as `smysl commit <did>` writes
        // it. A did names no unit, so it is never a label and never resolved.
        let target = if target_txt.starts_with(Did::PREFIX) {
            match Did::parse(target_txt) {
                Ok(d) => Some(Spanned::new(Ref::Uid(d.as_uid()), l.span)),
                Err(_) => {
                    self.err(
                        Code::E001,
                        l.span,
                        format!("`{target_txt}` is not a full did"),
                    );
                    None
                }
            }
        } else {
            self.reference(target_txt, l.span)
        };
        let Some(target) = target else {
            self.recover();
            return None;
        };

        let Ok((mut header, header_span)) = self.header_object(l) else {
            self.recover();
            return None;
        };
        self.advance_past(header_span.end.max(l.span.end));

        let Some(level) = header
            .take("level")
            .and_then(|v| v.value.as_str().and_then(Commitment::parse))
        else {
            self.err(
                Code::E001,
                l.span,
                "`@commit` needs `level`: floated, drafted, committed, canonical or retconned",
            );
            return None;
        };
        let Some(agent) = header
            .take("agent")
            .and_then(|v| v.value.as_str().and_then(|s| AgentId::new(s).ok()))
        else {
            self.err(Code::E001, l.span, "`@commit` needs a valid `agent`");
            return None;
        };
        let Some(ts) = header.take("ts").and_then(|v| self.hlc(&v, &agent)) else {
            self.err(
                Code::E001,
                l.span,
                "`@commit` needs `ts: [wall_ms, counter]`",
            );
            return None;
        };
        let note = match header.take("note") {
            None => None,
            Some(v) => match v.value.as_str().and_then(parse_ref) {
                Some(r) => Some(Spanned::new(r, v.span)),
                None => {
                    self.err(Code::E001, v.span, "`note` names a unit");
                    return None;
                }
            },
        };
        if let Some((k, _)) = header.iter().next() {
            self.err(
                Code::E001,
                k.span,
                format!(
                    "`@commit` has no key `{}`; it takes `level`, `agent`, `ts` and `note`",
                    k.value
                ),
            );
            return None;
        }
        Some(RawCommit {
            target,
            level,
            agent,
            ts,
            note,
            span: l.span,
        })
    }

    fn lifecycle_record(&mut self, withdraw: bool) -> Option<RawLifecycle> {
        let l = self.lines[self.i];
        let word = if withdraw { "@withdraw" } else { "@resolve" };
        let rest = l.text.strip_prefix(word).unwrap_or("").trim_start();
        let target_txt = match rest.find('{') {
            Some(p) => rest[..p].trim(),
            None => {
                self.err(
                    Code::E001,
                    l.span,
                    format!("`{word}` needs a header with `agent` and `ts`"),
                );
                self.recover();
                return None;
            }
        };

        let target = if let Some(open) = arrow_open(target_txt) {
            let after = &target_txt[open + 2..];
            let Some(close) = after.find("-->") else {
                self.err(Code::E001, l.span, "the edge is missing `-->`");
                self.recover();
                return None;
            };
            let kind_txt = after[..close].trim();
            let kind = match RelKind::parse(kind_txt) {
                Ok(k) => k,
                Err(_) => {
                    self.err(
                        Code::W013,
                        l.span,
                        format!("unknown relation kind `{kind_txt}`"),
                    );
                    RelKind::Extension(kind_txt.to_string())
                }
            };
            let (Some(from), Some(to)) = (
                self.reference(target_txt[..open].trim(), l.span),
                self.reference(after[close + 3..].trim(), l.span),
            ) else {
                self.recover();
                return None;
            };
            RawTarget::Edge { kind, from, to }
        } else if target_txt.starts_with(Uid::PREFIX) {
            match Uid::parse(target_txt) {
                Ok(u) => RawTarget::Rid(u),
                Err(_) => {
                    self.err(
                        Code::E001,
                        l.span,
                        format!("`{target_txt}` is not a full rid"),
                    );
                    self.recover();
                    return None;
                }
            }
        } else if withdraw && target_txt.starts_with(Did::PREFIX) {
            // A withdrawal of a dating (A-6, OQ-73): key 0 is the did's 32 bytes, which is what
            // makes the dating not live. Not on `@resolve`, whose target is a contention or an
            // edge and never a dating.
            match Did::parse(target_txt) {
                Ok(d) => RawTarget::Rid(d.as_uid()),
                Err(_) => {
                    self.err(
                        Code::E001,
                        l.span,
                        format!("`{target_txt}` is not a full did"),
                    );
                    self.recover();
                    return None;
                }
            }
        } else if let (false, Ok(id)) = (withdraw, ContentionId::new(target_txt)) {
            RawTarget::Contention(id)
        } else {
            let what = if withdraw {
                "an edge, as `from --kind--> to` or its rid, or a dating by its did"
            } else {
                "a contention id, or an edge as `from --kind--> to` or its rid"
            };
            self.err(
                Code::E001,
                l.span,
                format!("`{word}` names {what}; `{target_txt}` is neither"),
            );
            self.recover();
            return None;
        };

        let Ok((mut header, header_span)) = self.header_object(l) else {
            self.recover();
            return None;
        };
        self.advance_past(header_span.end.max(l.span.end));

        let Some(agent) = header
            .take("agent")
            .and_then(|v| v.value.as_str().and_then(|s| AgentId::new(s).ok()))
        else {
            self.err(
                Code::E001,
                l.span,
                format!("`{word}` needs a valid `agent`"),
            );
            return None;
        };
        let Some(ts) = header.take("ts").and_then(|v| self.hlc(&v, &agent)) else {
            self.err(
                Code::E001,
                l.span,
                format!("`{word}` needs `ts: [wall_ms, counter]`"),
            );
            return None;
        };
        let key = if withdraw { "reason" } else { "note" };
        let unit = match header.take(key) {
            None => None,
            Some(v) => match v.value.as_str().and_then(parse_ref) {
                Some(r) => Some(Spanned::new(r, v.span)),
                None => {
                    self.err(Code::E001, v.span, format!("`{key}` names a unit"));
                    return None;
                }
            },
        };
        if let Some((k, _)) = header.iter().next() {
            self.err(
                Code::E001,
                k.span,
                format!(
                    "`{word}` has no key `{}`; it takes `agent`, `ts` and `{key}`",
                    k.value
                ),
            );
            return None;
        }
        Some(RawLifecycle {
            withdraw,
            target,
            agent,
            ts,
            unit,
            span: l.span,
        })
    }

    /// A list where every item must parse — a declaration that silently lost a relation kind
    /// would leave that kind warning `SMY-W013` while the file appears to declare it.
    fn strict_list<T>(
        &mut self,
        v: &Spanned<HValue>,
        key: &str,
        f: impl Fn(&str) -> Option<T>,
    ) -> Option<Vec<T>> {
        let Some(items) = v.value.as_array() else {
            self.err(Code::E001, v.span, format!("`{key}` must be an array"));
            return None;
        };
        let mut out = Vec::new();
        for i in items {
            match i.value.as_str().and_then(&f) {
                Some(x) => out.push(x),
                None => {
                    self.err(
                        Code::E001,
                        i.span,
                        format!("`{key}` has an entry that does not parse"),
                    );
                    return None;
                }
            }
        }
        Some(out)
    }

    // -----------------------------------------------------------------------
    // @doc
    // -----------------------------------------------------------------------

    fn doc_header(&mut self) -> Result<(), ParseError> {
        let l = self.lines[self.i];
        let rest = l.text.strip_prefix("@doc").unwrap_or("").trim_start();
        let version = rest.split_whitespace().next().unwrap_or("");
        if !crate::format_version_supported(version) {
            return Err(ParseError::UnsupportedFormatVersion {
                found: version.to_string(),
            });
        }
        // Kept, so a writer can emit what was read rather than what this build prefers.
        self.out.format_version = version.to_string();

        let (mut header, header_span) = match self.header_object(l) {
            Ok(h) => h,
            Err(()) => {
                return Err(ParseError::Syntax {
                    span: l.span,
                    message: "unparseable @doc header".into(),
                })
            }
        };

        let id = header
            .take("id")
            .and_then(|v| v.value.as_str().and_then(|s| ViewId::new(s).ok()))
            .unwrap_or_else(|| ViewId::new("v/doc").expect("a valid literal"));

        let roots = self.ref_list(&mut header, "roots");
        let threads: BTreeSet<ThreadId> = header
            .take("threads")
            .map(|v| self.id_list(&v, |s: &str| ThreadId::new(s)))
            .unwrap_or_default();
        let requires: BTreeSet<SchemaId> = header
            .take("requires")
            .map(|v| self.id_list(&v, |s: &str| SchemaId::parse(s)))
            .unwrap_or_default();

        for r in &requires {
            if let Some(major) = r.kernel_major() {
                if major != crate::KERNEL_MAJOR {
                    return Err(ParseError::UnsupportedKernelMajor {
                        found: r.as_str().to_string(),
                    });
                }
            }
        }

        let granularity = header
            .take("granularity")
            .map(|v| self.granularity(&v))
            .unwrap_or_default();
        let intent = header
            .take("intent")
            .and_then(|v| v.value.as_str().map(str::to_string))
            .unwrap_or_default();
        let lang = header
            .take("lang")
            .and_then(|v| v.value.as_str().and_then(|s| LangTag::new(s).ok()))
            .unwrap_or_default();

        self.view = Some(RawView {
            id,
            roots,
            threads,
            requires,
            granularity,
            intent,
            lang,
        });
        self.advance_past(header_span.end);
        Ok(())
    }

    fn granularity(&mut self, v: &Spanned<HValue>) -> GranularityProfile {
        let Some(o) = v.value.as_object() else {
            self.err(Code::E001, v.span, "granularity must be an object");
            return GranularityProfile::default();
        };
        let mut g = o
            .get("profile")
            .and_then(|p| p.value.as_str())
            .and_then(GranularityProfile::preset)
            .unwrap_or_default();
        if let Some(n) = o.get("l0_max").and_then(|x| x.value.as_int()) {
            g.l0_max = n.max(0) as u32;
        }
        if let Some(r) = o.get("l1_range").and_then(|x| x.value.as_array()) {
            if r.len() == 2 {
                g.l1_min = r[0].value.as_int().unwrap_or(0).max(0) as u32;
                g.l1_max = r[1].value.as_int().unwrap_or(0).max(0) as u32;
            }
        }
        if let Some(a) = o.get("admission").and_then(|x| x.value.as_str()) {
            if let Some(a) = Admission::parse(a) {
                g.admission = a;
            }
        }
        if let Some(p) = o.get("profile").and_then(|x| x.value.as_str()) {
            g.profile = p.to_string();
        }
        g
    }

    // -----------------------------------------------------------------------
    // units
    // -----------------------------------------------------------------------

    fn unit(&mut self) -> Option<RawUnit> {
        let start = self.lines[self.i];
        let after_sigil = &start.text[1..];
        let mut words = after_sigil.split_whitespace();
        let ty = words.next().unwrap_or("");
        // `parse_forward`: a bare type this build does not know becomes
        // `SchemaId::UnknownKernel` rather than a refusal, so a document written by a later
        // version parses here and re-emits unchanged. It is not silent - `check`'s extension
        // pass reports every one as `SMY-W010`, naming the type.
        //
        // This does change what a typo does. `@clai c/a { … }` used to be a hard `SMY-E001`
        // and is now a warning naming `clai`. The tool cannot tell a typo from a kernel type
        // added next year - the two are structurally identical - so it can have forward
        // compatibility or typo-as-error, not both. `--strict` restores the failure for
        // anyone who wants it, and the message is more precise than it was.
        let schema = match SchemaId::parse_forward(ty) {
            Ok(s) => s,
            Err(_) => {
                self.err(Code::E001, start.span, format!("unknown unit type `{ty}`"));
                self.recover();
                return None;
            }
        };

        // An optional label follows the type, before any `{`.
        let head_end = start
            .text
            .find('{')
            .map(|p| start.span.start + p)
            .unwrap_or(start.span.end);
        let head = &self.src[start.span.start..head_end];
        let label_word = head.split_whitespace().nth(1);
        let label = match label_word {
            None => None,
            Some(w) => match Label::new(w) {
                Ok(l) => Some(l),
                Err(_) => {
                    // The message alone said what was wrong and never what right looks like.
                    // Surface ingest sends these diagnostics verbatim as the repair turn, so a
                    // model that wrote `claim-nodejs-c-produce` was told three times that its
                    // label was malformed and not once that a label is `kind/name`; the chunk
                    // then degraded to raw prose. The rule and a concrete candidate go in the
                    // suggestion, which the repair turn carries as `[try: …]`.
                    let mut d = Diagnostic::at(Code::E001, start.span)
                        .with_message(format!("malformed label `{w}`"));
                    d = d.with_suggestion(match suggest_label(w) {
                        Some(s) => format!("{LABEL_RULE}, e.g. `{s}`"),
                        None => LABEL_RULE.to_string(),
                    });
                    self.out.diagnostics.push(d);
                    self.recover();
                    return None;
                }
            },
        };

        let (mut header, header_span) = match self.header_object(start) {
            Ok(h) => h,
            Err(()) => {
                self.recover();
                return None;
            }
        };

        let status = match header.take("status") {
            None => Status::Speculative,
            Some(v) => match v.value.as_str().and_then(Status::parse) {
                Some(s) => s,
                None => {
                    self.err(Code::E001, v.span, "unknown status");
                    self.recover();
                    return None;
                }
            },
        };

        let deps = self.ref_list(&mut header, "deps");
        let grounds = self.ref_list(&mut header, "grounds");
        // A `source` that fails to parse refuses the unit, rather than producing one without
        // it. `source` is inside the uid, so a unit built from a source the author did not
        // write is a different unit from the one the document describes — and it would carry a
        // uid nothing else refers to. The diagnostic was already emitted; what changes is that
        // it is now fatal to the unit rather than advisory.
        let source = match header.take("source") {
            None => None,
            Some(v) => match self.source(&v) {
                Some(s) => Some(s),
                // `recover` before returning, as every other refusal in this function does.
                // The record loop does not advance the cursor for a `RecordStart` — `unit` owns
                // that, and does it inside `gist_body_detail` — so bailing out before the body
                // is consumed leaves the parser on the same line forever. A malformed source
                // would hang the parser rather than reject the document.
                None => {
                    self.recover();
                    return None;
                }
            },
        };
        // Core key 9 (A-1), and the one place in the format where **quoting changes meaning**
        // (A-10 item 2): a bare `lang:` is the core key, a quoted `"lang":` is a payload key.
        // `SMY-W432` shipped a release early to say this move was coming, because a key moving
        // between two hashed places changes a unit's uid with nothing to report it.
        let lang = match header.key_span("lang") {
            Some(k) if self.src.as_bytes().get(k.start) == Some(&b'"') => None,
            Some(_) => {
                let v = header.take("lang").expect("the key is there");
                match v.value.as_str().map(crate::ids::LangTag::new) {
                    Some(Ok(tag)) => Some(tag),
                    _ => {
                        self.err(
                            Code::E001,
                            v.span,
                            "`lang` is a BCP-47 tag; write `\"lang\":` for a payload key of that \
                             name",
                        );
                        self.recover();
                        return None;
                    }
                }
            }
            None => None,
        };
        let salience = header
            .take("salience")
            .and_then(|v| v.value.as_f64())
            .map(|f| f as f32);

        let payload = object_to_payload(&header);

        // The gist MUST immediately follow the header block (§6).
        let (gist, body, detail) = match self.gist_body_detail(header_span) {
            Some(t) => t,
            None => {
                self.recover();
                return None;
            }
        };

        let span = Span::new(start.span.start, self.current_offset());
        Some(RawUnit {
            label,
            schema,
            gist,
            body,
            detail,
            deps,
            grounds,
            status,
            source,
            payload,
            salience,
            lang,
            span,
        })
    }

    /// Collect the gist, body, and detail that follow a header, leaving `self.i` on the
    /// line after them.
    fn gist_body_detail(
        &mut self,
        header_span: Span,
    ) -> Option<(String, Option<String>, Option<String>)> {
        self.advance_past(header_span.end);

        let Some(l) = self.line() else {
            self.err(Code::E021, header_span, "record ends before its gist");
            return None;
        };
        if l.class != LineClass::Gist {
            self.err(
                Code::E021,
                l.span,
                "the gist must immediately follow the header block",
            );
            return None;
        }

        let mut gist = l.gist_text().to_string();
        self.i += 1;
        // Continuation lines are indented by two spaces.
        while let Some(l) = self.line() {
            if l.class == LineClass::Text && l.text.starts_with("  ") {
                gist.push(' ');
                gist.push_str(l.text.trim());
                self.i += 1;
            } else {
                break;
            }
        }
        // Trim the assembled gist, not just test it. `~` alone followed by a continuation
        // line produced a gist with a leading space, and the writer emits `~ ` + gist while
        // the reader strips the sigil *and* the whitespace after it — so that space was
        // silently eaten on re-parse and the uid moved with it. A gist is a one-line
        // summary; surrounding whitespace was never content. Found by fuzzing.
        let gist = gist.trim().to_string();
        if gist.is_empty() {
            self.err(Code::E021, header_span, "empty gist");
            return None;
        }

        let body = self.block(false);
        let detail = if self.line().map(|l| l.class) == Some(LineClass::Separator) {
            self.i += 1;
            self.block(true)
        } else {
            None
        };
        Some((gist, body, detail))
    }

    /// Accumulate a markdown block up to the next record start, or - unless `through`
    /// is set - the next `--` separator.
    fn block(&mut self, through_separator: bool) -> Option<String> {
        let mut lines: Vec<std::borrow::Cow<'_, str>> = Vec::new();
        while let Some(l) = self.line() {
            match l.class {
                c if c.starts_record() => break,
                LineClass::Separator if !through_separator => break,
                LineClass::Gist => break,
                // Skipped, not kept and not a terminator. A body runs from the gist to the
                // next record, so a comment sitting *between* records falls inside this
                // range - keeping it made the comment become the previous unit's body,
                // which is worse than any alternative: content invented from a note, and
                // a granularity warning fired about it.
                //
                // A body line that genuinely needs to start with `#` or `//` writes `\#`
                // or `\//`, unescaped below. That escape is 0.6.0; before it, such a line
                // was a comment wherever it appeared and was silently dropped.
                LineClass::Comment => {
                    self.out.comments += 1;
                    self.i += 1;
                }
                _ => {
                    lines.push(unescape_body_line(l.text));
                    self.i += 1;
                }
            }
        }
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        while lines.first().is_some_and(|l| l.trim().is_empty()) {
            lines.remove(0);
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    /// Move to the first line that starts after `end`. A header object may span lines,
    /// so line-at-a-time advancement is not enough.
    fn advance_past(&mut self, end: usize) {
        while self.i < self.lines.len() && self.lines[self.i].span.start < end {
            self.i += 1;
        }
    }

    fn current_offset(&self) -> usize {
        self.lines
            .get(self.i.saturating_sub(1))
            .map(|l| l.span.end)
            .unwrap_or(self.src.len())
    }

    // -----------------------------------------------------------------------
    // relations
    // -----------------------------------------------------------------------

    fn relation(&mut self) -> Option<RawRelation> {
        let l = self.lines[self.i];
        let rest = l.text.strip_prefix("@rel")?.trim_start();
        let base = l.span.start + (l.text.len() - rest.len());

        // `<from> --kind--> <to> [{ … }]`
        let Some(open) = arrow_open(rest) else {
            self.err(Code::E001, l.span, "relation is missing `--kind-->`");
            return None;
        };
        let after = &rest[open + 2..];
        let Some(close) = after.find("-->") else {
            self.err(Code::E001, l.span, "relation is missing `-->`");
            return None;
        };
        let from_txt = rest[..open].trim();
        let kind_txt = after[..close].trim();
        let tail = after[close + 3..].trim_start();

        let (to_txt, header_at) = match tail.find('{') {
            Some(p) => (tail[..p].trim(), Some(base + (rest.len() - tail.len()) + p)),
            None => (tail.trim(), None),
        };

        let kind = match RelKind::parse(kind_txt) {
            Ok(k) => k,
            Err(_) => {
                self.err(
                    Code::W013,
                    l.span,
                    format!("unknown relation kind `{kind_txt}`"),
                );
                RelKind::Extension(kind_txt.to_string())
            }
        };

        // Each end's own span, so an editor can go from it (1.20, RFC SMYSL-6). Both are
        // subslices of `rest`, which starts at `base`.
        let at = |t: &str| {
            let off = base + (t.as_ptr() as usize - rest.as_ptr() as usize);
            Span::new(off, off + t.len())
        };
        let from = self.reference(from_txt, at(from_txt))?;
        let to = self.reference(to_txt, at(to_txt))?;

        let (mut weight, mut note) = (None, None);
        if let Some(at) = header_at {
            if let Ok(o) = parse_object_prefix(&self.src[at..], at) {
                weight = o
                    .value
                    .get("weight")
                    .and_then(|v| v.value.as_f64())
                    .map(|f| f as f32);
                note = o
                    .value
                    .get("note")
                    .and_then(|v| v.value.as_str())
                    .and_then(parse_ref)
                    .map(|r| Spanned::new(r, l.span));
            } else {
                self.err(Code::E001, l.span, "unparseable relation header");
            }
        }

        Some(RawRelation {
            kind,
            from,
            to,
            weight,
            note,
            span: l.span,
        })
    }

    // -----------------------------------------------------------------------
    // threads
    // -----------------------------------------------------------------------

    fn thread(&mut self) -> Option<RawThread> {
        let start = self.lines[self.i];
        let head_end = start
            .text
            .find('{')
            .map(|p| start.span.start + p)
            .unwrap_or(start.span.end);
        let head = &self.src[start.span.start..head_end];
        let id_word = head.split_whitespace().nth(1).unwrap_or("");
        let id = match ThreadId::new(id_word) {
            Ok(i) => i,
            Err(_) => {
                self.err(
                    Code::E001,
                    start.span,
                    format!("malformed thread id `{id_word}`"),
                );
                self.recover();
                return None;
            }
        };

        let (mut header, header_span) = match self.header_object(start) {
            Ok(h) => h,
            Err(()) => {
                self.recover();
                return None;
            }
        };

        let schema = match header
            .take("schema")
            .and_then(|v| v.value.as_str().and_then(ThreadSchema::parse))
        {
            Some(s) => s,
            None => {
                self.err(Code::E001, start.span, "thread is missing a known `schema`");
                self.recover();
                return None;
            }
        };
        let owner = match header
            .take("owner")
            .and_then(|v| v.value.as_str().and_then(|s| AgentId::new(s).ok()))
        {
            Some(o) => o,
            None => {
                self.err(Code::E001, start.span, "thread is missing a valid `owner`");
                self.recover();
                return None;
            }
        };
        let ts = header
            .take("ts")
            .and_then(|v| self.hlc(&v, &owner))
            .unwrap_or_else(|| Hlc::zero(owner.clone()));

        self.advance_past(header_span.end);

        let mut gist = String::new();
        if self.line().map(|l| l.class) == Some(LineClass::Gist) {
            gist = self.lines[self.i].gist_text().to_string();
            self.i += 1;
            while let Some(l) = self.line() {
                if l.class == LineClass::Text && l.text.starts_with("  ") {
                    gist.push(' ');
                    gist.push_str(l.text.trim());
                    self.i += 1;
                } else {
                    break;
                }
            }
        }
        // Trimmed for the same reason a unit's gist is, and missed when that one was fixed:
        // the writer emits `~ ` + gist and the reader strips the sigil *and* the whitespace
        // after it, so surrounding space cannot survive a round trip. A thread's gist runs
        // through this path rather than `gist_body_detail`, so the 0.4.0 fix never reached
        // it. Found by seeding the fuzzer with the repo's own corpus fixtures, which reach
        // `@thread` in seconds where a cold random search does not.
        let gist = gist.trim().to_string();

        let mut steps = Vec::new();
        while let Some(l) = self.line() {
            match l.class {
                LineClass::Step => {
                    if let Some(s) = self.step(*l) {
                        steps.push(s);
                    }
                    self.i += 1;
                }
                LineClass::Blank => self.i += 1,
                _ => break,
            }
        }

        Some(RawThread {
            id,
            schema,
            owner,
            gist,
            steps,
            ts,
            span: Span::new(start.span.start, self.current_offset()),
        })
    }

    fn step(&mut self, l: Line<'a>) -> Option<(Role, Spanned<Ref>, Option<String>)> {
        let body = &l.text[2..];
        let at = find_arrow(body)?;
        let role_txt = body[..at].trim();
        let rest = body[at + arrow_len(body, at)..].trim();
        // A step is `role -> target[: note]`, and the note separator is a colon - but a
        // canonical uid contains one too (`b3:` + 52 chars). Splitting on the first colon
        // therefore tore `b3:xxxx` into the reference `b3` and a note, so a thread step
        // could name a label and never a uid. That made `write_surface` output unparseable
        // whenever a step's target had no label to fall back on, which is exactly what
        // `merge` produces for a unit none of its inputs named.
        //
        // Skip past the uid's own colon before looking for the note's.
        let note_from = if rest.starts_with(Uid::PREFIX) {
            Uid::PREFIX.len()
        } else {
            0
        };
        let (ref_txt, note) = match rest[note_from..].split_once(':') {
            Some((r, n)) => (
                rest[..note_from + r.len()].trim(),
                Some(n.trim().to_string()),
            ),
            None => (rest, None),
        };
        let role = match Role::parse(role_txt) {
            Some(r) => r,
            None => {
                self.err(Code::E001, l.span, format!("unknown role `{role_txt}`"));
                return None;
            }
        };
        let r = self.reference(ref_txt, l.span)?;
        Some((role, r, note))
    }

    fn hlc(&mut self, v: &Spanned<HValue>, owner: &AgentId) -> Option<Hlc> {
        let a = v.value.as_array()?;
        if a.len() != 2 {
            return None;
        }
        // `try_from` rather than `as`: a negative or out-of-range integer wraps under `as`,
        // so `ts: [-1, 0]` became a wall clock near u64::MAX, was written back as that huge
        // number, and re-parsed to something else again - a round-trip break the surface
        // fuzzer found. Out of range is not a timestamp, so it is refused here and the
        // caller reports `needs ts: [wall_ms, counter]`.
        Some(Hlc::new(
            u64::try_from(a[0].value.as_int()?).ok()?,
            u32::try_from(a[1].value.as_int()?).ok()?,
            owner.clone(),
        ))
    }

    // -----------------------------------------------------------------------
    // shared header helpers
    // -----------------------------------------------------------------------

    /// Parse the `{ … }` that follows a record's opening word, if any. An absent header
    /// is an empty object, not an error - `@question q/x {}` and `@question q/x` are the
    /// same record.
    fn header_object(&mut self, l: Line<'a>) -> Result<(HObject, Span), ()> {
        let Some(rel) = l.text.find('{') else {
            return Ok((HObject::new(), l.span));
        };
        let at = l.span.start + rel;
        match parse_object_prefix(&self.src[at..], at) {
            Ok(o) => Ok((o.value, o.span)),
            Err(e) => {
                self.err(
                    Code::E001,
                    Span::new(e.at, (e.at + 1).min(self.src.len())),
                    e.message,
                );
                Err(())
            }
        }
    }

    fn ref_list(&mut self, header: &mut HObject, key: &str) -> Vec<Spanned<Ref>> {
        let Some(v) = header.take(key) else {
            return Vec::new();
        };
        let Some(items) = v.value.as_array() else {
            self.err(Code::E001, v.span, format!("`{key}` must be an array"));
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|i| {
                let s = i.value.as_str()?;
                match parse_ref(s) {
                    Some(r) => Some(Spanned::new(r, i.span)),
                    None => {
                        self.out.diagnostics.push(
                            Diagnostic::at(Code::E001, i.span)
                                .with_message(format!("malformed reference `{s}`")),
                        );
                        None
                    }
                }
            })
            .collect()
    }

    fn id_list<T: Ord, E>(
        &mut self,
        v: &Spanned<HValue>,
        f: impl Fn(&str) -> Result<T, E>,
    ) -> BTreeSet<T> {
        v.value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| i.value.as_str().and_then(|s| f(s).ok()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn reference(&mut self, s: &str, span: Span) -> Option<Spanned<Ref>> {
        match parse_ref(s) {
            Some(r) => Some(Spanned::new(r, span)),
            None => {
                self.err(Code::E001, span, format!("malformed reference `{s}`"));
                None
            }
        }
    }

    /// The keys a `source { }` may carry. Anything else is `SMY-E001`.
    ///
    /// Closed rather than open, and deliberately: `source` is inside `UnitCore` and therefore
    /// inside the uid. A key this parser ignored was a key that did not reach the encoder, so
    /// the unit written back differed from the one the author described — silently, and with a
    /// different identity. Forward compatibility inside `source` is the wire's business, where
    /// `SourceRef::extra` preserves what it does not know; surface text has an author to tell.
    const SOURCE_KEYS: &'static [&'static str] = &[
        "kind",
        "ref",
        "reference",
        "captured",
        "observed",
        "published",
        "span",
        "manifest",
    ];

    fn source(&mut self, v: &Spanned<HValue>) -> Option<SourceRef> {
        let o = match v.value.as_object() {
            Some(o) => o,
            None => {
                self.err(Code::E001, v.span, "source must be an object");
                return None;
            }
        };
        // `SMY-E001` for a key this build does not define. The in-code comment here used to
        // claim exactly this was happening; nothing iterated the object, so it was not.
        for (k, _) in o.iter() {
            if !Self::SOURCE_KEYS.contains(&k.value.as_str()) {
                self.err(
                    Code::E001,
                    k.span,
                    format!(
                        "`{}` is not a source key; source accepts {}",
                        k.value,
                        Self::SOURCE_KEYS.join(", ")
                    ),
                );
                return None;
            }
        }
        let kind = o
            .get("kind")
            .and_then(|k| k.value.as_str())
            .and_then(SourceKind::parse);
        let reference = o
            .get("ref")
            .or_else(|| o.get("reference"))
            .and_then(|r| r.value.as_str());
        let (Some(kind), Some(reference)) = (kind, reference) else {
            self.err(Code::E001, v.span, "source needs `kind` and `ref`");
            return None;
        };
        // A malformed value is refused, not dropped. Dropping it produced a unit whose source
        // the author did not write, with a uid to match.
        let captured = match o.get("captured") {
            None => None,
            Some(c) => match c.value.as_str().and_then(|s| Date::parse(s).ok()) {
                Some(d) => Some(d),
                None => {
                    self.err(Code::E001, c.span, "`captured` is not a date");
                    return None;
                }
            },
        };
        // Milliseconds as an integer, the same idiom `ts: [wall_ms, counter]` already uses for
        // an HLC. An ISO-8601 string would read better and would need a calendar to convert;
        // the format deliberately owns no calendar beyond `Date`'s validation.
        let observed = match o.get("observed") {
            None => None,
            Some(c) => match c.value.as_int().and_then(|i| u64::try_from(i).ok()) {
                Some(ms) => Some(ms),
                None => {
                    self.err(
                        Code::E001,
                        c.span,
                        "`observed` is not a non-negative integer of milliseconds",
                    );
                    return None;
                }
            },
        };
        // EDTF text, and refused rather than dropped for the same reason `captured` is: the
        // value is inside the uid, so a unit written with a value the parser silently dropped
        // would be a different unit from the one the author wrote. A decoder keeps a malformed
        // value — it has to, byte for byte — but a document can still be told.
        let published = match o.get("published") {
            None => None,
            Some(c) => {
                let txt = match (c.value.as_str(), c.value.as_int()) {
                    (Some(t), _) => t.to_string(),
                    (None, Some(i)) => i.to_string(),
                    _ => {
                        self.err(Code::E001, c.span, "`published` is an EDTF value");
                        return None;
                    }
                };
                if let Err(e) = crate::edtf::parse(&txt) {
                    self.err(Code::E410, c.span, e.to_string());
                    return None;
                }
                Some(txt)
            }
        };
        // `[start, end]`, half-open, with `start < end` (A-2.1 key 5). Refused rather than
        // dropped, like every other value in here: it is inside the uid.
        let span = match o.get("span") {
            None => None,
            Some(c) => {
                let pair = c.value.as_array().and_then(|a| match a {
                    [a, b] => {
                        let lo = a.value.as_int().and_then(|i| u64::try_from(i).ok())?;
                        let hi = b.value.as_int().and_then(|i| u64::try_from(i).ok())?;
                        (lo < hi).then_some((lo, hi))
                    }
                    _ => None,
                });
                match pair {
                    Some(p) => Some(p),
                    None => {
                        self.err(
                            Code::E001,
                            c.span,
                            "`span` is [start, end] with start < end, in bytes of the part",
                        );
                        return None;
                    }
                }
            }
        };
        let manifest = match o.get("manifest") {
            None => None,
            Some(c) => match c.value.as_str().and_then(|t| Mid::parse(t).ok()) {
                Some(m) => Some(m),
                None => {
                    self.err(Code::E001, c.span, "`manifest` is an `m3:` manifest id");
                    return None;
                }
            },
        };
        // A-2.4 rule 1, at the one place a document can state the pair. The surface refuses what
        // the decoder refuses and `SourceRef::in_part` makes unreachable — three doors, one rule.
        let (span, manifest) = match (span, manifest) {
            (Some(_), None) => {
                self.err(
                    Code::E001,
                    v.span,
                    "a `span` needs the `manifest` it is an offset into (SMYSL-2.3 A-2.4 rule 1)",
                );
                return None;
            }
            pair => pair,
        };

        // Surface text cannot spell an unknown source kind: `kind:` parses against the named
        // set, so an open enumeration is the wire's business, not this parser's. A source that
        // arrived as CBOR with an unknown code keeps it; one written by hand cannot have one.
        let mut s = SourceRef::new(kind, reference.to_string());
        s.captured = captured;
        s.observed = observed;
        s.published = published;
        if let (Some((start, end)), Some(mid)) = (span, manifest) {
            s = s.in_part(start, end, mid)?;
        } else if let Some(mid) = manifest {
            // A manifest with no span is legal: a unit may name the manifestation it came from
            // without quoting a range of it (A-2.1 makes key 6 optional on its own).
            s.manifest = Some(mid);
        }
        Some(s)
    }

    // -----------------------------------------------------------------------
    // @manifest
    // -----------------------------------------------------------------------

    /// The keys a `@manifest` may carry, besides the alias in its header.
    ///
    /// Closed, as `source { }` is, and for a plainer reason than identity: a manifest is a
    /// catalog entry, and the likeliest stray key is a misspelling of `part-policy` or
    /// `licence` — both required. Passed over quietly, that writes a manifest claiming a
    /// policy and a licence the author did not state.
    ///
    /// `raw` (key 16) is **not** here and has no surface spelling. It is whatever a reader
    /// found and could not place in a named key, carried as opaque CBOR; spelling it would
    /// mean this parser deciding what the bytes mean. A manifest carrying one is written as
    /// CBOR only, which [`write::manifest_has_surface_form`] is what reports.
    const MANIFEST_KEYS: &'static [&'static str] = &[
        "parts",
        "lang",
        "reader",
        "licence",
        "carry",
        "title",
        "creators",
        "published",
        "identifiers",
        "origin",
        "parent",
        "parent-kind",
        "supersedes",
        "versification",
        "lossy",
        "part-policy",
        "calendar",
    ];

    /// `@manifest <alias> { lang: en, reader: osis/1, licence: public-domain, carry: text,
    /// part-policy: "top/64Ki-4Mi", parts: [ … ] }` (1.10).
    ///
    /// Six things are required, because A-5 requires them: the alias, `lang`, `reader`,
    /// `licence`, `carry` and `part-policy`. None has a defensible default. A missing `lang`
    /// is not `und` — `und` is a claim that nobody knows, which is different from nobody
    /// having said. A missing `carry` is not `none`, because `none` is a decision about
    /// whether text may travel. A missing `part-policy` is the one that matters most: the
    /// default changes when GE-T14 measures it at the end of TX-P2, and a manifest that
    /// recorded no policy would silently mean a different cut of the same text afterwards.
    ///
    /// `parts` is the exception. It is required on the wire and may be empty, and writing
    /// `parts: []` by hand to say "this is an import manifest" is noise, so an omitted
    /// `parts` is an empty one. The writer omits an empty `parts` for the same reason, which
    /// is what keeps the round trip a fixed point.
    /// `@redact <tid> { agent: …, ts: […][, reason: <unit>] }` (1.10, rule Z).
    ///
    /// A part text has no surface form and a redaction does, which looks inconsistent and is
    /// not: the record says *that* a part is to be held no longer, by whom and when, and that
    /// is exactly the half a person reads, writes and audits. The bytes it is about are the
    /// half that never had a surface form.
    ///
    /// The tid is spelled in full. `Tid::parse` refuses the 26-character short form for the
    /// reason `Uid::parse` does — an abbreviated identity weakens identity silently — and here
    /// the cost of an abbreviation would be a redaction that names a part nobody can find, or
    /// worse, the wrong one.
    /// `@date <target> { axis: said, when: <edtf>, agent: …, ts: […] }` — a `Dating` (17).
    ///
    /// The target is positional, as a redaction's tid and a commitment's unit are: a tid, a
    /// mid, a uid or a label. A **window** is that part's tid with a `window: [from, to]` key,
    /// which is how the one target kind that is not a single identity gets written down
    /// without a second grammar.
    ///
    /// Exactly one value key: `when` for an absolute EDTF value, `offset` for a correction in
    /// milliseconds, or one of the seven Allen words for a relative dating. Using the relation
    /// itself as the key is what makes the common case read as what it says — `during:
    /// m3:…` — and the set is closed, so a misspelling is a key error rather than a silent
    /// relation nobody meant.
    fn date_record(&mut self) -> Option<RawDating> {
        let l = self.lines[self.i];
        let rest = l.text.strip_prefix("@date").unwrap_or("").trim_start();
        let target_txt = match rest.find('{') {
            Some(p) => rest[..p].trim(),
            None => {
                self.err(
                    Code::E001,
                    l.span,
                    "`@date` needs a target and a header with `axis`, a value, `agent` and `ts`",
                );
                self.recover();
                return None;
            }
        };
        let target = self.target_of(target_txt, l.span)?;

        let Ok((mut header, header_span)) = self.header_object(l) else {
            self.recover();
            return None;
        };
        self.advance_past(header_span.end.max(l.span.end));

        let Some(axis) = header
            .take("axis")
            .and_then(|v| v.value.as_str().and_then(Axis::parse))
        else {
            self.err(
                Code::E001,
                l.span,
                "`@date` needs `axis: said`, `composed` or `about`",
            );
            return None;
        };
        // A window narrows a part, so it is read before the value: a `window` on anything but
        // a part is a target the writer could not have meant.
        let target = match header.take("window") {
            None => target,
            Some(v) => {
                let (DateTarget::Part(tid), Some([from, to])) = (
                    &target,
                    v.value.as_array().and_then(|a| <&[_; 2]>::try_from(a).ok()),
                ) else {
                    self.err(
                        Code::E001,
                        v.span,
                        "`window: [from_ms, to_ms]` narrows a part, so the target must be a tid",
                    );
                    return None;
                };
                let (Some(from_ms), Some(to_ms)) = (
                    from.value.as_int().and_then(|i| u64::try_from(i).ok()),
                    to.value.as_int().and_then(|i| u64::try_from(i).ok()),
                ) else {
                    self.err(
                        Code::E001,
                        v.span,
                        "a window is two epoch-millisecond instants",
                    );
                    return None;
                };
                DateTarget::Window {
                    tid: *tid,
                    from_ms,
                    to_ms,
                }
            }
        };
        let value = self.date_value(&mut header, l.span)?;
        let Some(agent) = header
            .take("agent")
            .and_then(|v| v.value.as_str().and_then(|s| AgentId::new(s).ok()))
        else {
            self.err(Code::E001, l.span, "`@date` needs a valid `agent`");
            return None;
        };
        let Some(ts) = header.take("ts").and_then(|v| self.hlc(&v, &agent)) else {
            self.err(Code::E001, l.span, "`@date` needs `ts: [wall_ms, counter]`");
            return None;
        };
        let basis = match header.take("basis") {
            None => None,
            Some(v) => match v.value.as_str().and_then(parse_ref) {
                Some(r) => Some(Spanned::new(r, v.span)),
                None => {
                    self.err(Code::E001, v.span, "`basis` names a unit");
                    return None;
                }
            },
        };
        if let Some((k, _)) = header.iter().next() {
            self.err(
                Code::E001,
                k.span,
                format!(
                    "`@date` has no key `{}`; it takes `axis`, `window`, `when`, `offset`, \
                     an Allen relation, `agent`, `ts` and `basis`",
                    k.value
                ),
            );
            return None;
        }
        Some(RawDating {
            target,
            axis,
            value,
            basis,
            agent,
            ts,
            span: l.span,
        })
    }

    /// A dating's one value key.
    fn date_value(&mut self, header: &mut HObject, span: Span) -> Option<RawValue> {
        let mut found: Option<RawValue> = None;
        if let Some(v) = header.take("when") {
            // An unquoted `1920` lexes as an integer and is a perfectly good EDTF year, so
            // both spellings are read — and rendered with no padding, so `920` stays the
            // three-digit value the document wrote and is refused as one. Repairing it to
            // `0920` would be this parser deciding what a source said.
            let txt = match (v.value.as_str(), v.value.as_int()) {
                (Some(s), _) => s.to_string(),
                (None, Some(i)) => i.to_string(),
                _ => {
                    self.err(Code::E001, v.span, "`when` is an EDTF value");
                    return None;
                }
            };
            if let Err(e) = crate::edtf::parse(&txt) {
                self.err(Code::E410, v.span, e.to_string());
                return None;
            }
            found = Some(RawValue::Absolute(txt));
        }
        if let Some(v) = header.take("offset") {
            if found.is_some() {
                self.err(Code::E001, v.span, "a dating says one thing, not two");
                return None;
            }
            let Some(ms) = v.value.as_int() else {
                self.err(Code::E001, v.span, "`offset` is a number of milliseconds");
                return None;
            };
            found = Some(RawValue::Offset(ms));
        }
        for allen in Allen::ALL {
            let Some(v) = header.take(allen.as_str()) else {
                continue;
            };
            if found.is_some() {
                self.err(Code::E001, v.span, "a dating says one thing, not two");
                return None;
            }
            let Some(txt) = v.value.as_str() else {
                self.err(
                    Code::E001,
                    v.span,
                    format!("`{allen}` names a unit, a part or a manifest"),
                );
                return None;
            };
            let target = self.target_of(txt, v.span)?;
            found = Some(RawValue::Relative {
                allen: *allen,
                target,
            });
        }
        if found.is_none() {
            self.err(
                Code::E001,
                span,
                "`@date` needs a value: `when`, `offset` or an Allen relation",
            );
        }
        found
    }

    /// A target as a document spells it: a tid, a mid, or a reference to a unit.
    fn target_of(&mut self, txt: &str, span: Span) -> Option<DateTarget> {
        if txt.starts_with(Tid::PREFIX) {
            return match Tid::parse(txt) {
                Ok(t) => Some(DateTarget::Part(t)),
                Err(_) => {
                    self.err(Code::E403, span, format!("`{txt}` is not a tid"));
                    self.recover();
                    None
                }
            };
        }
        if txt.starts_with(Mid::PREFIX) {
            return match Mid::parse(txt) {
                Ok(m) => Some(DateTarget::Manifest(m)),
                Err(_) => {
                    self.err(Code::E403, span, format!("`{txt}` is not a mid"));
                    self.recover();
                    None
                }
            };
        }
        match parse_ref(txt) {
            Some(r) => Some(DateTarget::Unit(Spanned::new(r, span))),
            None => {
                self.err(
                    Code::E001,
                    span,
                    format!("`{txt}` is not a unit, a part or a manifest"),
                );
                self.recover();
                None
            }
        }
    }

    fn redact_record(&mut self) -> Option<RawRedaction> {
        let l = self.lines[self.i];
        let rest = l.text.strip_prefix("@redact").unwrap_or("").trim_start();
        let target_txt = match rest.find('{') {
            Some(p) => rest[..p].trim(),
            None => {
                self.err(
                    Code::E001,
                    l.span,
                    "`@redact` needs a tid and a header with `agent` and `ts`",
                );
                self.recover();
                return None;
            }
        };
        let tid = match Tid::parse(target_txt) {
            Ok(t) => t,
            Err(_) => {
                self.err(
                    Code::E403,
                    l.span,
                    format!("`@redact` names a part by its full tid, not `{target_txt}`"),
                );
                self.recover();
                return None;
            }
        };

        let Ok((mut header, header_span)) = self.header_object(l) else {
            self.recover();
            return None;
        };
        self.advance_past(header_span.end.max(l.span.end));

        let Some(agent) = header
            .take("agent")
            .and_then(|v| v.value.as_str().and_then(|s| AgentId::new(s).ok()))
        else {
            self.err(Code::E001, l.span, "`@redact` needs a valid `agent`");
            return None;
        };
        let Some(ts) = header.take("ts").and_then(|v| self.hlc(&v, &agent)) else {
            self.err(
                Code::E001,
                l.span,
                "`@redact` needs `ts: [wall_ms, counter]`",
            );
            return None;
        };
        let reason = match header.take("reason") {
            None => None,
            Some(v) => match v.value.as_str().and_then(parse_ref) {
                Some(r) => Some(Spanned::new(r, v.span)),
                None => {
                    self.err(Code::E001, v.span, "`reason` names a unit");
                    return None;
                }
            },
        };
        // Any other key is an error, as it is for every record with a brace header: the
        // likeliest stray one is `note:` for `reason:`, and passed over quietly it would drop
        // the only account of why a part was redacted.
        if let Some((k, _)) = header.iter().next() {
            self.err(
                Code::E001,
                k.span,
                format!(
                    "`@redact` has no key `{}`; it takes `agent`, `ts` and `reason`",
                    k.value
                ),
            );
            return None;
        }
        Some(RawRedaction {
            tid,
            agent,
            ts,
            reason,
            span: l.span,
        })
    }

    fn manifest_record(&mut self) -> Option<Manifest> {
        let l = self.lines[self.i];
        let rest = l.text.strip_prefix("@manifest").unwrap_or("").trim_start();
        let alias = match rest.find('{') {
            Some(p) => rest[..p].trim(),
            None => {
                self.err(
                    Code::E001,
                    l.span,
                    "`@manifest` needs an alias and a header with `lang`, `reader`, \
                     `licence`, `carry` and `part-policy`",
                );
                self.recover();
                return None;
            }
        };
        if !is_alias(alias) {
            self.err(
                Code::E001,
                l.span,
                format!(
                    "`{alias}` is not an alias; an alias is lowercase ASCII segments joined \
                     by `/` or `:`, at most 128 bytes, such as `kjv/1769`"
                ),
            );
            self.recover();
            return None;
        }

        let Ok((mut header, header_span)) = self.header_object(l) else {
            self.recover();
            return None;
        };
        self.advance_past(header_span.end.max(l.span.end));

        for (k, _) in header.iter() {
            if !Self::MANIFEST_KEYS.contains(&k.value.as_str()) {
                self.err(
                    Code::E001,
                    k.span,
                    format!(
                        "`{}` is not a manifest key; `@manifest` accepts {}",
                        k.value,
                        Self::MANIFEST_KEYS.join(", ")
                    ),
                );
                return None;
            }
        }

        let lang = self.required_str(&mut header, l.span, "lang", "`lang` is a BCP-47 tag")?;
        let Ok(lang) = LangTag::new(&lang) else {
            self.err(
                Code::E001,
                l.span,
                format!("`{lang}` is not a language tag"),
            );
            return None;
        };
        let reader = self.required_str(&mut header, l.span, "reader", "`reader` is a reader id")?;
        let licence = self.required_str(
            &mut header,
            l.span,
            "licence",
            "`licence` is an SPDX id, `public-domain` or `unknown`",
        )?;
        let carry_txt = self.required_str(
            &mut header,
            l.span,
            "carry",
            "`carry` is `none`, `ref` or `text`",
        )?;
        let Some(carry) = Carry::parse(&carry_txt) else {
            self.err(
                Code::E001,
                l.span,
                format!("`{carry_txt}` is not a carry mode; it is `none`, `ref` or `text`"),
            );
            return None;
        };
        let part_policy = self.required_str(
            &mut header,
            l.span,
            "part-policy",
            "`part-policy` records the boundary rule and size targets the parts were cut by",
        )?;

        let mut m = Manifest::new(alias, lang, reader, licence, part_policy).with_carry(carry);

        if let Some(v) = header.take("parts") {
            let Some(items) = v.value.as_array() else {
                self.err(Code::E001, v.span, "`parts` must be an array");
                return None;
            };
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(self.part_entry(item)?);
            }
            m.parts = parts;
        }
        if let Some(v) = header.take("title") {
            m.title = Some(self.str_value(&v, "title")?.to_string());
        }
        if let Some(v) = header.take("creators") {
            m.creators = self.strict_list(&v, "creators", |s: &str| Some(s.to_string()))?;
        }
        if let Some(v) = header.take("published") {
            // Carried as written, not parsed: EDTF arrives in TX-P3, and "as recorded" means
            // what the title page says even when this build cannot yet read it. An integer
            // year is admitted because `published: 1769` is how anybody writes one, and HJSON
            // reads it as an integer rather than as text.
            m.published = Some(match v.value.as_str() {
                Some(s) => s.to_string(),
                None => match v.value.as_int() {
                    Some(n) => n.to_string(),
                    None => {
                        self.err(
                            Code::E001,
                            v.span,
                            "`published` is an EDTF date, as recorded",
                        );
                        return None;
                    }
                },
            });
        }
        if let Some(v) = header.take("identifiers") {
            let Some(o) = v.value.as_object() else {
                self.err(
                    Code::E001,
                    v.span,
                    "`identifiers` maps a name to a value, such as `{ url: \"…\" }`",
                );
                return None;
            };
            for (k, val) in o.iter() {
                let Some(text) = val.value.as_str() else {
                    self.err(
                        Code::E001,
                        val.span,
                        format!("identifier `{}` must be text", k.value),
                    );
                    return None;
                };
                m.identifiers.insert(k.value.clone(), text.to_string());
            }
        }
        if let Some(v) = header.take("origin") {
            m.origin = Some(self.source(&v)?);
        }
        // Keys 11 and 12 are one field, because A-5 requires the second with the first and
        // neither says anything alone. The surface spells them separately, so the pairing is
        // checked here rather than left to the encoder.
        let parent = match header.take("parent") {
            None => None,
            Some(v) => Some((self.mid_value(&v, "parent")?, v.span)),
        };
        let parent_kind = match header.take("parent-kind") {
            None => None,
            Some(v) => {
                let txt = self.str_value(&v, "parent-kind")?.to_string();
                match ParentKind::parse(&txt) {
                    Some(k) => Some((k, v.span)),
                    None => {
                        self.err(
                            Code::E001,
                            v.span,
                            format!(
                                "`{txt}` is not a parent kind; it is `translation`, `edition`, \
                                 `excerpt` or `transcription`"
                            ),
                        );
                        return None;
                    }
                }
            }
        };
        match (parent, parent_kind) {
            (Some((mid, _)), Some((kind, _))) => m.parent = Some((mid, kind)),
            (None, None) => {}
            (Some((_, span)), None) => {
                self.err(
                    Code::E001,
                    span,
                    "`parent` needs `parent-kind`: `translation`, `edition`, `excerpt` or \
                     `transcription`",
                );
                return None;
            }
            (None, Some((_, span))) => {
                self.err(
                    Code::E001,
                    span,
                    "`parent-kind` says how a manifest derives from its `parent`, and there \
                     is no `parent` here",
                );
                return None;
            }
        }
        if let Some(v) = header.take("supersedes") {
            m.supersedes = Some(self.mid_value(&v, "supersedes")?);
        }
        if let Some(v) = header.take("versification") {
            m.versification = Some(self.str_value(&v, "versification")?.to_string());
        }
        if let Some(v) = header.take("lossy") {
            // Only `true`. `lossy: false` is the absence of the key on the wire, and admitting
            // the word would give one manifest two spellings and two mids.
            match v.value.as_bool() {
                Some(true) => m.lossy = true,
                _ => {
                    self.err(
                        Code::E001,
                        v.span,
                        "`lossy` is written only as `true`; a lossless manifest omits it",
                    );
                    return None;
                }
            }
        }
        if let Some(v) = header.take("calendar") {
            let txt = self.str_value(&v, "calendar")?.to_string();
            match Calendar::parse(&txt) {
                Some(c) => m.calendar = Some(c),
                None => {
                    self.err(
                        Code::E001,
                        v.span,
                        format!(
                            "`{txt}` is not a calendar; only `julian` is named, and an absent \
                             `calendar` means Gregorian"
                        ),
                    );
                    return None;
                }
            }
        }
        Some(m)
    }

    /// `{ tid: t3:…, length: 4096, structure: b3:…, rdid: r3:…, lang: ru }`.
    fn part_entry(&mut self, v: &Spanned<HValue>) -> Option<PartEntry> {
        let Some(o) = v.value.as_object() else {
            self.err(Code::E001, v.span, "a part entry is an object");
            return None;
        };
        const PART_KEYS: &[&str] = &["tid", "length", "structure", "rdid", "lang"];
        for (k, _) in o.iter() {
            if !PART_KEYS.contains(&k.value.as_str()) {
                self.err(
                    Code::E001,
                    k.span,
                    format!(
                        "`{}` is not a part key; a part entry takes {}",
                        k.value,
                        PART_KEYS.join(", ")
                    ),
                );
                return None;
            }
        }
        let field = |o: &HObject, k: &str| o.get(k).cloned();
        let Some(tid) = field(o, "tid") else {
            self.err(Code::E001, v.span, "a part entry needs `tid`");
            return None;
        };
        let tid = self.id_value(&tid, "tid", Tid::parse)?;
        let Some(length) = field(o, "length")
            .and_then(|l| l.value.as_int())
            .and_then(|n| u64::try_from(n).ok())
        else {
            self.err(
                Code::E001,
                v.span,
                "a part entry needs `length`, the part's byte length",
            );
            return None;
        };
        let Some(structure) = field(o, "structure") else {
            self.err(Code::E001, v.span, "a part entry needs `structure`");
            return None;
        };
        // `b3:` rather than a prefix of its own, because the structure hash is not an
        // identity: it is BLAKE3 over a table, with no domain byte, naming nothing that can
        // be fetched. A prefix of its own would promise a lookup that does not exist.
        let structure = self
            .id_value(&structure, "structure", Uid::parse)?
            .to_bytes();
        let Some(rdid) = field(o, "rdid") else {
            self.err(Code::E001, v.span, "a part entry needs `rdid`");
            return None;
        };
        let rdid = self.id_value(&rdid, "rdid", Rdid::parse)?;
        let mut e = PartEntry::new(tid, length, structure, rdid);
        if let Some(lv) = field(o, "lang") {
            let txt = self.str_value(&lv, "lang")?.to_string();
            match LangTag::new(&txt) {
                Ok(t) => e.lang = Some(t),
                Err(_) => {
                    self.err(
                        Code::E001,
                        lv.span,
                        format!("`{txt}` is not a language tag"),
                    );
                    return None;
                }
            }
        }
        Some(e)
    }

    fn required_str(
        &mut self,
        header: &mut HObject,
        span: Span,
        key: &str,
        why: &str,
    ) -> Option<String> {
        match header.take(key) {
            Some(v) => match v.value.as_str() {
                Some(s) => Some(s.to_string()),
                None => {
                    self.err(Code::E001, v.span, why.to_string());
                    None
                }
            },
            None => {
                self.err(
                    Code::E001,
                    span,
                    format!("`@manifest` needs `{key}`: {why}"),
                );
                None
            }
        }
    }

    fn str_value<'v>(&mut self, v: &'v Spanned<HValue>, key: &str) -> Option<&'v str> {
        match v.value.as_str() {
            Some(s) => Some(s),
            None => {
                self.err(Code::E001, v.span, format!("`{key}` must be text"));
                None
            }
        }
    }

    fn id_value<T, E>(
        &mut self,
        v: &Spanned<HValue>,
        key: &str,
        f: impl Fn(&str) -> Result<T, E>,
    ) -> Option<T> {
        let Some(s) = v.value.as_str() else {
            self.err(Code::E001, v.span, format!("`{key}` must be an identity"));
            return None;
        };
        match f(s) {
            Ok(t) => Some(t),
            Err(_) => {
                self.err(
                    Code::E001,
                    v.span,
                    format!("`{s}` is not a well-formed `{key}`"),
                );
                None
            }
        }
    }

    fn mid_value(&mut self, v: &Spanned<HValue>, key: &str) -> Option<Mid> {
        self.id_value(v, key, Mid::parse)
    }

    // -----------------------------------------------------------------------
    // resolution
    // -----------------------------------------------------------------------

    fn finish(mut self) -> ParseOutcome {
        // A caller's source, applied to raw fields before anything is built or hashed.
        if let Some((caller, policy)) = self.opts.source.clone() {
            for u in &mut self.units {
                let (source, replaced) = policy.apply(&caller, u.source.take());
                u.source = source;
                if let Some(old) = replaced {
                    let name = u
                        .label
                        .as_ref()
                        .map(|l| l.as_str().to_string())
                        .unwrap_or_else(|| format!("{:?}", u.gist));
                    self.out
                        .diagnostics
                        .push(Diagnostic::at(Code::W309, u.span).with_message(format!(
                            "`{name}` named its own source `{}`; replaced by `{}`",
                            old.reference, caller.reference
                        )));
                }
            }
        }

        let index: BTreeMap<Label, usize> = self
            .units
            .iter()
            .enumerate()
            .filter_map(|(i, u)| u.label.clone().map(|l| (l, i)))
            .collect();

        let mut resolved: Vec<Option<Uid>> = vec![None; self.units.len()];
        let mut visiting = vec![false; self.units.len()];
        let mut cores: Vec<Option<UnitCore>> = vec![None; self.units.len()];
        let mut diagnostics = Vec::new();

        for i in 0..self.units.len() {
            resolve(
                i,
                &self.units,
                &index,
                &mut resolved,
                &mut visiting,
                &mut cores,
                &mut diagnostics,
            );
        }
        self.out.diagnostics.append(&mut diagnostics);
        for u in &self.units {
            for r in u.deps.iter().chain(&u.grounds) {
                let uid = match &r.value {
                    Ref::Uid(x) => Some(*x),
                    Ref::Label(l) => index.get(l).and_then(|j| resolved[*j]),
                };
                if let Some(x) = uid {
                    self.out.refs.push((r.span, x));
                }
            }
        }

        let mut labels = BTreeMap::new();
        // A uid may be named twice — identity is content, so two declarations with the same
        // gist, status and grounds are one unit under two names. Surface syntax puts a label
        // on the unit declaration and has nowhere to put a second, so only one can be written
        // back. Keeping the first in canonical order, and having the writer keep the same
        // one, is what makes `parse -> write -> parse` a fixed point instead of a coin toss
        // over which name survives.
        //
        // Found by fuzzing: before `Record::LabelBinding` the loss was invisible, because
        // nothing carried a label through the wire to notice it going missing.
        // Collect first, then choose — because "first" must mean *canonical* order, not
        // document order. The writer keeps the smallest label for a uid, so a parser keeping
        // whichever appeared first in the file disagrees with it and the round trip swaps
        // names. That is this bug exactly, and my first fix reproduced it from the other side.
        let mut by_uid: BTreeMap<Uid, Vec<(Label, Span)>> = BTreeMap::new();
        // Every name a unit was declared under, survivor or not. `labels` below is what gets
        // *bound* — one name per uid, so the round trip is a fixed point — and `aliases` is
        // what references *resolve through*. They were one map, and the difference showed up
        // as a document that warned `e/two` names `e/one`'s unit (W054) and then failed a
        // `@rel` naming `e/two` as unresolved (E060): `grounds` and `deps` resolve through
        // `index`, which had every label, while relations, threads and view roots resolved
        // through the survivors only. The document is unambiguous about which unit is meant,
        // so the reference resolves, and the writer spells it with the name that survives.
        let mut aliases: BTreeMap<Label, Uid> = BTreeMap::new();
        let mut by_label: BTreeMap<Label, Vec<(Uid, Span)>> = BTreeMap::new();
        for (i, u) in self.units.iter().enumerate() {
            if let (Some(l), Some(uid)) = (&u.label, resolved[i]) {
                by_uid.entry(uid).or_default().push((l.clone(), u.span));
                // Last declaration wins, which is what `index` already does for `grounds` and
                // `deps` — so every kind of reference now agrees on which unit a reused name
                // means. Before, relations resolved through the survivors map and could pick
                // a different one of the two.
                aliases.insert(l.clone(), uid);
                by_label.entry(l.clone()).or_default().push((uid, u.span));
            }
        }
        // The other half of W054, which its registry entry has always described and nothing
        // emitted: one name on two *different* units. `merge` reports this across stores as a
        // `label-collision` contention; within a single document the earlier unit simply lost
        // its name, silently, and every reference to it went to the later one.
        for (label, decls) in &by_label {
            let distinct: BTreeSet<Uid> = decls.iter().map(|(u, _)| *u).collect();
            if distinct.len() < 2 {
                continue;
            }
            for (_, span) in &decls[..decls.len() - 1] {
                self.out
                    .diagnostics
                    .push(Diagnostic::at(Code::W054, *span).with_message(format!(
                        "`{label}` is declared again later on a different unit; references \
                         resolve to the last declaration, and this unit loses the name"
                    )));
            }
        }
        for (uid, mut names) in by_uid {
            // Only names this unit still owns. A name reused later on a different unit belongs
            // to that unit now — references resolve there — so binding it here would have the
            // writer put the name on a unit no reference points at.
            names.retain(|(l, _)| aliases.get(l) == Some(&uid));
            if names.is_empty() {
                continue;
            }
            names.sort_by(|a, b| a.0.cmp(&b.0));
            let keeper = names[0].0.clone();
            for (l, span) in names.into_iter().skip(1) {
                if l == keeper {
                    continue;
                }
                self.out
                    .diagnostics
                    .push(Diagnostic::at(Code::W054, span).with_message(format!(
                        "`{l}` names the same unit as `{keeper}`; only `{keeper}` survives \
                         a round trip, because a unit carries one name"
                    )));
            }
            labels.insert(keeper, uid);
        }

        let lookup = |r: &Ref, out: &mut ParseOutcome, span: Span| -> Option<Uid> {
            match r {
                Ref::Uid(u) => Some(*u),
                Ref::Label(l) => match aliases.get(l) {
                    Some(u) => Some(*u),
                    None => {
                        out.diagnostics.push(
                            Diagnostic::at(Code::E060, span)
                                .with_message(format!("unresolved reference `{l}`")),
                        );
                        None
                    }
                },
            }
        };

        // Declarations first, so a reader of the record stream meets an extension's vocabulary
        // before the relations that use it. The writer emits them in the same place, which is
        // what keeps `parse -> write -> parse` a fixed point.
        let schema_spans = std::mem::take(&mut self.schema_spans);
        for (i, d) in std::mem::take(&mut self.schemas).into_iter().enumerate() {
            self.out.records.push(Record::SchemaDecl(d));
            self.out.spans.push(schema_spans.get(i).copied());
        }

        // Manifests next, before the units. A manifest names nothing by label — its parts are
        // tids and its parent a mid — so it needs no resolution pass, and from TX-P5 a unit's
        // `source.manifest` names one. A reader of the record stream should meet the text
        // before the claims drawn from it, and the writer emits them in the same place, which
        // is what keeps `parse -> write -> parse` a fixed point.
        for m in std::mem::take(&mut self.manifests) {
            self.out.records.push(Record::Manifest(m));
            self.out.spans.push(None);
        }

        for (i, core) in cores.into_iter().enumerate() {
            if let Some(c) = core {
                if let (Some(s), Some(uid)) = (self.units[i].salience, resolved[i]) {
                    self.out
                        .salience
                        .insert(uid, crate::types::quantise(s.clamp(0.0, 1.0)));
                }
                self.out.records.push(Record::Unit(c));
                self.out.spans.push(Some(self.units[i].span));
            }
        }

        // Emit the bindings as records, so a label reaches the log rather than living only
        // in `ParseOutcome`. Everything downstream - the store, `merge`, `log_bytes` - then
        // carries labels for free, which is what it means for a label to survive a round
        // trip. They sit after the units they name so a reader meets the unit first.
        for (label, uid) in &labels {
            self.out
                .records
                .push(Record::LabelBinding(crate::types::LabelBinding::new(
                    label.clone(),
                    *uid,
                )));
            self.out.spans.push(None);
        }

        for r in &self.relations {
            let (Some(from), Some(to)) = (
                lookup(&r.from.value, &mut self.out, r.span),
                lookup(&r.to.value, &mut self.out, r.span),
            ) else {
                continue;
            };
            self.out.refs.push((r.from.span, from));
            self.out.refs.push((r.to.span, to));
            let mut rel = Relation::new(r.kind.clone(), from, to);
            if let Some(w) = r.weight {
                rel = rel.with_weight(w);
            }
            if let Some(n) = &r.note {
                if let Some(u) = lookup(&n.value, &mut self.out, r.span) {
                    self.out.refs.push((n.span, u));
                    rel = rel.with_note(u);
                }
            }
            self.out.records.push(Record::Relation(rel));
            self.out.spans.push(Some(r.span));
        }

        for t in &self.threads {
            let steps: Vec<Step> = t
                .steps
                .iter()
                .filter_map(|(role, r, note)| {
                    let uid = lookup(&r.value, &mut self.out, t.span)?;
                    self.out.refs.push((r.span, uid));
                    let mut s = Step::new(*role, uid);
                    s.note = note.clone();
                    Some(s)
                })
                .collect();
            self.out.records.push(Record::Thread(
                Thread::new(
                    t.id.clone(),
                    t.schema,
                    t.owner.clone(),
                    t.gist.clone(),
                    t.ts.clone(),
                )
                .with_steps(steps),
            ));
            self.out.spans.push(Some(t.span));
        }

        // Withdrawals and resolutions last: they name edges and units, and a reader meets what
        // they act on first. The writer keeps them in the same place.
        for r in std::mem::take(&mut self.lifecycle) {
            let target = match &r.target {
                RawTarget::Edge { kind, from, to } => {
                    let (Some(f), Some(t)) = (
                        lookup(&from.value, &mut self.out, r.span),
                        lookup(&to.value, &mut self.out, r.span),
                    ) else {
                        continue;
                    };
                    ResolutionTarget::Relation(Relation::new(kind.clone(), f, t).uid())
                }
                RawTarget::Rid(u) => ResolutionTarget::Relation(*u),
                RawTarget::Contention(id) => ResolutionTarget::Contention(id.clone()),
            };
            let unit = match &r.unit {
                None => None,
                Some(u) => match lookup(&u.value, &mut self.out, u.span) {
                    Some(uid) => Some(uid),
                    None => continue,
                },
            };
            let record = match (r.withdraw, target) {
                (true, ResolutionTarget::Relation(rid)) => {
                    let mut w = Withdrawal::new(rid, r.agent, r.ts);
                    w.reason = unit;
                    Record::Withdrawal(w)
                }
                (false, target) => {
                    let mut res = Resolution::new(target, r.agent, r.ts);
                    res.note = unit;
                    Record::Resolution(res)
                }
                (true, _) => continue,
            };
            self.out.records.push(record);
            self.out.spans.push(Some(r.span));
        }

        // Commitments last of all, for the same reason: they name a unit the reader has met.
        for c in std::mem::take(&mut self.commits) {
            let Some(unit) = lookup(&c.target.value, &mut self.out, c.span) else {
                continue;
            };
            self.out.refs.push((c.target.span, unit));
            let note = match &c.note {
                None => None,
                Some(u) => match lookup(&u.value, &mut self.out, u.span) {
                    Some(uid) => Some(uid),
                    None => continue,
                },
            };
            let mut commit = Commit::new(unit, c.level, c.agent, c.ts);
            commit.note = note;
            self.out.records.push(Record::Commit(commit));
            self.out.spans.push(Some(c.span));
        }

        // Redactions after the commitments, which is after everything that can be named: a
        // `reason` is a unit the document may declare, and the resolution order here is the
        // emission order the writer has to reproduce for the round trip to be a fixed point.
        for r in std::mem::take(&mut self.redactions) {
            let reason = match &r.reason {
                None => None,
                Some(u) => match lookup(&u.value, &mut self.out, u.span) {
                    Some(uid) => Some(uid),
                    None => continue,
                },
            };
            let mut redaction = Redaction::new(r.tid, r.agent.clone(), r.ts);
            redaction.reason = reason;
            self.out.records.push(Record::Redaction(redaction));
            self.out.spans.push(Some(r.span));
        }

        // Datings after the redactions, last of all: a dating's `target` and its `basis` may
        // both be units the document declares, so nothing can resolve until every label is
        // known. The writer emits them here too, which is what keeps the round trip a fixed
        // point.
        for d in std::mem::take(&mut self.datings) {
            let resolve = |t: DateTarget, out: &mut ParseOutcome| -> Option<DatingTarget> {
                Some(match t {
                    DateTarget::Part(tid) => DatingTarget::Part(tid),
                    DateTarget::Manifest(mid) => DatingTarget::Manifest(mid),
                    DateTarget::Window {
                        tid,
                        from_ms,
                        to_ms,
                    } => DatingTarget::Window {
                        tid,
                        from_ms,
                        to_ms,
                    },
                    DateTarget::Unit(r) => DatingTarget::Unit(lookup(&r.value, out, r.span)?),
                })
            };
            let Some(target) = resolve(d.target, &mut self.out) else {
                continue;
            };
            let value = match d.value {
                RawValue::Absolute(t) => DatingValue::Absolute(t),
                RawValue::Offset(ms) => DatingValue::Offset(ms),
                RawValue::Relative { allen, target: t } => {
                    let Some(target) = resolve(t, &mut self.out) else {
                        continue;
                    };
                    DatingValue::Relative { allen, target }
                }
            };
            let basis = match &d.basis {
                None => None,
                Some(u) => match lookup(&u.value, &mut self.out, u.span) {
                    Some(uid) => Some(uid),
                    None => continue,
                },
            };
            let mut dating = Dating::new(target, d.axis, value, d.agent.clone(), d.ts);
            dating.basis = basis;
            self.out.records.push(Record::Dating(dating));
            self.out.spans.push(Some(d.span));
        }

        if let Some(v) = &self.view {
            let roots: BTreeSet<Uid> = v
                .roots
                .iter()
                .filter_map(|r| {
                    let u = lookup(&r.value, &mut self.out, r.span)?;
                    self.out.refs.push((r.span, u));
                    Some(u)
                })
                .collect();
            let view = View {
                id: v.id.clone(),
                roots,
                threads: v.threads.clone(),
                requires: v.requires.clone(),
                granularity: v.granularity.clone(),
                intent: v.intent.clone(),
                lang: v.lang.clone(),
                extra: Default::default(),
            };
            // The view is a record like any other, so a store built from a parse knows
            // the granularity its units were produced under.
            self.out.records.push(Record::View(view.clone()));
            self.out.spans.push(None);
            self.out.view = Some(view);
        }

        self.out.labels = labels;
        self.out.diagnostics.sort();
        debug_assert_eq!(self.out.spans.len(), self.out.records.len());
        self.out
    }
}

/// Resolve one unit's uid, recursing into whatever it references.
///
/// A unit's uid depends on the uids of its deps and grounds, so resolution is a
/// depth-first walk in dependency order. A cycle is `SMY-E061`; an unresolvable label is
/// `SMY-E060`. Both drop the offending reference and keep the unit, because a corpus with
/// one broken edge is usable and a refused parse is not (rule I's spirit, applied here).
#[allow(clippy::too_many_arguments)]
fn resolve(
    i: usize,
    units: &[RawUnit],
    index: &BTreeMap<Label, usize>,
    resolved: &mut Vec<Option<Uid>>,
    visiting: &mut Vec<bool>,
    cores: &mut Vec<Option<UnitCore>>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Uid> {
    if let Some(u) = resolved[i] {
        return Some(u);
    }
    if visiting[i] {
        diagnostics.push(
            Diagnostic::at(Code::E061, units[i].span)
                .with_message("cycle in deps or grounds; the back edge is dropped"),
        );
        return None;
    }
    visiting[i] = true;

    let set = |refs: &[Spanned<Ref>],
               resolved: &mut Vec<Option<Uid>>,
               visiting: &mut Vec<bool>,
               cores: &mut Vec<Option<UnitCore>>,
               diagnostics: &mut Vec<Diagnostic>|
     -> BTreeSet<Uid> {
        let mut out = BTreeSet::new();
        for r in refs {
            let uid = match &r.value {
                Ref::Uid(u) => Some(*u),
                Ref::Label(l) => match index.get(l) {
                    Some(&j) => resolve(j, units, index, resolved, visiting, cores, diagnostics),
                    None => {
                        diagnostics.push(
                            Diagnostic::at(Code::E060, r.span)
                                .with_message(format!("unresolved reference `{l}`")),
                        );
                        None
                    }
                },
            };
            if let Some(u) = uid {
                out.insert(u);
            }
        }
        out
    };

    let deps = set(&units[i].deps, resolved, visiting, cores, diagnostics);
    let grounds = set(&units[i].grounds, resolved, visiting, cores, diagnostics);
    visiting[i] = false;

    let u = &units[i];
    let mut b = UnitCoreBuilder::new(u.schema.clone(), u.gist.clone(), u.status);
    b.body = u.body.clone();
    b.detail = u.detail.clone();
    b.deps = deps;
    b.grounds = grounds;
    b.source = u.source.clone();
    b.payload = u.payload.clone();
    b.lang = u.lang.clone();

    match UnitCore::new(b) {
        Ok(core) => {
            let uid = canonical_uid(&core);
            resolved[i] = Some(uid);
            cores[i] = Some(core);
            Some(uid)
        }
        Err(e) => {
            let mut d = Diagnostic::at(e.code(), u.span)
                .with_subject(Subject::Span(u.span))
                .with_message(e.to_string());
            if let Some(s) = e.suggestion() {
                d = d.with_suggestion(s);
            }
            diagnostics.push(d);
            None
        }
    }
}

/// The label grammar, in words a model or a person can act on.
const LABEL_RULE: &str = "a label is `kind/name` with exactly one `/`, each side a lowercase \
                          letter followed by lowercase letters, digits, `-` or `_`";

/// The nearest well-formed label to a malformed one, when there is an obvious one.
///
/// Lowercased, anything outside the alphabet turned into `-`, and — when there is no `/` —
/// the first `-` or `_` becomes the separator, so `claim-nodejs-c-produce` suggests
/// `claim/nodejs-c-produce`. Only offered if the result actually parses; a suggestion that is
/// itself malformed would cost the repair turn it was meant to save.
fn suggest_label(w: &str) -> Option<String> {
    let lower: String = w
        .chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '/') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let candidate = match lower.split_once('/') {
        Some((a, b)) => format!("{a}/{}", b.replace('/', "-")),
        None => {
            let at = lower.find(['-', '_'])?;
            format!("{}/{}", &lower[..at], &lower[at + 1..])
        }
    };
    let candidate = candidate.trim_matches(['-', '_']).to_string();
    Label::new(&candidate).ok().map(|l| l.into_string())
}

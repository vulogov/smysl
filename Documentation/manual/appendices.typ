#import "design.typ": *

// ═══════════════════════════════════════════════════════════════════════
// Appendix A — Full Command and Flag Reference
// ═══════════════════════════════════════════════════════════════════════

#appendix(letter: "A", title: "Full Command and Flag Reference")

Every flag below is transcribed from `fn cli()` in `src/main.rs` — the single place the
command surface is declared, and therefore the only place this table can drift out of
sync with the binary. Each subcommand heading repeats three facts from the command table
in `src/main.rs` (`§23`): its one-line description, its *purity* (`pure` — a bit-reproducible
function of its inputs; `mixed` — pure except for one option; `model-dependent` — the only
kind that can reach off the machine), and the delivery phase that wired it up. Thirty-nine
of the forty-five subcommands have an entry here. The other six are documented where they are
used: `same-as`, `link`, `summarise`, `q` and `ask` with the library in Part VI and Chapter 18,
and `bund` in Chapter 39. This paragraph said "all twenty-five" until 1.20, by when there were
forty-one.

`ui` was described here as a stub through 0.5.0. It is not, and was not: `smysl-tui` is a
working crate with its own test suite, the `tui` feature is in the *default* set, and the
command runs against any store given a terminal. The claim was written once and then
believed — including by me, twice, while planning work around removing it. This appendix's
opening paragraph says it cannot drift from the binary; that is the second time it had.

Three of them — `import`, `relink` and `compact` — were absent from this appendix until
0.4.0. They were wired in SM-P15 and the appendix was never extended to match, which is
exactly the drift the paragraph above claims this table cannot have. It could, and it did.

#section("Global flags")

These apply to every subcommand, in any position on the command line.

#dtable(
  (auto, 1fr),
  (
    ([Flag], [Meaning]),
    ([`-C, --config FILE`], [Configuration file; must exist. Without it, `.smysl/config.hjson` beside `--store`, and a missing one is the all-local default.]),
    ([`-s, --store PATH`], [Store path; `-` reads stdin (rule P).]),
    ([`-o, --output PATH`], [Output path; defaults to stdout.]),
    ([`--format surface|cbor`], [Output form; defaults to `cbor` on a non-TTY stdout (rule P), and to surface on `fmt` and `thread`. Honoured by `fmt`, `merge`, `pack`, `bundle` and `thread`; `import`, `relink` and `compact` write a store log and take `cbor` only. Every other command refuses it as a usage error.]),
    ([`--strict`], [Treat warnings as errors.]),
    ([`--offline`], [Hard-fail rather than send anything off the machine.]),
    ([`--no-color`], [Disable colour.]),
    ([`--noprogress`], [Disable progress bars, whatever the terminal is.]),
    ([`--perf[=json]`], [When the command ends, print how fast each stage went to stderr: units, bytes, operations, the stage's own rate, and p50, p90, p99 and maximum latency. `--perf=json` prints one JSON object, schema `smysl-perf/1`. Never on stdout, which stays byte-equal with and without it (RFC SMYSL-11 PF-4).]),
    ([`--backend BACKEND`], [`memory` (default) or `redb`: which store a CBOR log is read and written through. `redb` needs a build with `--features store-redb`.]),
    ([`--shard ALIAS`], [On a library: read only these shards, as one store; repeatable, `all` for every shard. A reference into a shard not named is `SMY-W500`, naming the shard it waits on, rather than `SMY-E060`. For commands that read; a write is refused.]),
    ([`--json`], [Machine-readable output.]),
    ([`-q, --quiet`], [Suppress non-error output.]),
    ([`-v, --verbose`], [Increase verbosity; repeatable (`-vv`, `-vvv`, …).]),
    ([`--seed-check`], [Assert this invocation is bit-reproducible (rule D), and be refused with exit 2 if it is not. Decided per invocation: the command's purity, narrowed by the flags that make a mixed command impure.]),
  ),
)

#section("fmt")

*Canonicalise surface text and verify the round-trip.* Pure · SM-P2.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--check`], [—], [Exit 3 if reformatting would change bytes.]),
    ([`--write`], [—], [Rewrite files in place.]),
    ([`FILE …`], [positional, 0 or more], [Files to format; `-` or none reads stdin (rule P).]),
  ),
)

#section("check")

*Run the check pipeline over a store.* Pure · SM-P4.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--library`], [—], [Treat the store as a library root and resolve its parts, so the library pass verifies objects (`SMY-E446`, `SMY-E401`). Without it those two are not checked and the report says so: a log holds no text, so there is nothing to check the manifests against.]),
    ([`--conformance`], [`CLASS`], [Assert the store is consumable at a conformance class.]),
    ([`--as`], [`SCHEMA` (repeatable)], [Report fidelity for a consumer implementing these schemas.]),
    ([`--granularity`], [—], [Report the granularity distribution of the store.]),
    ([`--pass`], [`NAME` (repeatable)], [Run only these passes.]),
    ([`--verify-sigs`], [`advisory|selective|strict`], [Also verify the store's signatures in this mode, reported as `sign/<verdict>` findings (RFC SMYSL-7). Takes `verify`'s `--keys`, `--agent-prefix`, `--status-at-least` and `--sigs`.]),
    ([`FILE …`], [positional, 0 or more], [Stores to check; `-` or none reads stdin (rule P).]),
  ),
)

#section("pack")

*Budget-bounded, closure-complete selection.* Pure · SM-P9.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--budget`], [`N` (required)], [Token budget, counted with the recorded estimator.]),
    ([`--reserve`], [`N`], [Set this much of `--budget` aside for the rest of your prompt; the pack is solved against what is left, and the packinfo records both numbers.]),
    ([`--focus`], [`UID` (repeatable)], [Units that must reach L1; packing fails if they cannot.]),
    ([`--support`], [`KINDS`], [Carry what a selected unit rests on over these edges (C8): a preset — `premises`, `dependency`, `support` — or relation kinds, comma-separated.]),
    ([`--lod`], [`auto|L0|L1|L2`], [Cap every unit at this level.]),
    ([`--explain`], [—], [Say which constraint put each unit in.]),
    ([`--tokenizer`], [`ID`], [Cost model; recorded in the packinfo either way (D-2).]),
    ([`--mode`], [`greedy|exact`], [`exact` proves optimality by branch and bound; needs the `exact-pack` feature.]),
    ([`--query`], [`TEXT`], [Focus on what this query finds, instead of naming uids.]),
    ([`--payload`], [`KEY=VALUE[,VALUE]`], [Restrict what `--query` may focus on to units whose payload has `KEY` equal to one of `VALUE`. Needs a `--query`.]),
    ([`--source`], [`PREFIX`], [Pack only units whose source reference starts with `PREFIX`: the whole of one subject out of a shared store. Unlike `find --source` this scopes the *pack*, not the query.]),
    ([`--engine`], [`lexical|semantic|hybrid`], [Which retriever `--query` focuses with; see `find --engine`.]),
    ([`--model`], [`DIR`], [Model2Vec directory for `--engine semantic|hybrid`.]),
    ([`--query-limit`], [`N`], [How many hits `--query` focuses on; 3 by default.]),
    ([`PATH`], [positional], [Store to pack.]),
  ),
)

#section("merge")

*Join-semilattice union; materialise contentions.* Pure · SM-P6.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--policy`], [`latest|all|contend`], [Supersession policy.]),
    ([`--retraction`], [`strict|advisory|ignore`], [Retraction policy.]),
    ([`--staged`], [—], [Commit `.smysl/staged.smy` into the store.]),
    ([`--sign`], [—], [With `--staged` and `-o`: sign the staged attestations by `--key`'s agent into the output's `.sig`.]),
    ([`--key`], [`FILE`], [The signing key for `--sign`.]),
    ([`--require-sigs`], [`advisory|selective|strict`], [Judge the merged store under the mode first; on a failure print `verify`'s report, write nothing, exit 1.]),
    ([`--keys`], [`FILE`], [`--require-sigs`: the key file (default: `.smysl/keys.hjson` beside the output).]),
    ([`--agent-prefix`], [`PREFIX` (repeatable)], [`--require-sigs selective`: the agents whose attestations must verify.]),
    ([`--status-at-least`], [`STATUS`], [`--require-sigs selective`: the unit status from which attestations must verify.]),
    ([`--fail-on-contention`], [—], [Exit 5 when the merged store carries a contention.]),
    ([`--max-contentions-per-agent`], [`N`], [Warn when one merge raises more than N contentions.]),
    ([`STORE …`], [positional, 1 or more, required], [Stores to merge; `-` reads stdin (rule P).]),
  ),
)

#section("diff")

*Partition uids across stores or hops.* Pure · SM-P7.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--hop`], [`A..B`], [Partition units across a hop range instead of comparing stores.]),
    ([`--by-agent`], [—], [Attribute each change to the agents responsible.]),
    ([`--recipe`], [—], [Flag whether the prompt changed or the content did (D-8).]),
    ([`STORE …`], [positional, 1 or more, required], [One store for `--hop`, two to compare.]),
  ),
)

#section("trace")

*Walk provenance or evidential support.* Pure · SM-P7.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`UID`], [positional, required], [The unit to trace from.]),
    ([`--depth`], [`N`], [How far back to walk.]),
    ([`--parents`], [—], [Causal: attestation parents and supersession.]),
    ([`--grounds`], [—], [Evidential: grounds and deps (the default).]),
    ([`--both`], [—], [Both walks at once.]),
    ([`--via`], [`KINDS`], [Walk what a unit rests on over these edges instead: the same presets and kinds `pack --support` takes.]),
    ([`--agents`], [—], [Name the agents behind each step.]),
    ([`PATH`], [positional], [Store to trace within.]),
  ),
)

#section("view")

*Define or print a view.* Pure · SM-P7.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--roots`], [`UID` (repeatable)], [Roots of the view.]),
    ([`--id`], [`NAME`], [View identifier.]),
    ([`--threads`], [`ID` (repeatable)], [Threads to associate with the view.]),
    ([`--requires`], [`SCHEMA` (repeatable)], [Schemas the view requires a consumer to implement.]),
    ([`PATH`], [positional], [Store to read.]),
  ),
)

#section("bundle")

*Emit the reachable closure of a view.* Pure · SM-P7.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--view`], [`ID`], [Which view to bundle; the first if omitted.]),
    ([`--include-retracted`], [—], [Keep units that have been retracted.]),
    ([`PATH`], [positional], [Store to bundle from.]),
  ),
)

#section("thread")

*Derive, list, or show threads.* Mixed (pure except `--refine`, which is not yet wired) ·
SM-P11.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--derive`], [`analysis|narrative|brief|qa|plan`, 0 or 1 args], [Derive a thread from the graph; the schema may follow here or in `--schema`.]),
    ([`--schema`], [`analysis|narrative|brief|qa|plan`], [Schema to derive under (§23 spells it this way).]),
    ([`--only`], [—], [Emit the thread record alone rather than the store it belongs to.]),
    ([`--list`], [—], [List the threads the store already holds.]),
    ([`--show`], [`ID`], [Print one thread, step by step.]),
    ([`--id`], [`T`], [Thread id for the derived thread.]),
    ([`--as`], [`AGENT`], [Owner of the derived thread.]),
    ([`--scope`], [`UID` (repeatable)], [Derive over these units only.]),
    ([`--arity`], [`ROLE=N` (repeatable)], [Override how many units a role may hold.]),
    ([`--explain`], [—], [Say which role each unit took and what repair added.]),
    ([`PATH`], [positional], [Store to derive from.]),
  ),
)

#section("salience")

*Report derived salience with per-term breakdown.* Pure · SM-P8.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--top`], [`N`], [Show only the N highest-scoring units.]),
    ([`--explain`], [`UID`], [Break one unit's score into its three terms.]),
    ([`--weights`], [`C,R,T`], [Override the centrality, corroboration and role weights.]),
    ([`--seed`], [`UID` (repeatable)], [Personalise against these units; the view roots by default.]),
    ([`PATH`], [positional], [Store to score.]),
  ),
)

#section("find")

*Rank units against a query, lexically.* Pure · 0.5.0, TX-P4.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`QUERY`], [positional, required], [What to search for.]),
    ([`-n, --limit`], [`N`], [Maximum hits to return; 10 by default.]),
    ([`--kind`], [`TYPE` (repeatable)], [Restrict to this kernel type.]),
    ([`--min-status`], [`STATUS`], [Restrict to units at or above this status.]),
    ([`--engine`], [`lexical|semantic|hybrid`], [Which retriever ranks. `lexical` is the default and needs nothing; the other two need a build with `--features semantic` and a model.]),
    ([`--model`], [`DIR`], [Model2Vec directory for `--engine semantic|hybrid`; `SMYSL_EMBED_MODEL` says the same thing.]),
    ([`--source`], [`PREFIX`], [Restrict to units whose source reference starts with `PREFIX` — one subject's units out of a store holding many. A prefix nothing matches says so rather than searching everything.]),
    ([`--schema`], [`ID` (repeatable)], [Restrict to units of this schema, kernel or extension (`x.domain/type`). Extension-typed units are retrievable at all since 1.7.]),
    ([`--payload`], [`KEY=VALUE[,VALUE]`], [Restrict to units whose payload has `KEY` equal to one of `VALUE`, nested keys written `a.b`; a unit without the key is excluded. Applied before the limit, and it does not re-score.]),
    ([`--why`], [—], [Also print, on stderr, which query terms each hit matched and what each contributed.]),
    ([`--lang`], [`TAG`], [Analyse the query and the corpus with this language's chain, so `ru` stems Russian and `de` folds `ß` to `ss`. Overridden by `--analyzer`.]),
    ([`--analyzer`], [`ID`], [Name the analyzer outright: `smysl/plain/1`, `smysl/fold-en/1`, or one of the chains `smysl/an/1` … `smysl/an-ru/1`. An id this build cannot produce is refused, never silently replaced.]),
    ([`--library`], [—], [Treat `PATH` as a library root and score the `postings` table its index already holds, instead of analysing the corpus again.]),
    ([`PATH`], [positional], [Store to search, or a library root with `--library`.]),
  ),
)

The first command whose phase is a release rather than an `SM-Pnn`. The delivery phases
ended at SM-P15, and writing `SM-P16` here would invent one to satisfy a naming pattern.

*Which analyzer, and why it is a decision rather than a default.* What counts as a term is a
decision about a language: `книгами` and `книга` are one word in Russian and two strings
everywhere else. `--analyzer` names that decision and the id travels with any index built under
it, because two indexes built under different ids are not comparable and the id is how that is
noticed rather than inferred from a thin result. With neither flag given, the query is split the
way it always was — `smysl/plain/1`, which splits identifiers and lowercases — except under
`--library`, where the library's own texts decide: the chain of the language its head manifests
agree on, and the plain chain when they do not.

*`--library` is a different cost, not a different answer.* The table holds the terms of every unit
of the library, so a query over it does no analysis. At 155k units that is the difference between
34 ms and two seconds, measured in `crates/smysl-text/tests/postings_timing.rs`; what it does not
move is the 625 ms spent parsing the catalog, so the command is four times faster rather than
sixty. A library whose index holds no postings yet — any library opened since its catalog last
changed — says so and analyses the corpus instead, which is the same ranking at the old price;
`text index --rebuild` builds the table once. Nothing in this build puts a *unit* in a library, so
until ingest arrives the flag has a corpus only where one was put there deliberately.

#section("retract")

*Retract a unit; report the blast radius first.* Pure · SM-P6.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`UID`], [positional, required], [The unit to retract; the display form is resolved as a prefix.]),
    ([`--dry-run`], [—], [Report the blast radius without applying anything.]),
    ([`--as`], [`AGENT` (repeatable)], [The agent(s) issuing the retraction.]),
    ([`--reason`], [`TEXT`], [Why.]),
    ([`--authority`], [`A`], [`origin | any | quorum:N`.]),
    ([`--sign`], [—], [Record `--key`'s agent's attestation on the retraction, and sign it; the agent must be among `--as`.]),
    ([`--key`], [`FILE`], [The signing key for `--sign`.]),
    ([`PATH`], [positional], [Store to retract from.]),
  ),
)

Since 1.4 the retraction is written to the store — a `@rel … --retracts--> …` line appended to a
surface file, a record appended to a CBOR log — and a second run of the same retraction writes
nothing. Before, it was applied to an in-memory copy and reported as done. With `--sign` (1.20)
the attestation is written with the edge in one append and signed into `<store>.sig`; a surface
store cannot hold an attestation, so it refuses both.

#section("withdraw")

*Withdraw an edge: kept, and no longer followed.* Pure · 1.4.0.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`EDGE`], [positional, required], [The edge: its rid, as `review` prints it, or `FROM --KIND--> TO` with each end a uid or a label.]),
    ([`--as`], [`AGENT` (repeatable)], [The agent(s) withdrawing it; one withdrawal record each.]),
    ([`--authority`], [`A`], [`origin | any | quorum:N`, as for `retract`; `origin` reads the edge's own attestations.]),
    ([`--reason`], [`UNIT`], [A unit saying why, by uid or label.]),
    ([`--at`], [`MILLIS`], [Timestamp in milliseconds since the epoch; defaults to now.]),
    ([`--dry-run`], [—], [Report what it would release, and whether it would be refused, without writing.]),
    ([`PATH`], [positional], [Store to withdraw it in: a CBOR log gains a record, a surface file a `@withdraw` line.]),
  ),
)

A `retracts` or `supersedes` edge cannot be withdrawn, and is refused with exit 2.

#section("commit")

*Record how settled a unit is.* Pure · 1.7.0.

A second axis beside `status`. `status` says how well the world supports a unit; commitment says
how settled its author considers it — which, for a body of work settled by decision rather than by
evidence, is the question that matters. Neither order constrains the other: a `floated` idea may be
`measured`, and a `canonical` decision may be `speculative`.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`UID`], [positional, required], [The unit being committed to, by uid or label.]),
    ([`--level`], [`L`, required], [`floated | drafted | committed | canonical | retconned`, in increasing order of settledness.]),
    ([`--as`], [`AGENT`, required], [The agent committing.]),
    ([`--note`], [`UNIT`], [A unit saying why, by uid or label.]),
    ([`--at`], [`MILLIS`], [Timestamp in milliseconds since the epoch; defaults to now.]),
    ([`--dry-run`], [—], [Report the transition without writing.]),
    ([`PATH`], [positional], [Store to record it in: a CBOR log gains a record, a surface file a `@commit` line.]),
  ),
)

Committing does not move a unit's uid — the content did not change, the commitment to it did — and
recording the level a unit already has is a no-op that says so. How settled a unit *is* comes from
the latest commitment by `(ts, agent)`, so the answer does not depend on the order records arrived
in; a unit nobody has committed to has no commitment, which is not the same as `floated`.

`check` reports `SMY-W057` when a unit is more committed than the weakest thing it rests on — the
canonical-scene-built-on-sand case. A warning rather than an error, because outrunning your own
foundations is a normal state of a draft.

#section("resolve")

*Record that a disagreement was reviewed.* Pure · 1.4.0.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ITEM`], [positional, required], [A contention id (`k/c…`), or a `rebuts` edge by rid or `FROM --rebuts--> TO`.]),
    ([`--as`], [`AGENT`, required], [The agent who reviewed it.]),
    ([`--note`], [`UNIT`], [A unit recording the decision, by uid or label.]),
    ([`--at`], [`MILLIS`], [Timestamp in milliseconds since the epoch; defaults to now.]),
    ([`--dry-run`], [—], [Report what would be recorded without writing.]),
    ([`PATH`], [positional], [Store to record it in: a CBOR log gains a record, a surface file a `@resolve` line.]),
  ),
)

A rebuttal a thread presents is reviewed as its contention, and naming the edge is refused with
the contention's id (exit 2).

#section("review")

*List the disagreements open for review.* Pure · 1.4.0.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--all`], [—], [Include items already resolved.]),
    ([`--confirm`], [`KINDS`], [Also list edges of these relation kinds until somebody attests them (comma-separated) — for a tool that proposes edges a person is expected to stand behind.]),
    ([`--confirmed-by`], [`KIND`], [Whose attestation confirms one: `human` (the default), `model` or `tool`.]),
    ([`PATH`], [positional], [Store to review.]),
  ),
)

Exits 5 while anything is open and 0 when nothing is, so a pipeline can gate on an empty queue.

#section("render")

*Thread plus profile to artifact.* Pure · SM-P12.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--thread`], [`ID`], [Thread to render; the store's only thread by default.]),
    ([`--profile`], [`NAME`], [Built-in profile name, or a path to a profile file.]),
    ([`--target`], [`markdown|md|typst|html|slides|json|text`], [Output format.]),
    ([`--lod`], [`L0|L1|L2`], [Cap every block at this level, whatever the profile says.]),
    ([`--contentions`], [`show|suppress`], [Override the profile's rule V2 setting.]),
    ([`--as`], [`AGENT`], [Whose thread, when several agents hold one under that id.]),
    ([`--profiles`], [—], [List the built-in profiles and exit.]),
    ([`PATH`], [positional], [Store to render from.]),
  ),
)

#section("import")

*Tabular readings to measured units, without a model.* Pure · SM-P15.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--key`], [`COL` (repeatable)], [Columns naming the reading rather than carrying its value.]),
    ([`--kind`], [`file|metric|tool|url|doc`], [Source kind recorded on each unit; `file` by default.]),
    ([`PATH`], [positional, required], [Delimiter-separated file to import; `-` reads stdin (rule P).]),
  ),
)

#section("relink")

*Re-point references onto superseded units.* Pure · SM-P15.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--dry-run`], [—], [Report what would be re-pointed without emitting anything.]),
    ([`PATH`], [positional], [Store to relink; `-` reads stdin (rule P).]),
  ),
)

#section("compact")

*Drop superseded units nothing needs; never in place.* Pure · SM-P15.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--dry-run`], [—], [Report what would be dropped without emitting anything.]),
    ([`PATH`], [positional], [Store to compact; `-` reads stdin (rule P).]),
  ),
)

#section("ingest")

*Prose or data to staged units.* Model-dependent · SM-P14.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`FILE`], [positional], [Document to ingest; `-` reads stdin.]),
    ([`--rung`], [`computed|document|web|model`], [Trust rung of the source; caps what units may claim (rule T).]),
    ([`--granularity`], [`P`], [Granularity preset recorded in the recipe: `coarse`, `default` (or `standard`), `fine`.]),
    ([`--path`], [`auto|surface|json-ast`], [Override the path D-9 would choose.]),
    ([`--repair`], [`N`], [Repair attempts before a span degrades to opaque prose.]),
    ([`--lang-policy`], [`source`], [What language the model writes in. `source` writes each unit in the language of its passage, and `SMY-W436` reports a unit that is not in its passage's script. `pivot:<lang>` — on `ingest --text` only — extracts under `source` and then translates each gist into that language, writing one extra unit per unit with the original in `deps` and an `x.text/translates` edge back to it; a line the model does not return is `SMY-W453` and that unit stays in its own language. A document ingest has no reading to attach a translation to and refuses the policy rather than quietly extracting in the passage's language.]),
    ([`--yes`], [—], [Commit the staged batch instead of exiting 10.]),
    ([`--dry-run`], [—], [Report what would be sent and to whom; make no call.]),
    ([`--text`], [`WHO`], [Ingest an expression of the library at `--store` — its alias, or a manifest id — rather than a document. Windows of whole structure nodes, a span attached to every quote the text supports, and each window committed as it is staged. Needs `--yes`, because the journal entry that makes a window resumable is written after the commit.]),
    ([`--window-level`], [`L`], [Fill windows with whole nodes at this level. The default is the reading's *leaves*: the finest division it offers, and the unit a span is attached inside. Reported either way.]),
    ([`--digest-budget`], [`N`], [Tokens of ledger digest sent with each window, so a window is not extracted as though the expression began there. `0` sends none; 512 by default.]),
    ([`--reextract`], [—], [Ignore the journal for this expression and extract every window again. The same answers give the same uids, so a re-extraction that changed nothing grows the corpus by nothing.]),
    ([`--single-pass`], [—], [One extraction per window instead of two, and recorded in the recipe. Two is the default for `--text` alone: S0 measured a model bit-identical across 145 runs at temperature 0, so a second pass at 0 is the only one that can agree with the first.]),
    ([`--cost`], [—], [With `--text`: report what the journal says this expression cost, per language, and make no call. Needs no provider and no `--yes` — it reads a file and prints a measurement.]),
  ),
)

#callout(label: "Note")[
  `--text` and a `FILE` are two different ingests, and the flags above divide between them.
  `--window-level`, `--digest-budget`, `--reextract`, `--single-pass` and `--cost` mean nothing to a
  document, which has no reading, no expression and nothing already extracted from it; and
  `.smysl/staged.smy` means nothing to a text ingest, which commits per window. Everything else
  — the rung, the granularity, the path, the repair budget, the language policy, the prompt
  override, `--temperature` — applies to both.
]

#section("attest")

*Semantic checks that require a model.* Model-dependent · SM-P14.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--what`], [`gist-coverage|warrant-plausibility|granularity`], [Which semantic question to ask.]),
    ([`--sample`], [`N` (or `all`)], [How many units to ask about; `all` for the whole store.]),
    ([`PATH`], [positional], [Store to attest.]),
  ),
)

#section("providers")

*List providers, capabilities, and what would egress.* Pure · SM-P13.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--probe`], [—], [Contact each provider and report what it actually is.]),
    ([`--models`], [—], [List each provider's installed models.]),
    ([`--tasks`], [—], [Report which tasks would send content off the machine.]),
  ),
)

#section("usage")

*Token and cost ledger.* Pure · SM-P13.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--by`], [`provider|task|run|model`], [How to group the ledger.]),
    ([`--since`], [`MS`], [Only calls at or after this epoch-millisecond timestamp.]),
    ([`--reset`], [—], [Discard the ledger.]),
  ),
)

#section("ui")

*Terminal UI.* Pure · SM-P15.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`PATH`], [positional], [Store to browse; `-` reads stdin (rule P).]),
  ),
)

No flags of its own beyond the global set — the interface is the terminal, not the command
line. It refuses to start when stdout is not a terminal, rather than emitting escape codes
into a pipe.

`tui` left the default feature set in 0.6.0. It works and it is tested; what it does not
justify is `ratatui` and `crossterm` in every build, including one an embedder installs to
call the library and nothing else. Build with `--features tui` to get it; without it the
command says so rather than pretending.

#section("reindex")

*Rebuild the derived index from the log alone.* Pure · SM-P3.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--verify`], [—], [Compare the rebuilt index against the sidecar instead of writing it.]),
    ([`PATH`], [positional], [Store to reindex.]),
  ),
)

With `--backend redb` it builds the unit store, `.smysl/store/<name>.redb`, from the log instead,
and `--verify` compares the store already there against an in-memory rebuild — record-set digest,
units, state and adjacency, not the file's bytes, which are not reproducible. A store that had to
be rebuilt to open did not describe its log, and fails the verify with exit 9 as a mismatched
sidecar does. TX-P13b step 2.

#section("text")

*Library: add, append, list, show, align, redact and index texts.* Pure · TX-P1, TX-P4.

The store argument is a **library root** rather than a log — a directory with a `LIBRARY`
marker file in it, which `text add` creates. There is no separate flag for it: every command
that takes `-s/--store` accepts a library root and reads every one of its logs as one store, and
a plain file path keeps the meaning it has always had.

A library keeps one log per expression (layout `smysl/library/2`, since TX-P13c step 1): an
expression's units, and the relations, attestations and commitments on them, go to
`log/shards/<alias>.cbor` — `/` in an alias spelled `~`, `:` spelled `+` — and manifests,
redactions, datings and anything about no expression's unit stay in `log/catalog.cbor`. A
library written before shards opens unchanged, as one whose only shard is its catalogue, and
becomes layout 2 with the first write that creates a shard. `--shard ALIAS` reads some shards
alone; `index/shards/<alias>.uids` lists each shard's units, so a reference into a shard not
read says which one it waits on (`SMY-W500`).

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ACTION`], [positional, required], [`add`, `append`, `ls`, `show`, `align`, `redact` or `index`.]),
    ([`TARGET`], [positional], [The file, for `add` and `append`; `<alias|mid>#<locator>` for `show`; the first expression for `align`; a tid for `redact`. `ls` and `index` take none.]),
    ([`OTHER`], [positional], [The second expression, for `align`.]),
    ([`--reader`], [`R`], [Reader id, such as `txt/1` or `osis/1`. Required by `add`, and recorded in the manifest: it is what `SMY-E401` compares against when a corpus is re-read. Nine in a default build: `txt/1`, `md/1`, `usfm/1`, `osis/1`, `zefania/1`, `json/1`, `telegram/1`, `slack/1`, `whatsapp/1`.]),
    ([`--alias`], [`A`], [The alias the expression is catalogued under. Required by `add`.]),
    ([`--licence`], [`SPDX`], [The licence the text is under. Required by `add`; a missing one is not `unknown`, it is a decision nobody made.]),
    ([`--lang`], [`L`], [BCP-47 tag, for a source that does not say. A text whose language neither the source nor the caller names is refused rather than tagged `und`.]),
    ([`--carry`], [`none|ref|text`], [Whether the text itself may travel inside a bundle. `text` under a licence that does not permit redistribution is `SMY-E402`, refused before a byte is written.]),
    ([`--part-policy`], [`P`], [The boundary rule and size targets parts are cut by. Recorded in the manifest, because the default changes as the cut gets measured.]),
    ([`--param`], [`K=V` (repeatable)], [A reader parameter. Recorded beside the reader id, because a parameter changes a reader's output: a corpus that recorded only the id would mean something else on re-read. Two readers take one: `whatsapp/1` *requires* `date-format=dmy|mdy|ymd`, because `03/04/2024` is two different days and the transcript does not say which, and both it and `telegram/1` accept `tz=±HHMM` for a timestamp written as a local wall clock.]),
    ([`--pseudonymise`], [—], [`add`: replace every speaker in the reading with `spk:` plus 26 base32 characters of keyed BLAKE3 of the platform's user id. The key is `secrets/pseudonym.key` under the library, created with thirty-two random bytes on first use, mode 0600, and never printed. It changes **no byte of the text** — the speaker is a field of a segment row — so the parts, their tids and their objects are the same as they would have been without it; only the reading differs. Names *inside* the prose are a different instrument.]),
    ([`--versification`], [`S`], [`add`: the numbering this expression uses, as a name — `kjv`, `synodal`, `lxx`. Manifest key 14. No reader infers one: two Bibles with identical markup can be numbered differently, and the file does not say. `append` carries it forward from the head, because an expression does not change its numbering between versions.]),
    ([`--scheme`], [`FILE`], [`align`: a versification map to install into the library and align by. Installed rather than merely read — see the prose below.]),
    ([`--forks`], [—], [`ls`: show only the aliases with more than one head (`SMY-W418`).]),
    ([`--rebuild`], [—], [`index`: rebuild every table from the catalogue and the objects, and write the sidecar. A library-wide operation, so it takes the library lock and then the shard locks in name order.]),
    ([`--raw`], [—], [`show`: print the passage's bytes with no heading.]),
    ([`--segments`], [—], [`show`: list the segments the passage covers, with their levels and locators — and, where the reader filled them, the speaker and the timestamp. A chat reading is the first one where those are not empty.]),
    ([`--as`], [`AGENT`], [`redact`: the agent issuing the redaction. Required — a redaction is an act by somebody, and a default would invent one.]),
    ([`--at`], [`MS`], [`redact`: the wall clock for the record, in milliseconds. Defaults to now.]),
    ([`--reason`], [`UID`], [`redact`: a unit saying why. Optional, because a legal demand arrives before anybody writes it down and a store that waited for the paperwork would hold the text for as long as the paperwork took.]),
  ),
)

*`text append`.* `text append <file> --alias A` is a **new version** of an expression: the input is the whole
updated document — a chat export is always the whole conversation — and the new manifest carries
`supersedes`, so the alias keeps one head. Nothing else is passed, and passing it is refused
rather than ignored: the reader, its parameters, the part policy, the language, the licence and
the carry mode come from the head manifest, because an append that restated them could state
them differently, and a second version cut by another policy cannot be compared with the first.

What makes it cheaper than a second `add` is that parts whose bytes did not change hash to the
tids they already have, so their objects are already in the store and nothing is written for
them. With one qualification, which is worth knowing before you measure it: **a part that was
the last one is rewritten exactly once.** Parts partition the text — a cut may lose no byte —
and the separator between two parts belongs to the earlier of them, so the day that was last
gains the space that now joins it to its successor. Every part before it is untouched. The cost
of an append is therefore one rewritten part whatever the size of the corpus, and `objects N
written` is where you see it.

Tid reuse at all depends on the **part policy**, though less than it used to: GE-T14 moved the
default minimum from 64 KiB to 1 KiB at the end of TX-P2, so a chat day is now a part by default.
Under the old 64 KiB minimum a chat export
of a few kilobytes is one part, and one part that grew is a part with a new tid. An operator who
wants per-day parts says so in `--part-policy` at `add`, where it is recorded in the manifest
and reused by every append afterwards.

An append of a file the corpus already holds writes no version and says `unchanged`. Appending
to an alias with two heads is refused by name (`SMY-W418`); naming one of them by mid appends to
that side, and does not merge the fork — merging two heads is a different operation.

`--pseudonymise` on an append **reads** the key and never creates one. A created key would be a
different key from the one the expression's existing speakers were derived under, so every
appended message would get a second pseudonym for somebody already in the corpus — which is the
failure `SMY-E450` exists to prevent, reached by way of the flag meant to prevent it. An append
to a pseudonymised expression without the flag is `SMY-E450`; with it, and with no key file, it
is a refusal that says `text add --pseudonymise` is what creates one.

*`text redact`.* `text redact <tid> --as AGENT` is **rule Z**: this part's text is to be held no
longer. It writes record 19 into the catalog and then unlinks the bytes — the part's object and
the reading of it — in that order, because a process killed between the two then leaves a catalog
that has said what it is doing and an object store that has not caught up, and opening the library
is where that is put right. The other order leaves bytes gone with nothing to say why, which is
indistinguishable from loss.

What it does *not* do is retract anything. The manifests that name the part stay, the units drawn
from it stay, their spans and uids stay, and `check` is still clean afterwards. A text that may no
longer be held does not stop having been read, and a corpus that quietly dropped the claims made
from it would be answering a demand by falsifying its own history. Asking for the passage
afterwards says the part has been redacted rather than naming a missing file.

A redaction only ever spreads. Adding the source file again does not bring the bytes back: the
objects are withheld and the command says so, while the manifest is still written. Merging a peer
that never heard of the redaction does not bring them back either — the rule is enforced over the
union of what every participant has said, which is what makes the merge of two libraries the same
library whatever order they meet in. And a part this library never held can be redacted too: that
is the case the record exists for, because it is what stops the part arriving later.

The tid is spelled in full, as `text add` and `text show` print it. The 26-character short form is
refused here as everywhere, and here the cost of an abbreviation would be a redaction that names
no part or the wrong one.

`ls` prints a fork as a fork rather than resolving it, and `show` refuses an alias with two
heads instead of picking one — printing the lower-sorting identity would make the answer depend
on a hash. Naming one of the two heads works, which is what the refusal tells you to do.

*`text align`.* `text align <a> <b> --scheme FILE` records which locator of one expression is
which of another. Psalm 14 in a Hebrew-numbered Bible is Psalm 13 in a Septuagint-numbered one,
and the shift runs from Psalm 10 to Psalm 147; two manifests can hold the same text, cut by the
same policy, and address it with locators that never agree. A reader cannot fix that, because the
numbering is not in the file — so each expression *declares* its numbering with
`--versification`, and a map between two declarations is what connects them.

The map is **installed into the library**, at `versification/<name>.tsv`, and that is the one
thing worth understanding about this command. The `align` table is derived, and the rule every
table in the index is under is that a rebuild from the library alone reproduces it. A map passed
on a command line and not kept would make the table reproducible only by whoever still had the
command line; installed, the next `text index --rebuild` finds it and builds the same table. A
shipped map, when one is licensed, is the same file copied into the same place.

The format is tab-separated: a `smysl/versification/1` marker, `from` and `to` naming the two
numberings as a manifest names them, then one row per locator pair. A **chapter row carries its
verses** — `Ps.14 → Ps.13` maps `Ps.14.3` to `Ps.13.3` — because a whole-chapter offset is what
most of a versification difference is, and an exact row always wins, which is what a psalm whose
verse numbering also moves needs. One level of carry and no more: a book-level row does not
silently renumber a Bible through two levels of guessing.

Both directions go in the table, the reverse built from the same map so the two cannot disagree —
and refused outright if the forward map is not injective, because a reverse that dropped one of
two rows pointing at the same verse would answer with the wrong one. A locator the map does not
cover is **not aligned and counted** (`SMY-W451`): the command prints the count, because that is
what says whether a map covers a corpus. Nothing is guessed. An alignment is what a later engine
grounds a `same-as` on, and a guessed one would put a claim about one verse onto another.

*`text index`.* What the library's derived index holds, one line per table, and `--rebuild` to
rebuild it and write the sidecar. The index is **never authoritative**: the catalogue and the
objects are the truth, and this is a cache of what would otherwise be recomputed. Deleting
`index/substrate.idx` loses nothing but the time it takes to build again.

A build with `--features substrate-redb` writes **two** files: the `postings` table goes into
`index/substrate.redb` and the sidecar is written without it, so the rows a query scores are read
out of that file a term at a time instead of being held in memory. On the 155k-unit corpus that
makes the sidecar 24.8 MiB instead of 176 MiB and the query very slightly faster, at the price of
a larger file and a dearer write. `text index` says which file
holds them and `--rebuild` names both. Deleting either loses nothing, for the same reason. A build
*without* the feature meeting such a library says so by name — it will not tell you to
`--rebuild` a file it cannot read, because that advice would overwrite rows that are not lost.

What it buys is the question `text show` asks. Resolving a locator means finding which of a
manifest's parts answers to it, and without the index that is one object read and one structure
tree per part until one does. The `locators` table is that answer written down. A library that is
being added to never pays for it twice: `text add`, `text append` and `text redact` each bring
the index forward over what they appended and write it out, and only a library written by a
release without an index rebuilds from scratch.

Every one of the twelve tables §3.8 names is built as of TX-P4 step 4, so none of them prints
`not built; TX-P4 step n` any more — the line that said which phase step would fill a table has
no table left to say it about.

A table this *library* has not had built says so instead, and names `--rebuild`. Opening a
library builds the five tables that are arithmetic over a catalog it has already parsed and
leaves the three that are not: `segments` and `locators` cost an object read and a structure tree
per part, and `postings` analyses every unit in the corpus. A partial index answers no locator
question and refuses to be written to the sidecar, because a half-built sidecar would load as
current next time with the catalog's hash agreeing.

The `postings` line says more than a row count, because the row count is terms: how many
partitions the corpus is divided into and which chains analysed them. A query has to be split by
one of those chains to match anything, which is what `find --analyzer` is for.

A table is only ever as complete as the objects it was built from, and a locator table is **all
or nothing per manifest** for a reason worth knowing: a redacted part has no bytes to read, so a
manifest that contains one keeps no table and `text show` goes back to searching — which refuses,
naming the redaction. A table with the redacted addresses quietly dropped would have answered
"nothing is there" instead, and an index that changes an answer is worse than no index.

#section("date")

*Write datings; show effective time and why.* Pure · TX-P3.

A **dating** is a record that stands beside a unit rather than inside it. That placement is the
whole design: a unit's `published` and `observed` are fields of its core and therefore inside its
uid, so correcting one by editing the unit would change what the unit *is*. Record 17 says
"somebody dated this, on this evidence" without touching the thing dated, which means a clock
fault in an export can be corrected without rewriting a corpus's identities.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ACTION`], [positional, required], [`set`, `order` or `show`.]),
    ([`TARGET`], [positional, required], [A unit, by uid or label; a part, by `t3:` tid; or a manifest, by `m3:` mid. A part or a manifest dates the *units drawn from it* — a part has no time of its own, because the bytes were not said at a moment, the messages in them were.]),
    ([`RELATION`], [positional], [`order`: one of Allen's seven spellings — `before`, `after`, `meets`, `overlaps`, `during`, `contains`, `equals`.]),
    ([`OTHER`], [positional], [`order`: the second subject.]),
    ([`--axis`], [`said|composed|about`], [Which of a unit's times this is about. Defaults to `said`. Only `said` has an as-recorded value to start from: `composed` is reached through datings on a work's catalogue entity and `about` through datings alone, so both begin undated — which is not a gap. A unit nobody has dated on those axes has no composed or about time, and inventing one from `observed` would assert that a message is about the moment it was sent.]),
    ([`--value`], [`V`], [`set`: an EDTF date (`1611`, `1920~`, `1984-01-01T12:30:00Z`), `offset:MS` for a clock correction, or `<allen>:<target>` for an ordering. The three are told apart by an exact prefix and never by "contains a colon", because an EDTF date-time carries two of them.]),
    ([`--window`], [`FROM..TO`], [Narrow a part target to the units whose recorded instant falls in a millisecond range. The range is matched against the **as-recorded** instant and never the effective one: a window that moved as the datings it selects took effect would select a different set on every pass, and the solve would not converge. An empty range is refused here rather than written and warned about later.]),
    ([`--basis`], [`UID`], [The unit giving the evidence. This is what decides **status**: a dating takes the status of its basis unit, and one with no basis is `speculative` however confident its author. It is the whole mechanism by which "the export header says so" outranks "it must have been about then" without anybody ranking them by hand.]),
    ([`--as`], [`AGENT`], [`set`, `order`: the agent issuing the dating. Required — a dating is an act by somebody, and a default would invent one.]),
    ([`--at`], [`MS`], [The wall clock for the record, in milliseconds. Defaults to now.]),
    ([`--why`], [—], [`show`: print, for each bound, what set it and at what status. Both ends, always: a `measured` instant under a `cited` ceiling is an ordinary thing for a corpus to hold, so printing one chain would be printing the wrong one half the time.]),
    ([`--dry-run`], [—], [Report what would be written, and write nothing.]),
  ),
)

*What a dating cannot do.* It cannot silently override a better-evidenced value. A correction
that is less well evidenced than the bound it would move is **not applied and not discarded**:
it is reported as `SMY-W412`, and the value it would have changed stays as it was. This holds
for `offset:` exactly as it does for an absolute date — an unevidenced offset shifting a
`measured` instant, and relabelling it `speculative` on the way, would be one command erasing a
measurement's standing.

*`date order a before b`* is sugar for `date set a --value before:b`, and writes the same record.
The seven relations are accepted rather than only `before`, because `during` is the commonest of
the other six and restricting the sugar would have made `--value` the only way to say it.

*A dating names no uid of its own in a document.* `@date` is in the surface grammar, so a dating
round-trips through a `.smy` file byte for byte. A `canonical` commitment *on* a dating — rule E's
liveness lock — does not: `@commit` takes a uid or a label, and a dating is named by a `d3:` did.
`smysl commit <did>` accepts one, so the lock can be written, but it needs a CBOR store; the
surface refusal is correct rather than a defect, and it is recorded as an open question.

*Releasing a hold.* Rule E's contentions are **derived and never written**, so `review` cannot
list them and the log does not hold them. The `SMY-W412` that reports a held dating therefore
names the contention id outright, and `smysl resolve` accepts an id rule E derives over the
store as well as one the log records.

#section("measure")

*Text, graph, channel and dialogue measures as derived data units.* Mixed · TX-P8.

A **measure** is a pure function of a library, a scope and a recipe, and its result is a
`@data` unit whose identity is that function's output: same text, same scope, same recipe, same
uid. This build has the seven text-level measures of SMYSL-2.6 — T1 unigram entropy, T2 brotli
rate, T3 match-length entropy rate, T4 Zipf and Heaps, T5 n-gram surprisal with each segment
scored by a model of the others, T6 compression distance between texts, T7 Jensen–Shannon
divergence and collocations — and ten over the units a scope answers with: A1 extraction
density, A2 redundancy, A3 novelty, A4 the spread of statuses, A5 grounding, A6 the Gini of
salience, A7 contention, A8 rate–distortion, A9 the entity graph and A10 dating — and five over
a channel, a source and the target it was carried into: C1 survival, C2 support, C3
inflation, C4 attribution and C5 the ratio of the two texts' compression rates — and six over a
conversation: D1 answers, D2 uptake, D3 persistence, D4 initiative, D5 lexical drift and D6
reversals. All are pure,
which is why `--seed-check` takes every one of them.

*A8* packs the scope at twenty budgets, 5% to 100% of what carrying all of it at full detail
costs, and reports what each loses: the salience mass left out plus half the status weight
left out (`--param steps=N`, `--param lambda=A/B`). The curve is the least loss of any of the
packs within a budget, so it never rises; `D:packed` beside it is each budget's own pack, which
can, since the pack is greedy, and `rises` counts where it did. A scope holding a claim without
the unit that rebuts it ends above 0, because rule R will not ship the claim alone. Its budgets
count bytes (`smysl/utf8-div4`), so a scope whose units are drawn from text in two languages, or
tagged `mul`, is refused (`SMY-E407`).

*A9* reads the entities the scope's units mention (`x.text/mentions`): how many units name each,
its eigenvector centrality among the entities named together, the communities they fall into by
label propagation, and the longest run of events joined by `sequences` and `x.text/precedes`.
The ten entities with the highest degree and centrality are reported by name
(`--param top:k=N`); betweenness costs a pass from every entity and is computed only with
`--param betweenness=true`.

*C1–C5* compare the scope, the **source**, with the scope `--channel` names, the **target**:
`smysl measure C1,C2 --policy strict --scope 'from collection:kjv' --channel 'from
collection:synodal'`. (sq's own `channel:` is a chat conversation, so the target is a second
query rather than a scope form.) Proposition classes are formed over both together under
`--policy`, so a `same-as` edge from a source unit to a target unit is what carries it.
C1 is the share of source classes the target still holds; C2 the share of target units the
source supports, its complement `addition`, and `fabrication` beside it when a model
attested a target unit; C3 how often a target unit's status is above its strongest source
partner's, with every step `delta:-5` … `delta:5` and the `text:mode` changes; C4 how often
the holder changed, entities compared by class. C5 is T2 and T3 of the target over T2 and T3
of the source, from the stored integers; T3 needs 50,000 symbols in every text and is
flagged `t3-not-run` where it has fewer. The two scopes must not share a unit or a part
(`SMY-E489`), and the result is grounded on both saved scopes. A channel measure counts
classes, so it is as good as the `same-as` it is given: accepting every candidate the
`anchored` engine proposes over the Psalms pairs Psalm 51 with the wrong verses of Psalm 50
and leaves C1–C4 exactly as they were.

*D1–D6* read a conversation: a speaker is a unit's `text:speaker`, a time its effective time
on `--axis`, and a response counts only when both its ends are in the scope. D1 is the share
of `question` units something in the scope `answers`, and the median and p90 seconds to the
first answer; an answer said before its question is counted (`inverted`) and given no time.
D2 is, per speaker, the share of their asserted units another speaker elaborates, rebuts,
answers or restates by `same-as`. D3 is how long each proposition class lasts, from its first
utterance to the last unit that is a member or points into one, as a median over classes. D4
is, per speaker, the share of classes they introduced, in reading order, less their share of
the messages the units were drawn from. D5 is the Jensen–Shannon divergence between
consecutive full windows of the text and needs `--level window:<n>`. D6 counts each speaker's
switches between `asserted` and `negated` within a class, in time. D1, D3 and D6 leave undated
units out (`SMY-W415`) and refuse a scope too little of which is dated (`SMY-E482`); D3, D4 and
D6 need `--policy`.

`Mixed` is for the measures the registry is meant to hold later, a neural
surprisal and an embedding distance, which call a model.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`IDS`], [positional, required], [The measures, comma-separated, run and reported in the order given. An id this build does not have is a result too — not run, `SMY-E489` — so a typo stands beside the measures that ran.]),
    ([`--scope`], [`SQ`, required], [An `sq/1` query. A text measure reads its `from`: `from texts`, `from collection:kjv`, `from collection:"kjv/08-rut"`. Anything after the `from` is refused (`SMY-E461`) when a text measure is asked for, because a `where` selects units and a text has none until something is extracted from it; name a narrower text by its alias. A unit measure counts the units the whole query answers with, so `from collection:kjv where text:mode = asserted` is a scope for one; the text is read only when some id reads text.]),
    ([`--channel`], [`SQ`], [The target of a channel measure (C1–C5), an `sq/1` query read as `--scope` is; the scope is the source. Refused when no id asked for compares two scopes.]),
    ([`--policy`], [`POLICY`], [How proposition classes are formed for A2, A3, C1–C4, D3, D4 and D6: `strict`, `component` or `attested:<n>`. There is no default, since the three give three numbers; without one, those measures are not run (`SMY-E481`).]),
    ([`--profile`], [`NAME`], [The granularity profile A1's density is under. Required by A1 (`SMY-E489` without it): a density of units depends on how finely the text was cut into them.]),
    ([`--axis`], [`AXIS`], [The time axis A3's time order, A10, D1, D3 and D6 read: `said` (the default), `composed` or `about`.]),
    ([`--level`], [`LEVEL`], [The segment a measure counts in: `part` (the default), `chapter`, `verse`, `message` or `window:<n>`. The text is read once, at this level, for every id.]),
    ([`--analyzer`], [`CHAIN:STREAM`], [The analyzer chain and stream, `smysl/an-en/1:surface`. Defaults to the chain the texts' language chooses, surface stream. A scope whose texts choose two chains is refused unless this names one (`SMY-E489`), since a statistic over a stemmed and an unstemmed vocabulary at once describes neither.]),
    ([`--param`], [`[ID.]K=V`], [A measure parameter. Unscoped, it goes to every id asked for that takes the key; `T5.order=2` goes to one. A key no id asked for takes is refused before anything runs, so a parameter cannot land in a recipe it does not belong to and move that recipe's hash.]),
    ([`--min-n`], [`[ID=]N`], [The smallest sample a measure accepts, in **its own unit**: tokens for T1, T4, T5 and T7, characters for T2, symbols in every text for T3, texts for T6, units for the A-measures, C1–C4, D1–D4 and D6 (1 by default), full windows for D5 (2). `T3=2` sets one. Below it the measure is not run (`SMY-W485`) rather than reported off a sample its estimator is biased on.]),
    ([`--seed`], [`N`], [The bootstrap seed, 0 by default. It is in the recipe, so two seeds are two units.]),
    ([`--allow-lossy`], [—], [Measure a lossy text too; the result is flagged `lossy-admitted` (`SMY-W408`). Without it a lossy text is refused (`SMY-E480`).]),
    ([`--dry-run`], [—], [Print the values and refusals, and write nothing.]),
    ([`--at`], [`MS`], [The wall clock for the attestations, in milliseconds. Defaults to now.]),
  ),
)

*What is written.* The scope, saved as an `x.query/saved` unit — the results' one ground, so a
measure over a million units carries one uid of grounds and not a million — then each result's
unit and an attestation of this run (`Op::Transformed`, rung `computed`, the recipe's hash). The
report prints each id with its uid, its gist and every number under it, each number rendered
from the integer the payload stores; `--json` gives the same as one object.

*A second run adds no unit.* A result's uid is its recipe, its scope's digest and its value, so
rerunning `measure` over an unchanged library finds every unit already there and says so — `0
new, 4 already in the store` — and appends only the run's attestations. A changed text, a
changed parameter or a new seed is a new unit beside the old one; nothing is overwritten.

#section("assess")

*Assessment keys, reader scores and knowledge states.* Mixed · TX-P9.

An **assessment** asks what a reader got out of a set of texts. `assess key VIEW --policy
strict` reads a view in the store — one `view` printed, or the one `ask` wrote for a dossier —
and keys every `question` among its members that something `answers`, and every dossier slot
that found units; each item records its answers by uid, never by class, and two difficulty
priors: `d_path`, the shortest walk along `grounds` from an answer to a unit drawn from a span,
and `d_spans`, the places in the text that walk reaches. The key is a `@data` unit grounded on
its questions, beside a view of them.

A reader's **responses** are the units the reader attested — `human:<id>` or `model:<id>` —
with an `answers` edge to an item's question. `assess score KEY --reader human:ada` matches
each response to the keyed answers by class under the key's policy, and with `--judge
lexical` also by the nearest answer by BM25 over the whole key (a match, never a `same-as`
written). It reports accuracy, unanswered items apart from wrong ones, **inflation** (a
response at a higher status than the answer it matched), **holder change**, and, when the key
was made with `--scope`, **fabrication**: responses whose class has no member in those texts.
A reader's unit that answers no item is counted and skipped (`SMY-W487`); an item whose
question or answer has since been retracted, superseded or become unfounded is left out
(`SMY-W488`). `assess state` writes the classes the reader reproduced, every member listed,
and `assess diff A B` compares two states by membership, so a class whose id moved because a
smaller member joined is **kept**, not lost and gained.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ACTION`], [positional, required], [`key`, `score`, `state` or `diff`.]),
    ([`TARGET`], [positional, required], [The view id for `key`; the key unit for `score` and `state`; the first state for `diff`. A unit is a uid, a prefix or a label.]),
    ([`OTHER`], [positional], [The second state, for `diff`, and only for it.]),
    ([`--reader`], [`AGENT`], [Whose attested units are the responses. Required by `score` and `state`.]),
    ([`--policy`], [`POLICY`], [`strict`, `component` or `attested:<n>`. Required by `key` (`SMY-E481`), which records it; `score`, `state` and `diff` use the recorded one unless this names another.]),
    ([`--scope`], [`SQ`], [The texts fabrication is judged against (`key`), an `sq/1` query resolved when the key is scored.]),
    ([`--mode`], [`any|all`], [An item is right when any of its answers is matched (the default), or only when all are (`key`).]),
    ([`--judge`], [`accepted|lexical|anchored`], [What matches beyond the store's own `same-as`: nothing (the default), the nearest answer by BM25, or the library's alignment table.]),
    ([`--neighbours`], [`K`], [The lexical judge's nearest units per response, 1 by default.]),
    ([`--dry-run`], [—], [Print the result and write nothing.]),
    ([`--at`], [`MS`], [The wall clock for the attestations, in milliseconds. Defaults to now.]),
  ),
)

The store is `-s`/`--store`, since `diff` takes two positionals. Every unit written carries
an attestation by `tool:smysl-assess` at rung `computed`. `Mixed` is for `key --generate` and
`score --judge model`, which SMYSL-2.6 gives a model and this build does not have yet.

#section("lib")

*Import smysl files into the library; export it as files.* Pure · TX-P11.

`lib` moves records between a library and files, both ways (RFC SMYSL-2.7). **Export** writes
a store as a *collection*: one file per layout key, each closed under the rules that keep a
unit's grounds, edges, attestations, bindings, datings and text with it, and an
`export-index.cbor` written last that lists every file with its BLAKE3, its record count and
its record-set digest. **Import** reads files, directories or collections into a library. Each
file gets one manifest, `import:<name>`, and each of its records is accepted, staged, held
waiting for an id the library does not hold yet (`SMY-W496`), or quarantined because it fails
a check (`SMY-W423`), a span past its part's end (`SMY-E404`) among them. A waiting record is
promoted by the import that brings what it names, so the order files arrive in does not change
what the library ends up holding. Text goes to the object store and the rest to the log, and a
part the library has redacted is dropped at the door (`SMY-W414`).

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ACTION`], [positional, required], [`import`, `status`, `accept`, `discard`, `export`, `verify` or `migrate`.]),
    ([`TARGET…`], [positional], [The files, directories and export indexes to `import` (`-` reads stdin; a directory with an index is a collection, checked against it first); the import's name for `accept` and `discard` (`join:<name>` for its joins); the index, or its directory, for `verify`.]),
    ([`--name`], [`N`], [The import's name (`import`). The first input's stem by default.]),
    ([`--accept`], [—], [Append what passes rather than stage it (`import`). Staging is the default for every source.]),
    ([`--licence`], [`SPDX`], [The licence the manifests record (`import`); `unknown` by default.]),
    ([`--origin`], [`URL`], [Where the files came from (`import`). Otherwise each manifest records its file's name, never its path.]),
    ([`--keep-original`], [—], [Keep each file's bytes at `objects/o3/`, under the BLAKE3 its manifest records (`import`).]),
    ([`--no-join`], [—], [Propose no `same-as` edges to what the library holds (`import`).]),
    ([`--import`], [`NAME`], [Report one import (`status`).]),
    ([`--fail-on-contention`], [—], [Merge nothing if the import would give rise to a new contention (`accept`).]),
    ([`--scope`], [`SQ`], [What to export, required: an `sq/1` query, such as `from library` or `from import:<name>`; `all`; or a unit by uid or label, repeated (`export`).]),
    ([`--layout`], [`single|by-view|by-expression|by-collection|by-time|by-query`], [One file; or one per corpus view, expression, collection (an alias's namespace up to its first `/`), window of effective time, or value of `--group-by` (`export`).]),
    ([`--window`], [`D`], [The width of a `by-time` window: `30m`, `6h`, `1d`, `2w`; a day by default.]),
    ([`--group-by`], [`FIELD`], [The `group by` field `by-query` files by, such as `kind` or `lang`.]),
    ([`--closure`], [`full|ref`], [Every file closed on its own, or every record written once and the index saying which files a file needs (`export`).]),
    ([`--with-views`], [—], [Export the corpus views too (`export`).]),
    ([`--with-packs`], [—], [Export the pack infos too (`export`).]),
    ([`--with-text`], [—], [Export the text of the parts the units are drawn from, where the manifest's carry is `text`, its licence permits it, and the part is not redacted (`export`, a library).]),
    ([`--with-provenance`], [—], [Export the import manifests the records arrived under (`export`, a library). Outside P3.]),
    ([`--with-staged`], [—], [Export staged imports too (`export`, a library).]),
    ([`--with-quarantine`], [—], [Export quarantined records too (`export`, a library).]),
    ([`--with-substrate`], [—], [Export the series substrate's samples, spans and log records under `substrate/`: one file per series or stream, instrument and UTC day, named by its BLAKE3, and a listing of the days held and evicted (`export`, a library). `import` of an export that carries one adds them as a set, and imports nothing if a day file is not its name.]),
    ([`--as-of`], [`EDTF`], [Export only what was known before the end of this date: a record's own clock, a unit's earliest attestation (`SMY-W415` for one with none), and nothing resting on what was not yet known (`SMY-W498`) (`export`).]),
    ([`--target-revision`], [`ID@N`], [Export the selection as revision `N` of schema `ID` writes it, through the schema's lenses (`export`).]),
    ([`--agent`], [`ID`], [The agent of the attestations `--target-revision` adds (`export`); `tool:smysl-lib` by default.]),
    ([`--clock`], [`MS[.N]`], [The clock of those attestations (`export`); by default just after every attestation of what is rewritten.]),
    ([`--budget`], [`N`], [The token budget each file is packed to, for `--format pack` (`export`).]),
    ([`--edges`], [`LIST`], [Edges the closure follows beside `deps` and `grounds`, as `trace --edges` takes them (`export`). Every edge by default.]),
    ([`--unknown`], [`include|drop`], [Records this build cannot interpret: kept in `unattributed.cbor`, or left out and counted (`export`, `SMY-W425`).]),
    ([`--no-verify`], [—], [Write without checking P1 and P3 first (`export`).]),
    ([`--force`], [—], [Write into an output directory that is not empty (`export`). Files the new index does not name are left alone.]),
    ([`--p2`], [`FILE`], [Check P2 for a file, repeated: import it into a scratch library and export it again (`verify`).]),
    ([`--keep-scratch`], [—], [Keep the scratch libraries `--p2` builds (`verify`).]),
    ([`--primary-shards`], [—], [Verify the library's primary shards against their exports instead of a collection (`verify`; `SMY-E505`).]),
    ([`--primary`], [`SHARD`], [Make the shard primary, repeated: its records into the library's unit store (`migrate`; needs `--features store-redb`).]),
    ([`--index`], [`SHARD`], [Make a primary shard an index-mode one again, its log written back out of the unit store (`migrate`).]),
  ),
)

The library is `-s`/`--store`, as for `text`; `import` creates it if it is not there, and the
other actions refuse a directory that is not one. `export` reads any store `-s` names and writes
into `-o DIR`; the four `--with-*` flags that read a library are refused on a plain store. Before
it writes anything it loads the collection into a store in memory and checks **P1** (that store's
record-set digest is the index's) and **P3** (exporting that store again gives the same bytes,
file for file). A CBOR collection that fails either is not written, and `export` exits 9.
`verify` runs the same checks on a collection on disk; every file must match its index
(`SMY-E494` otherwise). `--format` is `export`'s alone among the actions: `cbor` by default;
`surface`, which writes `<slug>.smy` and counts what the surface cannot spell (`SMY-W428`), and
writes an incomplete index if a file does not read back as exactly the rest (`SMY-E424`); or
`pack`, a budgeted, lossy selection per file, outside P1 and P3.

`migrate --primary SHARD` moves a shard's records from its log into the library's unit store,
`index/units.redb`, which is where they are written from then on: an append to the shard is one
transaction in the store, and no log is written. It does so only after a round trip — the
shard's log, its records read back out of the store, and the store's own record hashes must give
one record-set digest — and otherwise puts the store back and exits 9 (`SMY-E505`). The log is
kept, set aside as `<stem>.cbor.pre-primary`, and `log/shards/<stem>.primary` marks the shard.
`migrate --index SHARD` writes the log back out of the store, byte for byte, and removes the
marker. A library with a primary shard opens only in a build with `--features store-redb`, and
any reader of it — in memory, through the unit store, under `--shard` — reads the shard from the
store. `verify --primary-shards` checks each primary shard's export against the store's record
hashes again. Since 1.10.

An import proposes `same-as` edges between the units it brought and the library's: the same
bytes of one part read under two manifests with one gist (`identical-span`), and one entity name
in one language from two expressions. They are staged as `join:<name>`, apart from the import,
and `lib accept join:<name>` merges them. `--scope "from import:<name>"` over a collection
`lib export` wrote resolves to that collection's export roots, so exporting it again with the
index's options gives every file back byte for byte (P3 through a library).

`--target-revision ID@N` writes the selection as an older (or newer) revision of one schema
would have written it. Each unit's revision is inferred from what it holds, and it is read
through the schema's lenses to revision `N`; a unit that changes becomes a new unit, with an
attestation saying it was transformed from the original, and so does each edge and each unit
grounded on one that changed, dependencies first. Commitments, datings, withdrawals,
resolutions and contentions naming an original are left out and counted (`SMY-W491`). A path
back through a lens step with no inverse — a `retire`, or a many-to-one value map — refuses the
export (`SMY-E422`). The index records `derived: target-revision ID@N` and the lens chain's
hash, and P1 and P3 are not claimed: the collection is a rewrite, not a round trip.

#dtable(
  (auto, 1fr),
  (
    ([Action], [Exit]),
    ([`import`], [0 when everything was accepted or was already imported; 10 when anything was staged; 3 under `--strict` when anything was quarantined; 1 when an input did not decode (`SMY-E493`) or a collection did not match its index (`SMY-E494`).]),
    ([`status`], [0. `--json` gives one object per import: its state, manifests and counts.]),
    ([`accept`], [0; 5 under `--fail-on-contention` when the import would give rise to a contention; 2 when the name is not a staged import.]),
    ([`discard`], [0; 2 when the name is not a staged import. The manifests stay, since the files were read, and so does the quarantine.]),
    ([`export`], [0; 3 when a surface file does not read back (`SMY-E424`, the index written incomplete); 9 when a CBOR collection does not verify; 4 when a pack is infeasible; 2 for a missing `--scope` or `-o`, a scope that does not run, a bad `--as-of`, a `--target-revision` revision the store does not declare, or an occupied directory without `--force`; 1 when `--target-revision` refuses (`SMY-E422`).]),
    ([`verify`], [0 when every file matches and P1 and P3 hold, or every `--p2` file comes back, or every primary shard agrees with its export (`--primary-shards`); 9 otherwise.]),
    ([`migrate`], [0; 9 when a shard's round trip does not reproduce its digest (`SMY-E505`, nothing changed); 2 without `--primary` or `--index`, or in a build without `store-redb`; 1 for a shard the library does not have.]),
  ),
)

Importing the same files a second time under the same options changes nothing, and each file
reports `already imported`.

#section("schema")

*Show schema revisions; check the naming rule and lens totality.* Pure · TX-P12.

A schema id evolves by revision, and since FC-9 a declaration carries a field table and the
*lens steps* that read one revision's names as the next's (SMYSL-2.3 A-7, Appendix B). `schema
show` prints an id's revisions, each revision's fields (type, values, `required-from` and its
condition, `retired-in`), its steps with their ops, the chain from each revision to the current
one with its hash, and any fork. `schema check` holds every revision against every earlier one
under rule N: no name given a new meaning except by a declared widening with its paired key,
no retired name reintroduced (`SMY-E426`); each step well formed against the revision it leaves
(`SMY-E471`); forks reported (`SMY-W429`); and every unit the schema governs read through to the
current revision, with any it cannot carry listed (`SMY-W420`).

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ACTION`], [positional, required], [`show` or `check`.]),
    ([`TARGET…`], [positional], [`show ID [STORE]`; `check [ID] [STORE]`. One target is the store unless `-s` gives it, and then it is the id. `check` without an id checks every schema the store declares.]),
  ),
)

`check` exits 3 when rule N or a step fails, as `check` does, and 0 otherwise; warnings do not
change the exit. A unit is governed by the schema declaring its type or, when no schema declares
its type, by the one whose fields declare the payload keys it carries, so a kernel `claim` with a
`text:mode` is read under `x.text/v1`.

#section("migrate")

*Re-derive a schema's units under a newer revision; staged.* Pure · TX-P12.

A lens is a reading: a query reads an old unit as the current revision names it, and nothing
is written. `migrate` is the one command that writes such a reading down. Each unit of the
schema written below the target revision is read through the chain and staged as a new unit,
attested as `Transformed` from the old one with the chain's hash as its recipe, and joined to it
by a `supersedes` edge. Rule M caps each new unit at its grounds, as for any staged batch.
Commitments and datings of the old units are proposed for the new ones, staged with them for
review rather than carried over (`SMY-W472`). Nothing is changed in place: the old units stay,
the supersession pass prefers the new heads, and `smysl relink` re-points references once
`smysl merge --staged` has accepted the batch.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--schema`], [`ID`], [The schema whose units are re-derived. Required.]),
    ([`--to`], [`REV`], [The revision to re-derive them under. Required; the store must declare it.]),
    ([`--agent`], [`ID`], [Whose migration it is; `tool:smysl-migrate` by default.]),
    ([`--clock`], [`MS[.N]`], [The attestations' clock; by default one past the store's latest.]),
    ([`--dry-run`], [—], [Report what would be staged and stage nothing.]),
    ([`STORE`], [positional], [The store to migrate.]),
  ),
)

`migrate` exits 10 when it stages, 11 when rule M lowered a unit, 0 when there is nothing to
migrate or under `--dry-run`, and 1 when the store does not declare the target revision
(`SMY-E466`) or a unit lacks a key the target requires and no `default` supplies
(`SMY-E473`, which a model recipe would be needed for and this build does not offer).

#section("tel")

*Read telemetry into a library; the value in force at an instant; window evidence; detectors;
investigations; traces; check a profile.* Pure · TL-P2 to TL-P9.

`tel read READER FILE...` reads platform exports with one of SMYSL-3's object readers. `k8s/1`
reads `kubectl get -o json` lists, objects and watch events; `zabbix/1` reads `host.get` and
`item.get` exports. Each object the profile selects becomes a snapshot in the library:

- a part (the object with noise removed and keyed arrays keyed);
- a manifest under the object's alias, chained to the one before;
- the object's `x.tel/series` unit;
- the `x.tel/change` and `x.tel/recreate` units that say what changed since the previous
  snapshot of that object.

A snapshot that differs from its predecessor only in noise is nothing: no part, no manifest. A
Secret's `data` and `stringData` are never read. Chapter 38 explains what a snapshot is.

Without `--yes` nothing is written to the library, not even the directory. The units are
staged in `.smysl/staged.smy` for review, and the manifests that would be written are printed.
The same command with `--yes` writes those manifests, by the same ids, and commits the units.
`tel profile check FILE|NAME` validates a profile and prints its name, scheme and hash, the
hash every manifest it reads records.

The series readers write samples, not snapshots (TL-P3, chapter 38). `prom/1` reads one
Prometheus scrape, text 0.0.4 or OpenMetrics, taken at `--at`. `otlp/1` and `otlp-json/1`
read OTLP metrics exports. `zabbix/1` with `--items` reads `history.get` exports against
their `item.get`. With `--yes` the samples go to `<library>/index/series.redb`, and the facts
they establish are committed with their `x.tel/of-series` relations: `x.tel/reset`,
`x.tel/stale` and Zabbix's `x.tel/series-meta`. Without `--yes` nothing is written, and each
file is still judged after the ones before it. Reading an export twice adds nothing.

The trace readers write spans, not units (TL-P9). `otlp-traces/1` reads OTLP traces protobuf
and `otlp-traces-json/1` OTLP/JSON. With `--yes` each span goes to the substrate as an event,
and each span stream (a resource and scope) is committed as an `x.tel/series` with its
lineage. `tel trace TRACE-ID` prints a trace's spans from the substrate as a tree, each under
its parent. With `--yes --at MS` it commits them as `x.tel/span` units, with `x.tel/precedes`
from each parent to each child. `SMY-W617` names a span held twice with different contents, and
`SMY-W605` an hour of the trace that was evicted.

`journald/1` reads `journalctl -o json` and `cloudevents/1` CloudEvents JSON (one event, a
batch or JSON lines). Each entry or event is an event of the substrate too, never a unit, and
each stream (a host and unit, or a source and type) is an `x.tel/series`. `tel templates STREAM
FROM TO` runs Drain over the stream's messages in `[FROM, TO)` and prints one line per
template, with its count. With `--yes --at MS` each is committed as an `x.tel/log-template`,
`derived`. `tel check` recomputes templates as it does windows.

`tel similar EPISODE` ranks the library's other episodes by how alike their features are: the
series, changes, anomalies and alerts that are members of each, and the log templates over its
window. Each line gives the MinHash similarity out of 128, the exact Jaccard index it
estimates, and the episode's label. When the nearest carry labels, the most common is printed.
It writes nothing.
`--similarity tel/minhash/2?…` reads two more kinds of feature (1.21). `templates=novel` keeps
a template only when the stream's previous window has none of its family, or when its rate rose
more than `rise=` times (4 by default). `kinds=on` adds each anomaly's metric name without its
labels, so one fault on two services shares a feature. `min=N` (1.22) reads a template counted
fewer than `N` times in its window as absent.

`tel at SERIES MS` prints the value in force at `MS`, the last sample at or before it, for each
instrument the series has samples from. `SERIES` is a series uid or `<scheme>:<key>`. A stale
or no-value sample is printed as `stale` or `no-value`, and one its source marked as a reset is
marked `(reset)`. A reset that `tel read` found is a unit, `x.tel/reset`, not a mark on a
sample.

`tel window SERIES FROM TO` materialises window evidence over `[FROM, TO)`: one `x.tel/window`
per instrument, carrying the digest of its samples and their exact summary (`measured`). With
`--sketch ALPHA` it carries a DDSketch's quantiles at `--qs` instead (`derived`). A window has
no surface form, so nothing is staged: without `--yes` the uids it would commit are printed,
and with `--yes --at MS` they are committed with their `x.tel/of-series` edges, attested as
rule TW requires. `tel read zabbix/1 --trends` makes each hour of a `trend.get` export a `cited`
platform window the same way.

`tel check` checks a library's windows: rule TW (`SMY-E603`), windows of one key that disagree
(`SMY-W614`), and each window recomputed from the substrate (`SMY-E604` if it is another unit,
`SMY-W605` if its samples are gone). From 1.18 it checks `x.tel/info` statistics the same way,
by rule TI, recomputing a template entropy from its templates, and says `SMY-W704` once per
recipe id this build does not have. It then lists the derived contentions, each with whether a
resolution has reviewed it:

- rival explanations (kind 6);
- witness conflicts (kind 7): two independent series of one quantity whose preferred windows
  over one span and recipe disagree.

It exits 3 on an error.

`tel detect RECIPE` runs a detector. `RECIPE` is an HJSON file naming it and its parameters, for
example `{ detector: pelt/1, penalty: 10, min_size: 3 }`. A parameter left out takes its default,
and an unknown one is refused. The detectors are:

- `cusum/1` and `pelt/1`, regimes of a series' level, as `x.tel/segment`;
- `mad/1`, points far from a declared baseline window, as `x.tel/anomaly`;
- `episode/1`, the library's changes and anomalies close in time, as `x.tel/episode`;
- `baro/1`, the series that moved most after an instant, as ranked `x.tel/hypothesis`.

Every output is `derived`. Without `--yes` the outputs are staged for review (exit 10), and with
`--yes --at MS` they are committed with their edges.

`tel calibrate RECIPE --series S… --window REF-FROM-TO… --rate R` sets the threshold of `mad/1`,
the `h` of `cusum/1` or the `penalty` of `pelt/1` from fault-free windows (RFC SMYSL-3 §21.1).
Each `--window` is one trial, a reference `[REF, FROM)` and a test `[FROM, TO)` over every
series. The answer is the least value on a decimal ladder (1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8 ×
10^e) at which at most `⌊R · n⌋` of the `n` trials alarm. It is printed as a recipe `tel detect`
takes, and nothing is written. With `--each`, every series and instrument gets its own value,
one recipe line each followed by the series and instrument. The rate is then held over the
windows jointly, and a series that alarmed in none of them keeps the recipe's value and is
reported as uncalibrated. `--margin M` holds the windows to `R / M`, leaving room for values
carried to other data. A `cusum/1`, `pelt/1` or `mad/1` recipe, for `tel detect` or `tel
calibrate`, may carry `floor: resolution`: the detector's scale is then at least the smallest
step between the series' distinct values, so a flat stretch is not read as infinitely precise.
`floor: spread` holds it at a tenth of the series' standard deviation instead, for float-valued
series (RFC SMYSL-3 §21.2). `step: MS` reads the series at one sample every `MS`, each window's
buckets aligned to its start: `agg: last` (the default) takes each bucket's last sample, as a
scraper at that interval would, and `agg: mean` or `agg: max` a rollup at the bucket's start.
Both keys go into the recipe each output records. Under `step`, `tel calibrate` refuses, with
exit 1, a window that holds fewer than 20 points (1.21). An argument not admitted is exit 2, and
a rate the ladder cannot meet is exit 1.

`tel info RECIPE --series S… --during FROM-TO` computes an information measure (RFC SMYSL-5)
over each series and its instruments, or `--instrument I` alone. `RECIPE` is an HJSON file, for
example `{ stat: mi/1, step: 60000, bins: "rank:4", lag: "-10..10", null: 200 }`. The statistics
are `ent/1`, `perm/1`, `jsd/1` (against its `ref` window), `mi/1` (against `--with S2`, and
`--with-instrument I2`) and `tent/1` (over a log stream's templates, which it materialises and
commits first when the library has none of the window). Each is an `x.tel/info` unit, `derived`.
A recipe not admitted is `SMY-E702` (exit 2); a window that cannot give the statistic is
reported as `SMY-W703` or `SMY-E701` and writes nothing. Without `--yes` nothing is written,
and with `--yes --at MS` the units are committed with their `x.tel/of-series` edges.

`tel investigate ACTION` keeps an investigation's ledger. Each operation commits at once,
attested by `--as` at `--at`.

- `open QUESTION [--rotation R]` writes an `x.tel/investigation`.
- `consult INV UNIT…` writes an `x.tel/consulted` edge per unit.
- `hypothesis INV CLAIM` writes an `x.tel/hypothesis`, `during` the investigation. It takes:
  - `--explains U…`, what it explains;
  - `--ground U…`, the evidence it rests on;
  - `--quote Q…`, the numbers it quotes;
  - `--target U`, what it is about.
- `probe INV WHAT` and `action INV WHAT [--confirmed-by H]` write an `x.tel/probe` or
  `x.tel/action`, with `--output TID`.
- `close INV` writes the closed investigation, superseding the open one.
- `show INV [--lookback MS]` writes nothing. It prints the report: hypotheses with their
  effective status and any `SMY-W606`, probes, actions, consulted, unused and unexplored
  evidence, and rival explanations. For each series the evidence is about, it prints how many
  independent witnesses its quantity has and the common transport, followed by the witness
  conflicts on that evidence. Last come the gaps: each window it consulted or cited whose
  samples the substrate does not hold, as `SMY-W605`.

Probes and actions are attested as imported at the computed rung, because a tool ran them. The
rest are authored at the document rung.

`tel declare WHAT` records lineage no export states, authored by `--as` at `--at`:

- `instrument ROLE KEY [VERSION]` writes an `x.tel/instrument`, and with a version its
  `x.tel/instrument-meta` at `--at`.
- `measured-by SERIES INSTRUMENT` says what measured a series at its origin.
- `via FROM TO` says that what `FROM` measured or carried passed through `TO`.
- `same-quantity SERIES SERIES` says the two measure one quantity in one unit. Either order
  writes the same relation.

A series is a uid or `<scheme>:<key>`, and an instrument is a uid or its key. Both must already
be in the library. A key that two roles share is refused, and you name the instrument by its uid.

`tel witnesses SERIES` writes nothing. It prints the quantity the series measures (it and every
series joined to it by `same-quantity`), and the quantity's independent witnesses, each with
what measured it. It also prints common transport, origins carried by more than one path, and
series with no origin (`SMY-W609`). It exits 1 when the series is not in the library.

`tel evict --older-than DUR --at MS` is retention, rule TL. Every chunk of samples whose span
ends at or before `--at` less `DUR` is deleted from the substrate and recorded as evicted. A
chunk holding anything younger is kept whole. So are the part texts of telemetry snapshots taken
before the bound, except each object's latest and any part another manifest names. It writes no
record and touches no unit: evidence
over evicted samples keeps its status, and `tel check` reports it as `SMY-W605`. Without `--yes`
it prints what it would evict and removes nothing.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ACTION`], [positional, required], [`read`, `at`, `window`, `check`, `detect`, `investigate`, `declare`, `witnesses`, `evict`, `trace`, `templates`, `similar` or `profile`.]),
    ([`ARG…`], [positional], [`read`: the reader (`k8s/1`, `zabbix/1`, `prom/1`, `otlp/1`, `otlp-json/1`, `otlp-traces/1`, `otlp-traces-json/1`, `journald/1`, `cloudevents/1`), then the files. `trace`: a trace id, 32 hex digits. `templates`: a stream, then `FROM` and `TO` in epoch ms. `similar`: an episode uid. `at`: a series and an instant in epoch ms. `window`: a series, then `FROM` and `TO` in epoch ms. `detect`: the recipe file. `investigate`: the action, then its arguments. `declare`: what is declared, then its arguments. `witnesses`: a series. `profile`: `check` and a profile file or shipped name.]),
    ([`--profile`], [`P`], [A shipped profile (`k8s-deployments/1`, `k8s-statefulsets/1`, `k8s-daemonsets/1`, `k8s-pods/1`, `k8s-services/1`, `k8s-nodes/1`, `zabbix-hosts/1`, `zabbix-items/1`) or an HJSON profile file. Required for the object readers; it must be for the reader's scheme.]),
    ([`--at`], [`MS`], [When the snapshots were taken, epoch milliseconds, and for `prom/1` the scrape instant. Required for `read`: nothing here reads a clock.]),
    ([`--licence`], [`SPDX`], [The manifests' licence. Required for the object readers, as `text add` requires it.]),
    ([`--zabbix-api`], [`VERSION`], [The Zabbix API version the export came from (`apiinfo.version`). Required for `zabbix/1`: 6.x, 7.x or 8.x.]),
    ([`--job`, `--instance`], [`JOB`, `INSTANCE`], [`prom/1`: the target's labels, which the exposition does not carry and every series key includes. Required.]),
    ([`--instrument`], [`I`], [`read`: the key of what an OTLP, journald, CloudEvents or Zabbix export was read from, such as `otel-collector:c1`, `journald:h1` or `zabbix-server:main`. Required for those readers. `at`, `window` and `templates`: an instrument uid, to ask one instrument only.]),
    ([`--items`], [`FILE`], [`zabbix/1`: the `item.get` export (with `selectHosts`) the files' history belongs to. With it, the files are `history.get` exports.]),
    ([`--trends`], [—], [`zabbix/1` with `--items`: the files are `trend.get` exports, each hour a `cited` window.]),
    ([`--sketch`], [`ALPHA`], [`window`: a DDSketch of this relative accuracy, 0.001 to 0.5, rather than the exact summary.]),
    ([`--qs`], [`Q,…`], [`window --sketch`: the quantile ranks. Default `0.5,0.9,0.95,0.99`.]),
    ([`--series`], [`SERIES` (repeatable)], [`detect`: a series to run over, as a uid or `<scheme>:<key>`. Required, except for `episode/1`.]),
    ([`--during`], [`FROM-TO`], [`detect`: the window, epoch ms. Required, except for `baro/1`, which takes its window from its `at`.]),
    ([`--trigger`], [`UID`], [`detect` with `baro/1`: the unit the ranking answers, such as an episode or an alert. Each hypothesis is grounded on it.]),
    ([`--as`], [`AGENT`], [`investigate` and `declare`: who did it or says so, `human:<handle>` or a model agent such as `model:<name>`. Required, except for `show`.]),
    ([`--rotation`], [`NAME`], [`investigate open`: the on-call rotation the investigation belongs to.]),
    ([`--explains`, `--ground`], [`UID` (repeatable)], [`investigate hypothesis`: what it explains, and the evidence it rests on.]),
    ([`--quote`], [`UID#FIELD=VALUE` (repeatable)], [`investigate hypothesis`: a number it quotes, as rule TQ checks it.]),
    ([`--target`], [`UID`], [`investigate hypothesis`: what it is about, usually a series. Default: the first `--explains`.]),
    ([`--output`], [`TID`], [`investigate probe` and `action`: the part holding the redacted output.]),
    ([`--confirmed-by`], [`HANDLE`], [`investigate action`: who confirmed an unsafe command.]),
    ([`--lookback`], [`MS`], [`investigate show`: how far before the opening to look for unexplored evidence. Default one hour.]),
    ([`--top`], [`N`], [`similar`: how many episodes to print. Default 5.]),
    ([`--seed`], [`S`], [`similar`: the MinHash seed, which is part of its recipe. Default 0.]),
    ([`--similarity`], [`RECIPE`], [`similar`: the similarity recipe, `tel/minhash/1?seed=S` or `tel/minhash/2?seed=S&templates=overlap|novel&rise=N&kinds=on|off&min=N`. Not with `--seed`. Default `tel/minhash/1?k=128&seed=0`. (1.21)]),
    ([`--older-than`], [`DUR`], [`evict`: the retention bound before `--at`, a whole number and `s`, `m`, `h`, `d` or `w`. Required.]),
    ([`--yes`], [—], [Write the snapshots and commit the units, rather than staging them and writing nothing. `evict`: evict, rather than report what would go. `trace` and `templates`: commit the units, with `--at`.]),
    ([`-s, --store`], [`LIB`], [The library. Created by the first `--yes`.]),
  ),
)

`tel read` exits 0 when it commits, 10 when it stages, and 2 when a required flag is missing,
the reader is not a telemetry reader, or the profile is for another scheme. `tel at` exits 0
when some instrument has a sample at or before the instant, and 1 when none has or the library
has no substrate. `tel window` exits 0 when it printed or committed, and 1 when the series has
no sample or the accuracy is out of range. `tel check` exits 3 when any window is in error. It reports
`SMY-W608` for a keyed array it could not key, `SMY-W613` for a number out of `dec`'s range,
and `SMY-W610` for an object whose previous snapshot was read under another profile. That
boundary is recorded and not diffed.

#section("lsp-server")

*Serve the language server protocol over stdio, for an editor.* Pure · LS-P1.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--stdio`], [—], [Serve over stdin and stdout: the only transport, and the default.]),
    ([`--library`], [`DIR`], [A library to read, without opening it, for references into it; else the editor's root folder.]),
    ([`--debounce-ms`], [`N`], [Check a document this long after the last of a burst of changes; 150.]),
    ([`--log-file`], [`PATH`], [Log here instead of stderr.]),
  ),
)

An editor starts `smysl lsp-server` and speaks LSP 3.17 to it (RFC SMYSL-6). For `.smy` and
`.smysl` documents it publishes what `smysl check FILE` reports, each finding placed on the
record it names, and for `.sq` documents the query's parse error. Hovering a unit, a reference
or a `b3:` uid shows its status, effective status, gist and token count, grounds, rebuttals and
source; go to definition, find references and the outline work within a document. It completes
record types, header keys, statuses, labels and relation kinds, formats as `smysl fmt` does but
refuses (and says why) when a comment or a record would be lost, and offers three quick fixes:
lower a status to satisfy rule M, correct a misspelt label, declare an extension relation kind.
None raises a status. A `b3:` reference into the workspace, `--library` or else the editor's
folder of documents, resolves in all of these, and a `.sq` query is planned against it. A
library is read without being opened, so nothing in it changes. Editor recipes are in
`Documentation/SMYSL-6_RFC/EDITORS.md`. It writes nothing to disk, and
stdout carries the protocol only. Exit 0 after the editor's `shutdown` and `exit`; 1 when the
editor exits without `shutdown`, closes the stream first, or sends a frame that is not JSON-RPC.
A build without the `lsp` feature exits 2 and says so. Helix, in `languages.toml`:
`[language-server.smysl]` with `command = "smysl"` and `args = ["lsp-server"]`.

#section("keygen")

*Make a signing key for an agent; print its key file entry.* Pure · SG-P3.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--agent`], [`AGENT` (required)], [The agent the key signs as.]),
    ([`--out`], [`FILE` (required)], [Where to write the signing key. Created owner-only (0600 on Unix); a file that exists is refused.]),
  ),
)

Draws 32 bytes from the operating system, writes the signing key to `--out`, and prints the
public key's entry for `.smysl/keys.hjson` on stdout. Exit 0, 1 when the file cannot be
written or exists, 2 on an agent id that does not parse.

#section("sign")

*Sign a store's attestations by a key's agent.* Pure · SG-P3.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--key`], [`FILE` (required)], [The signing key, as `keygen` wrote it.]),
    ([`--sigs`], [`FILE`], [The signature file; `<store>.sig` by default, `<library>/log/sigs.cbor` for a library.]),
    ([`PATH`], [positional, or `-s`], [The store to sign.]),
  ),
)

Signs every attestation by the key's agent that this key has not signed, and rewrites the
signature file whole, sorted and without duplicates. Other agents' attestations are left to
their keys.

#section("verify")

*Verify a store's signatures against a key file.* Pure · SG-P3.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--mode`], [`advisory|selective|strict`], [What to require; `advisory` by default.]),
    ([`--keys`], [`FILE`], [The key file; `.smysl/keys.hjson` beside the store (inside a library) by default.]),
    ([`--agent-prefix`], [`PREFIX` (repeatable)], [`selective`: require signatures from agents whose ids start with `PREFIX`.]),
    ([`--status-at-least`], [`STATUS`], [`selective`: require signatures on attestations of units at or above `STATUS`.]),
    ([`--sigs`], [`FILE`], [The signature file, as for `sign`.]),
    ([`PATH`], [positional, or `-s`], [The store to verify.]),
  ),
)

Exit 0 when the store passes the mode, 1 when it does not or the signature file does not
parse, 2 on a usage error or a key file that is missing or malformed. A forged, revoked,
over-cap or misattributed signature fails every mode; an unsigned attestation, or one signed
with a key the file does not hold, is a warning in `advisory` and an error in `strict` and in
`selective`'s scope. Chapter 21 walks through it.

#section("keys")

*List, add, revoke and rotate the key file's keys; check a store's signatures against it.* Pure · TR-P3.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`ACTION`], [positional, required], [`list`, `add`, `revoke`, `rotate`, or `check STORE`.]),
    ([`--keys`], [`FILE`], [The key file; `.smysl/keys.hjson` here by default (for `check`, beside the store).]),
    ([`--entry`], [`FILE`], [`add`: entries as `keygen` prints them, one a line; `-` reads stdin.]),
    ([`--agent`], [`AGENT`], [`add` with `--ed25519`, and `rotate`: the key's agent.]),
    ([`--ed25519`], [`KEY`], [`add`: the public key, `hex:` or `base64:`, raw or SubjectPublicKeyInfo DER.]),
    ([`--max-status`], [`STATUS`], [`add`, `rotate`: the highest status the key vouches for.]),
    ([`--not-before`, `--not-after`], [`MS`], [`add`: a key valid only for attestations whose clock is in the range.]),
    ([`--kid`], [`KID`], [`revoke`: the key, by id or an eight-digit prefix.]),
    ([`--after`], [`MS`], [`revoke`: refuse signatures on attestations at or after `MS`.]),
    ([`--compromised`], [—], [`revoke`: refuse every signature the key made, since a stolen key can backdate.]),
    ([`--reason`], [`TEXT`], [`revoke`: why.]),
    ([`--out`], [`FILE`], [`rotate`: where the new signing key goes, owner-only.]),
    ([`--rewrite`], [—], [Rewrite a key file whose comments would be lost.]),
    ([`--sigs`], [`FILE`], [`check`: the signature file, as for `sign`.]),
  ),
)

`rotate` makes a key for the agent, adds it, and revokes the agent's active keys for
attestations from now on, in one write: signatures made before stay valid. The file is
rewritten whole, through a temporary file and a rename, keeping its permissions; a comment past
its leading `#` lines would be lost, so that is refused without `--rewrite`, naming the line
(RFC SMYSL-8 §6).

#section("bench")

*Rates per stage on seeded workloads, for this machine.* Pure · PF-P2, PF-P3, PF-P5.

#dtable(
  (auto, auto, 1fr),
  (
    ([Flag], [Value], [Meaning]),
    ([`--workload`], [`all|ledger|check|pack|tel|text|doc|lib|query|measure|sign`], [What runs; `all` by default. The table below says on what.]),
    ([`--size`], [`s|m|l`], [How big each workload's data is (below); `s` by default.]),
    ([`--claims`], [`N`], [W-S at `N` claims instead, for a scaling ladder.]),
    ([`--repeats`], [`N`], [Timed passes after the untimed one; 5 by default.]),
    ([`--seed`], [`S`], [The workloads' seed; 11 by default. One seed, one digest.]),
    ([`--out`], [`FILE`], [Also write the result to `FILE` as JSON, schema `smysl-bench/1`.]),
    ([`--against`], [`FILE`], [Compare the run with a baseline, a saved result from this machine (below).]),
    ([`--estimate`], [`FILE`], [How much of one core a deployment needs at the run's rates (below).]),
    ([`--from`], [`FILE`], [With `--against` or `--estimate`: use this saved result instead of running.]),
  ),
)

#dtable(
  (auto, auto, 1fr),
  (
    ([Workload], [Data (`s` / `m` / `l`)], [What a pass does]),
    ([`ledger`], [W-S: 10#super[3] / 10#super[4] / 10#super[5] claims], [The ledger step at every claim: a hypothesis built, appended, its quotes verified. Then, in passes of their own, the same steps committed as an agent commits them (`ledger.commit`): staged against the store's kept check, appended, the check advanced.]),
    ([`check`, `pack`], [W-S], [Calls over the store, as many as make 200 ms.]),
    ([`tel`], [W-T: 10#super[3] / 10#super[5] / 10#super[6] records], [A telemetry incident (spans, logs, metric samples, Kubernetes snapshots around one fault) read, recorded and added to a substrate.]),
    ([`text`], [W-D: 0.1 / 5 / 50 MB; W-C: 10#super[3] / 10#super[5] / 10#super[6] messages], [A generated book in three scripts and a Telegram chat added to libraries, a unit a verse appended, the index completed.]),
    ([`doc`], [W-S], [A CSV of readings imported, and W-S's claims staged as one document's batch.]),
    ([`lib`], [W-L: 10#super[2] / 10#super[3] / 10#super[4] files], [Small CBOR documents whose claims ground on one another, imported as a library.]),
    ([`query`], [W-Q: 100 queries over W-S and W-D], [Finds, filters, walks and packs at three budgets.]),
    ([`measure`], [W-D], [The text measures T1 to T7; T3 declines at `s`, whose books are too short.]),
    ([`sign`], [W-S], [Every record signed and its signature verified.]),
  ),
)

`ledger`'s headline is ledger steps a second (RFC SMYSL-11 §3), and `ledger.commit` beside it is
what an agent pays to commit one, its check included; every other workload's headline is what it
does a second over the pass, and beside each headline is every stage the pass did work in, each
over its own busy time, with its p50, p90 and p99 latency. `check` and `pack` report the time of
one call. The library workloads keep their libraries in a directory under the system's
temporary one, removed when the command ends. Each rate is the
median of the timed passes, with its minimum, maximum and coefficient of variation; one above
10 % is marked `UNSTABLE`. The table goes to stdout, or the JSON with `--json`, and every result
carries the workload's BLAKE3 digest and the machine's fingerprint: CPU, cores, memory, OS,
compiler, commit, features and build profile. Rates from two machines are not comparable. A
debug build refuses, exit 2; nothing is written but `--out`.

*Against a baseline* (RFC SMYSL-11 §4.5). `--against FILE` matches the run's workloads to the
baseline's by workload, size and seed and compares each stage's median. A stage is *flagged* when
its rate fell by more than 10 % and by more than three times the larger CV of the two runs; a
flag is reported, not a failure, and the exit is 0. A baseline from another machine or build
profile (OS, architecture, CPU, cores, memory, profile) is refused, exit 1, before anything runs;
a different version, commit, compiler or feature set is reported, since that is what a release
changes. A workload whose digest changed is a different workload, named and not compared. The
result is committed at a release cut as `Documentation/perf/<version>-<fingerprint>.json`.

*Sizing* (§4.6). `--estimate FILE` reads a deployment: an HJSON object from stage to arrival
rate, `N/s`, `N/min`, `N/h` or `N/d` in the stage's own unit, or a bare number a second.

```hjson
{
  ingest.tel: 2000/s
  ledger.step: 300/h
  query: 30/min
}
```

The answer is the sum, over the stages, of the rate needed over the rate measured, as a share
of one core, with the stage that dominates named. A stage's rate is taken from the run where it
is the headline, else the first that measured it. It is first-order and says so: contention and
caches are ignored, and the deployment's work is taken to look like the workloads'. With
`--from`, a committed baseline sizes a deployment without running anything; with `--json`,
`against` and `estimate` are keys beside the result's own.

// ═══════════════════════════════════════════════════════════════════════
// Appendix B — Full Diagnostic Code Reference
// ═══════════════════════════════════════════════════════════════════════

#appendix(letter: "B", title: "Full Diagnostic Code Reference")

Every diagnostic `smysl` can emit has a stable code, declared once in the `registry!`
macro invocation in `crates/smysl-core/src/diag.rs` and never reused. The registry is
single-sourced: wire string, severity, group, and one-line meaning all come from that one
place, and two tests (`the_registry_is_the_size_it_is_meant_to_be` in `smysl-core`, and
`facade_reexports_the_diagnostic_registry` in the facade) assert the count below stays at 156. Codes are grouped exactly as the source groups them; group membership is
reporting structure only; it carries no weight on the wire.

#dtable(
  (auto, auto, 1fr),
  (
    ([Group], [Count], [Covers]),
    ([Parse], [7], [Surface and CBOR parsing; deterministic-encoding and float-quantisation rules.]),
    ([Identity], [7], [Dangling references, dependency cycles, hash and uid integrity, index staleness.]),
    ([Lod], [7], [Granularity and level-of-detail shape rules — gist, body, detail, closure.]),
    ([Epistemics], [6], [Rule M and rule T — status versus grounds, versus the authoring rung.]),
    ([Merge], [6], [Retraction, supersession, and the contentions merge materialises.]),
    ([PackRender], [5], [Budget feasibility and render-time rule V1/V2 enforcement.]),
    ([Extension], [4], [Rule X — unknown schemas and relation kinds at the extension boundary.]),
    ([Provider], [7], [The model boundary — reachability, offline, context limits, ingest repair.]),
  ),
)

#subsection("Parse — surface and codec")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E001`], [error], [Surface parse error.]),
    ([`SMY-E002`], [error], [Unsupported kernel major version.]),
    ([`SMY-E003`], [error], [Unsupported format version.]),
    ([`SMY-E004`], [error], [Malformed CBOR envelope — or, since 0.3, nesting deeper than 128. The reader walks containers recursively, so an unbounded depth let deeply nested input overflow the stack and *abort the process*, which is worse than an error because it cannot be caught. 128 is far above anything real: the deepest shape the kernel defines is three levels.]),
    ([`SMY-W014`], [warning], [Unknown envelope type code — preserved verbatim, skipped semantically. Reported by `check` since 0.2; before that the code existed and nothing emitted it, so an unknown record was preserved in silence.]),
    ([`SMY-E080`], [error], [Non-deterministic encoding (key order, indefinite length, non-shortest int, null optional, non-NFC text).]),
    ([`SMY-E081`], [error], [Float not binary32 or not quantised to 1/1024.]),
  ),
)

#subsection("Identity — hash and integrity")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E060`], [error], [Dangling reference.]),
    ([`SMY-E061`], [error], [Cycle in deps.]),
    ([`SMY-W062`], [warning], [Cycle in causes or sequences.]),
    ([`SMY-E070`], [error], [Hash mismatch — recomputed uid differs from stored uid.]),
    ([`SMY-E071`], [error], [Truncated uid in a canonical record.]),
    ([`SMY-E072`], [error], [Ambiguous uid prefix.]),
    ([`SMY-W110`], [warning], [Stale or corrupt index — rebuilding.]),
  ),
)

#subsection("Lod — granularity and shape")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E020`], [error], [L1 closure violation — body references a uid absent from deps or grounds.]),
    ([`SMY-E021`], [error], [Missing gist.]),
    ([`SMY-E022`], [error], [Gist exceeds `l0_max`.]),
    ([`SMY-E023`], [error], [`detail` without `body`.]),
    ([`SMY-W024`], [warning], [Gist appears to depend on body (heuristic; confirm via `attest`).]),
    ([`SMY-E040`], [error], [Multi-assertion body under single-assertion admission.]),
    ([`SMY-W041`], [warning], [Body outside `l1_range`.]),
  ),
)

#subsection("Epistemics — rules M and T")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E030`], [error], [Rule M violation — status exceeds weakest ground.]),
    ([`SMY-E031`], [error], [`derived`/`inferred` with empty grounds.]),
    ([`SMY-E032`], [error], [`measured`/`cited` without source.]),
    ([`SMY-E033`], [error], [Rule T violation — status exceeds the ceiling for the attestation's rung.]),
    ([`SMY-E034`], [error], [`unfounded` authored.]),
    ([`SMY-W035`], [warning], [`measured` with `op: Authored` rather than `Imported`.]),
    ([`SMY-W036`], [warning], [Rule M applied at ingest — status lowered to what its grounds support.]),
  ),
)

#subsection("Merge — retraction, supersession, contention")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E050`], [error], [Orphaned grounds — all grounds retracted under strict.]),
    ([`SMY-E051`], [error], [Retraction authority not satisfied.]),
    ([`SMY-W052`], [warning], [Retracted unit retained under advisory.]),
    ([`SMY-W053`], [warning], [Concurrent supersession materialised as a contention.]),
    ([`SMY-W054`], [warning], [Label and uid do not correspond one to one — two labels for one unit, or one label for two.]),
    ([`SMY-W055`], [warning], [Agent contention rate exceeds `--max-contentions-per-agent`.]),
    ([`SMY-W056`], [warning], [A withdrawal names a `retracts` or `supersedes` edge, which cannot be withdrawn; it is kept and has no effect.]),
    ([`SMY-W057`], [warning], [A unit is more committed than the weakest thing it rests on.]),
    ([`SMY-W058`], [warning], [Two agents' latest commitments to one unit disagree; merge reports it rather than picking.]),
  ),
)

#subsection("PackRender — budget and render-time rules")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E200`], [error], [Pack infeasible — C3/C4/C5 unsatisfiable; reports minimum feasible budget.]),
    ([`SMY-E201`], [error], [Focus unit absent from store.]),
    ([`SMY-E203`], [error], [A reservation leaves no budget to pack into — `--reserve` is the whole of `--budget` or more.]),
    ([`SMY-W111`], [warning], [The log holds records more than once; `compact` removes them. Only a store written before 1.4 can.]),
    ([`SMY-W202`], [warning], [Greedy mode above `exact_threshold`; optimality gap reported.]),
    ([`SMY-E210`], [error], [Rule V1 — profile lacks a rendering for some status.]),
    ([`SMY-W211`], [warning], [Rule V2 — contentions suppressed; recorded in output metadata.]),
  ),
)

#subsection("Extension — rule X")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-W010`], [warning], [Unknown schema — degraded fidelity (rule X). Two cases: a type this *build* does not know, reported always; and a type the named `--as` consumer does not implement, reported only when one is named. The first covers a kernel type added by a later version, which decodes and round-trips rather than failing.]),
    ([`SMY-E011`], [error], [Rule X violation — unrecognised payload dropped on re-emission.]),
    ([`SMY-E012`], [error], [Extension schema attempts to weaken a kernel rule.]),
    ([`SMY-W013`], [warning], [Unknown relation kind treated as `elaborates` for closure.]),
    ([`SMY-W409`], [warning], [An enumeration code this build does not know — a source kind, a thread schema, a step role or a detection kind. The code is preserved verbatim and treated as unknown, so the document round-trips; this is how a reader hears that it met one.]),
    ([`SMY-W434`], [warning], [A bundle carries records this build cannot interpret. They travel, and the sender is told what the receiver will not read.]),
    ([`SMY-W432`], [warning], [A payload key named `lang` becomes a unit core key in a later release. Emitted a release early on purpose: the warning is the whole migration.]),
  ),
)

#subsection("Provider — the model boundary and ingest")

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E300`], [error], [Provider unreachable, no fallback configured.]),
    ([`SMY-E301`], [error], [Offline violation.]),
    ([`SMY-E302`], [error], [Context window exceeded after chunking.]),
    ([`SMY-W303`], [warning], [Structured output unsupported; fell back to the surface path.]),
    ([`SMY-W304`], [warning], [Span unrepairable; degraded to opaque prose (rule I).]),
    ([`SMY-W305`], [warning], [Token count estimated rather than provider-reported.]),
    ([`SMY-E307`], [error], [Attributed quote does not occur in the source text.]),
    ([`SMY-W308`], [warning], [Attributed quote occurs only loosely — elided or reworded.]),
    ([`SMY-W309`], [warning], [A unit's own source was replaced by the caller's, under a source policy that overrides.]),
    ([`SMY-W435`], [warning], [A chunk failed an attempt and then succeeded; the earlier error is kept, naming its attempt. A repair that worked used to erase what it repaired.]),
    ([`SMY-W433`], [warning], [An ingest input contains a marker this tool sends (`<<<SMYSL-`), with the byte offset. The fence around the input is derived from the input, so the marker cannot close it; the note is there because a document speaking in the tool's voice is a thing its reader should know.]),
    ([`SMY-W436`], [warning], [A unit is not in the script of the passage it came from, naming the field and the share. The `source` language policy says a gist is written in the language of its passage; this is the only thing that checks it.]),
    ([`SMY-W437`], [warning], [The model that answered a chunk is not the one the request named, with both names. A provider that falls back server-side answers under another model, and the recipe — computed before the call — names the one asked for. `fallbacks: false` on the provider pins the model instead.]),
    ([`SMY-W438`], [warning], [The model declined the span as a matter of policy, and it degraded to opaque prose under rule I. Not a fault: the provider's own category is in the message, and the report counts declines apart from `SMY-W304`, because a fault is retried or reconfigured and a decline is read.]),
    ([`SMY-W455`], [warning], [The output limit was spent on the model's reasoning before any answer began, on a provider whose reasoning is spent from the same limit as its answer; the span degraded to opaque prose under rule I. The message names the limit, the reasoning's share where the provider reports one, and the remedy, which is `max_output`.]),
    ([`SMY-W456`], [warning], [A sampling temperature was set for a provider whose endpoint takes none; the run sampled at the model's default. Said once per run, before the first call.]),
    ([`SMY-W457`], [warning], [An answer gist was over the profile's bound (`l0_max`) and was cut to it, ending in an ellipsis; the claim as the model wrote it stands whole in the unit's body, above any body it had. `ask --answer` has no repair turn, so this is how the one shape defect a constructed unit can carry is met. The message gives both counts.]),
    ([`SMY-E602`], [error], [A `dec`, SMYSL-3's canonical decimal, that is not canonical: not an array of two shortest-form integers, a mantissa with a trailing zero, zero with a non-zero exponent, an exponent outside −400 to 400, or a mantissa of −2#super[64]. One value has exactly one encoding, so the decoder refuses the others rather than normalising them; normalising would give one value two uids. From 1.17.]),
    ([`SMY-E603`], [error], [An `x.tel/window` whose status or attestation is not the one rule TW gives it. Exact evidence computed from the substrate is `measured` and attested as imported at the computed rung. A sketched window is `derived`, transformed and computed. A platform's own aggregate, such as a Zabbix trend, is `cited`, imported at the document rung, and has no digest. An `x.tel/span` is attested as an exact window is and an `x.tel/log-template` as a sketched one, and both need a digest. From 1.18, an `x.tel/info` statistic that breaks rule TI: it is `derived`, transformed at the computed rung, and carries the digest of every sample set it read (`with_digest` for `mi`, `ref_digest` wherever a reference window is named). The message says what the unit is and what it should be. From 1.17.]),
    ([`SMY-E604`], [error], [A window recomputed from the substrate by its recipe is another unit: its samples changed after it was materialised, or it was never what the substrate gave. Raised by the `tel-evidence` pass, which names the fields that differ. A window of an earlier sample set is still true of that set; the error says the substrate no longer agrees. From 1.18 the pass recomputes `x.tel/info` statistics too, a template entropy from its template units; one whose recipe this build would write otherwise is reported here as well. From 1.17.]),
    ([`SMY-W605`], [warning], [A window's samples are not in the substrate (evicted, or never received), so it cannot be re-derived. Nothing else is said: a window's status does not depend on the substrate being present. From 1.18 the same for a statistic, over any of the sample sets it read; a template entropy only when its template units are missing too. From 1.17.]),
    ([`SMY-W606`], [warning], [A hypothesis's numeric quote does not verify (rule TQ). A quote is `<uid>#<field>=<value>`, or `#<field>[<i>]=<value>` into a list. It verifies when the cited unit is among the hypothesis's grounds, is in the store, has that field, and holds that value in its canonical spelling (`0.90` does not verify a `0.9`). A hypothesis with a quote that does not verify has an effective status of at most `speculative`, whatever it was authored as. The message names the quote and says why. From 1.17.]),
    ([`SMY-E607`], [error], [An `x.tel/series` or `x.tel/instrument` unit carries what its identity forbids: a span, a manifest, a published or observed time, grounds, a source of another kind or reference than `series:<scheme>:<key>` (metric) or `instrument:<key>` (tool), or any other source key. The message names the fields. A series is what is measured, not when, so one series seen at fifty instants is one unit; what varies over time goes in its `-meta` unit. From 1.17.]),
    ([`SMY-W608`], [warning], [A keyed array in a telemetry snapshot could not be keyed: an element that is not an object, a key that is missing or not a scalar, or a key value that repeats (Kubernetes admits two `env` entries with one name). The whole array is diffed as one `json` leaf, and the message names its pointer. From 1.17.]),
    ([`SMY-W609`], [warning], [An `x.tel/series` has no `x.tel/measured-by` relation to the instrument that measures it at its origin. Witness counting then takes the series as its own origin, so it counts as independent of every other series, which can overcount witnesses. The readers emit the relation whenever the source names its origin: a Prometheus target, an OpenTelemetry resource with a `service.name`, a Zabbix host. The message names the series. From 1.17.]),
    ([`SMY-W610`], [warning], [An object's previous snapshot was read under another profile, by the profile hash its manifest's reader field records. The new snapshot is recorded and not diffed against the old one: a leaf the profile reclassified would otherwise read as a change to the object. From 1.17.]),
    ([`SMY-E611`], [error], [A record 6 of detection kind 6 (a rival explanation) or 7 (a witness conflict). SMYSL-3 derives both from the record set and never writes them, so a store refuses one at the door, as it refuses rule E's kinds 4 and 5; this is what `check` says of one that arrived some other way, a document as written or a log from an older peer. From 1.17.]),
    ([`SMY-E612`], [error], [A reserved number was written: record 16 (`hold`), or `source` key 7 (a sub-millisecond remainder). SMYSL-3 keeps both reserved behind experiments. Both are carried, not refused: record 16 is kept verbatim, and key 7 is inside the uid, so dropping it would change the unit's identity. Record 16 reports this instead of `SMY-W014`. From 1.17.]),
    ([`SMY-W613`], [warning], [A number in a telemetry snapshot is outside `dec`'s range: a mantissa over 2#super[64] − 1 or an exponent past ±400. It is kept as its token, as `vtype text`, so it is recorded, but two spellings of it are no longer one value. From 1.17.]),
    ([`SMY-W614`], [warning], [Several `x.tel/window` units share one window key (series, instrument, from, to, recipe) and disagree: they were materialised over different sample sets, typically before and after late data arrived. Each is true of its own samples, and its digest says which. Neither supersedes the other, and a consumer that needs one takes the largest count, then the smallest digest. From 1.18 the same for `x.tel/info` units of one info key (stat, series, instrument, the second series and its instrument, from, to, recipe) over different sample sets; the preferred one has the largest `n`. From 1.17.]),
    ([`SMY-W615`], [warning], [Two samples at one series, instrument and instant, with different values or flags. The substrate is a set of samples, so both are kept and both enter every window digest over that instant. A data error at the source, reported by `tel read`. From 1.17.]),
    ([`SMY-W616`], [warning], [The exact sum of an integer window is outside `dec`'s range. The window's `sum` is omitted rather than rounded, and every other field stands. From 1.17.]),
    ([`SMY-W617`], [warning], [One stream holds two spans with the same trace and span id whose contents differ: two exports disagree about one span. Both are kept, both materialise as `x.tel/span` units, and each is a parent of the other's children. `tel trace` reports it. From 1.17.]),
    ([`SMY-E701`], [error], [A statistic was asked of a series whose class does not admit it (RFC SMYSL-5 §5.2): a `counter` read as `value` rather than `increase`, or a class no statistic reads (`histogram`, or a snapshot's `config`, `identity`, `membership`, `event` or `log`). The class is the one the reader recorded for the series in the substrate. From 1.18; raised by `tel info`.]),
    ([`SMY-E702`], [error], [An information recipe is not admitted: a binning the statistic refuses (`rank` for an entropy or a divergence), an unknown parameter, one out of range, a value holding `?`, `&` or `=`, or a missing `step`, `bins` or `ref`. From 1.18; raised by `tel info`.]),
    ([`SMY-W703`], [warning], [A statistic was not run: fewer than `min_n` symbols, or a share of grid points below `cover`, at the one lag or at any lag of a scan. No unit is written, and the report names the window and the lag. From 1.18; raised by `tel info`.]),
    ([`SMY-W704`], [warning], [An `x.tel/info` unit's recipe names a version this build does not have. The unit is kept and is not recomputed; said once per recipe id. From 1.18; raised by `tel check` from TI-P4.]),
  ),
)

Both of the codes this appendix once listed as unreachable have been resolved in 0.6.0,
because "documented as unreachable" is a holding pattern rather than a decision.

`SMY-W305` is now emitted by `usage`. The ledger had recorded whether each token count came
from the provider or from our own estimate since the provider layer landed, and nothing ever
surfaced it — so a total built partly from an estimate looked exactly like one the provider
reported. The claim in this appendix that the information "already reaches you through the
usage totals line" was simply wrong.

`SMY-W306` is deleted. It described a usage threshold that does not exist and never did, and
inventing the feature to justify the code would have been the wrong way round. A code nobody
can trigger is worse than a missing one, because a reader waits for it. It stays retired rather
than reused, which is why 1.10's language-policy check is `SMY-W436` and not the free number in
this block: a reader who met `SMY-W306` in a 0.5 log should not find it means something else now.

`SMY-W436` is what 1.9's language policy was missing. `--lang-policy source` tells the model to
write each gist in the language of its passage, and nothing checked whether it did. The spike
behind SMYSL-2 measured both directions of the failure on one corpus: a local model wrote 78.6%
of its Russian gists in Latin script, and a hosted one wrote every gist of an English chapter in
Chinese. Both staged without a remark.

The same code reports the same defect for the pivot policy, with the comparand the policy named
rather than the passage's: `--lang-policy pivot:ru` asks for Russian, and a gist that comes back
in English is the identical failure measured against a different expectation. Where the script of
a language is one this build cannot name, nothing is reported either way — a bound nobody can
evaluate is not a bound that passed.

The check counts letters by script and asks whether the passage's own script has *vanished* from
the unit — below a quarter of its letters — rather than which script leads. That distinction is
the whole design. `Сервер вернул 500 Internal Server Error` has more Latin letters than Cyrillic
ones and is perfectly good Russian; a borrowed term is normal, and what the spike measured was
gists with no Cyrillic in them at all.

Three things it does not do. It compares *scripts*, not languages, so a Serbian gist of a Russian
passage passes. It compares against the *passage*, not against a declared language tag, because
`lang` on a view defaults to `en` and `ingest` never sets it — a tag-based check would have
measured the default. And where either side has no majority script it reports nothing, on
`SMY-W025`'s principle that unevaluable is neither passed nor breached.

#subsection("Library — texts, parts and the object store")

Twenty codes, new in 1.10.0, and the whole of the range RFC SMYSL-2.4 allocates. Six are
raised by `smysl-text`, the crate that RFC adds for reading texts into a library, one by the
store, four by the `library` check pass, four by the `time` pass, `SMY-W451` by `text align`,
three by text ingest's windowing and span attachment, and `SMY-E410` by the surface parser as
well as by `time` — refused where a value is written and reported where a store holds one.

The last three are about a *place* in a text, which is why they could not arrive earlier: until
there was code that cut a window and chose which bytes a quote names, nothing in this build could
find the node named twice over, the quote the window does not hold, or the verse too long to show
at once.

Two of them arrived last and were held back on purpose. `SMY-E404` (a span past a part's length)
and `SMY-W405` (a locator naming a different place than the span beside it) both read a unit's
`source.span`, which the format gained in this release; until it existed the pass named them as
what it did *not* check, because a code in the registry that nothing can raise is a promise a
reader greps for and finds nothing behind. Both are raised now, and both need the part — and
`SMY-W405` needs a locator resolved, which the pass asks the resolver for rather than reaching
into the library layer it may not depend on.

#dtable(
  (auto, auto, 1fr),
  (
    ([Code], [Sev.], [Meaning]),
    ([`SMY-E401`], [error], [A part was re-read and its structure hash or its `rdid` no longer matches the entry the manifest holds. The text is intact — that would be `SMY-E446` — so what changed is the *reading*, which is what happens when a reader is upgraded under a corpus. The message says which of the two identities moved.]),
    ([`SMY-E402`], [error], [A manifest asked to carry the text itself under a licence that does not permit redistributing it. The permissive list is compiled in and sorted; changing it is a code change with a test, and there is no override flag, because the one thing a flag would buy is the ability to ship someone else's text by accident.]),
    ([`SMY-E403`], [error], [Two defects, because A-2.4 names this code for both. First: a reference claims to be one of the four library identities and is not one. The four have text prefixes — `t3:`, `m3:`, `d3:`, `r3:` — so a reference either claims an identity or does not, and one that claims and fails is worse than a reference to nothing: a dangling reference says what it is, while an abbreviated identity is refused for the reason an abbreviated `uid` is, and the store's by-part index simply would not find the part. Second (rule 7): a unit of type `x.text/entity` carries a `span`, a `manifest`, a `published` date or `grounds`, or its source does not name an expression as `alias:<alias>`. An entity's identity is its name, its language and its expression and nothing else, which is what makes one entity named in fifty extraction windows one unit; a span would make it fifty. The message names which field broke it.]),
    ([`SMY-E404`], [error], [A unit's span reaches past the end of the part it names. A span is a pair of byte offsets into the part's normalised bytes, and the part is the only thing that can say whether they are inside it — so this needs the objects, and `check --library` is where it is raised. An absent or unreadable part is not this defect: bytes that are there and wrong are `SMY-E446`, and a redacted part has no bytes by design.]),
    ([`SMY-W405`], [warn], [A unit's locator and its span name different places. The span is authoritative and the locator is informative, so this is a warning about the locator and never a correction of the span: the span is what the extraction actually read, and the locator is a reader's name for a place. Raised only when the resolver can resolve a locator at all — an object store alone cannot, because a locator is a name in a reading.]),
    ([`SMY-E410`], [error], [A malformed date where the format wants EDTF: a unit's `source.published`, or the `when:` value of an `@date` record. EDTF is ISO 8601-2 levels 0 and 1, which is what lets a title page saying "about 1920" be recorded as `1920~` rather than as a precision nobody has. Both fields sit inside an identity, so the parser accepts exactly one spelling of each value — `+1984`, `Y1984` and `1984-6-2` are refused for that reason and not because they are unclear. A *decoder* does not raise this: a value that arrived has to leave again byte for byte or the unit silently changes identity, so a malformed one in a store is reported by the `time` check pass instead.]),
    ([`SMY-W418`], [warn], [One alias has two manifest heads: two manifests for the same expression, neither superseding the other. Usually two people catalogued the same book without having met. Both heads are returned rather than one being chosen, and the fork is reported rather than recorded — the next manifest to arrive may be the one that joins them, and a record would then be a stale finding with a hash chain behind it.]),
    ([`SMY-W412`], [warn], [A live dating that rule E could not apply, reported rather than dropped. Two causes, and the message says which: the dating is **held** by a `canonical` commitment pending review, or it is less well evidenced than the value it would have overridden — somebody typed a date that disagrees with an instrument. The second is the whole point of the rule: a weakly evidenced value never quietly replaces a better one, and the disagreement is a thing to look at rather than a thing to lose. Derived and never written to a store, so a resolution names its derived id.]),
    ([`SMY-W413`], [warn], [A temporal inconsistency: a set of records whose times cannot all be right. A negative cycle in the ordering — A before B and B before A — or an interval that has closed to nothing, such as a 1066 date on a unit an instrument timestamped in 2024. Every subject on it is reported *contested* and **nothing is chosen** for it, because picking one of two contradictory dates is an adjudication and this format does not adjudicate. The message names the datings and the free constraints involved.]),
    ([`SMY-W411`], [warn], [A unit carries both an `observed` instant and a `published` interval, and the instant is not inside the interval. Both fields are permitted together — they answer different questions, when the manifestation was published and when this reading was taken — but a reading taken before its own source was published is a pair of records that cannot both be right. Reported rather than refused, because which of the two is wrong is not something a checker can know.]),
    ([`SMY-E440`], [error], [A reader resource cap was exceeded. The message names the cap, its limit, what the input asked for and the flag that raises it; nothing was written. Inside a reader the budget is *fuel* rather than wall time, so a refusal happens at the same byte on every machine.]),
    ([`SMY-E445`], [error], [The library or one of its shards is locked by another writer, named: pid, host and command. Nothing removes a lock by timeout — a stale lock is the notice that a writer died mid-append, and `--break-lock` is where an operator says they have read it.]),
    ([`SMY-E446`], [error], [An object in the store does not hash to the identity it is stored under. Objects are content-addressed, so this is a corrupted or substituted file rather than a stale one.]),
    ([`SMY-W449`], [warn], [An EDTF value that parses and names an instant no millisecond counter can hold — a `Y`-prefixed year of three hundred million, say. It is ordered as an *open bound* rather than clamped to the nearest representable instant, because a clamped bound is a claim nobody made and it would propagate through every ordering that touches it. The value itself is kept exactly as written.]),
    ([`SMY-E450`], [error], [An append to a pseudonymised expression with no pseudonym key. The key lives at `secrets/pseudonym.key` under the library root and is what makes a pseudonym stable across appends; without it the same speaker would be given a second name and the conversation would read as two people. The refusal happens before anything is written.]),
    ([`SMY-E452`], [error], [A part text or a part reading was offered to a log, and a log does not hold text. Text lives in the object store, and the whole batch is refused before a byte is written. The reason is the log's own integrity: a log holding text would one day have to be rewritten to honour a redaction, and rewriting an append-only log resets exactly the hash chain that would have shown the rewrite. Erasure is therefore always an unlink.]),
    ([`SMY-W419`], [warn], [The quote a unit attributed itself to occurs more than once in the node the answer named. The earliest occurrence is taken and the warning says the choice was arbitrary — the alternative, picking some other occurrence, would be unstable between two runs over the same text, and a span that moves is worse than one that is merely coarse. A refrain is the usual cause: Psalm 136 ends twenty-six verses with "for his mercy endureth for ever". Raised only for the node the answer named, because that is the one scope whose job was to be unambiguous; a quote found three times in a chapter is not ambiguous in the same sense, since the search is then explicitly looking for the first of them.]),
    ([`SMY-W441`], [warn], [A unit attributed itself to a quote the window does not support, after the repair turn that error buys. The unit is staged with *no span* and its status capped at `inferred` where it has grounds and `speculative` where it has none — not at `inferred` in both cases, because a unit with no grounds cannot be `inferred` at all. The quote is deliberately kept in the payload here, where a unit that received a span loses it: a spanless unit's quote is the only evidence a reviewer has of what was claimed. A unit already at or under its ceiling is left byte-identical, uid included.]),
    ([`SMY-W447`], [warn], [A structure node is larger than the whole window budget, so it was cut at sentence boundaries to be shown at all. The only place anything splits a node, and nothing cuts inside a sentence: a node that is one long sentence travels whole and over budget rather than in half, because half a sentence is not a place anything can be quoted from. The pieces partition the node, so every byte of it is shown exactly once, and a span still names bytes of the whole part.]),
    ([`SMY-W451`], [warn], [An alignment scheme does not cover a locator, so the pair is left unaligned and counted. Two misses give the same answer: a scheme that says nothing about this locator, and one that maps it somewhere the other expression does not hold. The count is what says whether a map covers a corpus — a guessed alignment would put a claim about one verse onto another, and this table is what a later engine grounds a `same-as` on.]),
  ),
)

// ═══════════════════════════════════════════════════════════════════════
// Appendix C — Exit Codes
// ═══════════════════════════════════════════════════════════════════════

#appendix(letter: "C", title: "Exit Codes")

Twelve codes, `0` through `11`, declared in `ExitCode` in
`crates/smysl-core/src/error.rs`. They are part of the contract: stable across minor
versions, so a pipeline can branch on exactly what happened rather than parsing stderr.
A workspace test (`exit_codes_are_contiguous_and_unique`) asserts the set never grows a
gap or a duplicate.

#dtable(
  (auto, auto, 1fr, 1fr),
  (
    ([Code], [Name], [Means], [Seen from]),
    ([`0`], [`Success`], [Nothing to report.], [Any command that completed cleanly.]),
    ([`1`], [`Failure`], [A generic failure — see stderr.], [I/O errors, an absent store, a missing thread.]),
    ([`2`], [`Usage`], [The command line itself was wrong.], [A bad flag value, a missing required argument.]),
    ([`3`], [`CheckErrors`], [`check` (or `fmt --check`) found something at or above the failure threshold.], [`check`, `fmt --check`, and any command whose input fails to parse.]),
    ([`4`], [`PackInfeasible`], [No selection satisfies the budget and focus constraints (`SMY-E200`).], [`pack --budget` too small for the mandatory floor.]),
    ([`5`], [`Contentions`], [`merge --fail-on-contention` found disagreement.], [`merge` with that flag set, when the join raises a contention.]),
    ([`6`], [`Provider`], [A model provider failed.], [`providers --probe`, `ingest`, `attest` against an unreachable or erroring provider.]),
    ([`7`], [`Offline`], [`--offline` blocked a call that would have left the machine.], [Any model-dependent command run with `--offline` against a hosted provider.]),
    ([`8`], [`UnsupportedVersion`], [The document's format or kernel major isn't supported by this build.], [Parsing a store from a future or otherwise incompatible format/kernel major.]),
    ([`9`], [`HashVerification`], [A recomputed hash didn't match a stored uid.], [`fmt`'s round-trip check, `reindex --verify`, integrity failures.]),
    ([`10`], [`Staged`], [Output is staged, awaiting `merge --staged` to confirm it.], [`ingest`, unless `--yes` is given.]),
    ([`11`], [`StagedWithCorrections`], [The same, and rule M lowered at least one unit — the model claimed more than its grounds support and was corrected. Not a failure. New in 0.2; a script testing `= 10` should test `>= 10`.], [`ingest`, including under `--yes`.]),
  ),
)

// ═══════════════════════════════════════════════════════════════════════
// Appendix D — Glossary
// ═══════════════════════════════════════════════════════════════════════

#appendix(letter: "D", title: "Glossary")

A reference restatement of every term boxed elsewhere in this manual — tight, not a first
introduction. Where a chapter's own wording differs slightly, trust the chapter for nuance
and this page for a quick reminder of what the word means.

#term("Store")[
  Whatever `smysl` is operating on: a `.smy` surface file, a CBOR log (what `merge -o`
  writes), or `-` for stdin. Almost every command takes one, either as a trailing
  positional argument or via the global `-s`/`--store` flag.
]

#term("Purity")[
  A command's classification as *pure* (a bit-reproducible function of its inputs — same
  bytes in, same bytes out, on any machine, forever), *mixed* (pure except for one option),
  or *model-dependent* (the only kind that can reach off the machine). Only `ingest` and
  `attest` are ever model-dependent. `find` and `pack` are mixed because semantic and hybrid
  ranking read an embedding model, and `thread` is mixed only because of an unwired
  `--refine` — a reservation rather than a description, which is why `--seed-check` lets
  every `thread` invocation run.
]

#term("Canonical form")[
  The one, unique byte-for-byte spelling of a set of records — quoting decided by content
  rather than by how you typed it, granularity always expanded to its full field set.
  Hashes are computed over CBOR, never over surface text, so reformatting never changes a
  unit's identity, only the bytes a person reads.
]

#term("Trust rung")[
  The rung a unit was *produced* at — `computed`, `document`, `web`, or `model` — which
  caps the highest status it may ever claim (rule T). `ingest --rung document` is the
  default: a model reading a document you supplied may propose at most `cited`, never
  `measured`, however confidently it phrases something.
]

#term("Staging")[
  The holding area a model's output lands in before it becomes part of your store.
  `ingest` writes candidate units to `.smysl/staged.smy` and exits `10` rather than `0`;
  nothing from a model reaches a real store without a deliberate `merge --staged` (or
  `ingest --yes`, accepting the gate ahead of time). The staged file is ordinary surface
  text, by design — the thing you are asked to approve is the thing you can read.
]

#term("Recipe")[
  A hash of the full conditions of one model call — provider, model, prompt, everything
  that could change the answer. `usage --by model` groups the ledger by it, so one logical
  ingest aggregates across vendors instead of looking like unrelated calls.
]

#term("Ledger")[
  A local, append-only record of what was called, how many tokens it cost, and under what
  recipe — never the content itself. `usage` reads it back; `usage --reset` discards it.
]

#term("Label binding")[
  The record that remembers a label names a particular unit. You write the label as part of
  the unit; the binding is how it reaches the wire, and it is a separate record because a
  label is not identity — a label inside hashed content would make renaming one produce a
  different unit. Two stores binding the same label to different uids are a
  `label-collision` contention on merge. New in 0.2: before it, labels survived a parse and
  not a store round trip.
]

#term("Comment")[
  A line beginning `#` or `//` at column 0, outside any record. Skipped by the parser and
  not carried by any record, so canonical form cannot reproduce one — `fmt` warns before it
  drops them. A comment is a comment wherever it appears, including inside a body; a body
  that needs to open a line with a marker escapes it as `\#` or `\//` (0.6).
]

#term("Contention")[
  What `merge` materialises instead of silently picking a winner: a record naming the unit
  in dispute, every position taken on it, and why it was detected — `live-rebuttal` (a
  `rebuts` edge landed both sides in the same graph), `supersession-fork` (two units both
  claim to supersede the same target), or `label-collision` (the same label resolves to two
  different uids across the merged sources). `merge --fail-on-contention` turns any of
  these into exit `5`.
]

#term("Blast radius")[
  Everything a retraction would reach — every unit that grounds on the target, recursively
  — reported *before* anything is applied. `retract --dry-run` only ever reports it;
  dropping that flag applies the retraction and reports how many units now read as
  `unfounded`. A small blast radius is itself informative: it says the retracted line of
  reasoning was a dead end, not a foundation anything else was built on.
]

#term("Salience")[
  A score in `[0, 1]` built from three named, individually-weighted terms — *centrality*
  (how much else depends on this unit), *corroboration* (how many independent agents
  attested it), and *role* (where it sits in a thread) — never a single opaque number.
  `salience --explain` breaks any one score back into those three terms.
]

#term("View")[
  A name plus a root set — never a container. Everything reachable from the roots belongs
  to it at zero copying cost; `bundle` is what turns that reachable closure into a portable,
  self-contained store.
]

#term("Conformance class")[
  One of five named tiers `check --conformance` certifies a store against —
  `C-Read` through `C-Full` — each one a safety statement about what the store may
  correctly be used for (reading, consuming, producing into, merging), rather than a
  statement about whether any individual claim is true.
]

#term("Fidelity")[
  What a consumer implementing certain schemas can do with a store: `Full` (everything
  `requires` names is implemented), `Degraded` (an extension is missing — read what you
  can), or `Refuse` (the kernel major itself isn't supported — the one case that is not
  allowed to degrade silently).
]

#term("Profile")[
  A named bundle of *rendering* choices — register, audience, verbosity, how deep to go by
  role, how to display status — entirely separate from the document itself. `render
  --profiles` lists the built-ins; a profile that would flatten epistemic status entirely
  (rule V1) is refused before a single byte is emitted.
]

#term("Model boundary")[
  The line around the only three operations that may ever consult a model: `ingest`,
  `attest`, and `thread --refine`. Everything on the far side of it — selecting, merging,
  ordering, ranking, rendering — is a pure function of its inputs, verified in CI rather
  than merely intended.
]

#term("Facade crate")[
  The `smysl` crate itself: a `[lib]` re-exporting the public surface of every other crate
  in the workspace, plus a `[[bin]]` that is a thin shell over it. Nothing the CLI does is
  unreachable from the library — every `cmd_*` function in `src/main.rs` calls straight
  into a facade re-export, never around it.
]

#term("Grounds")[
  The list naming exactly which units a claim depends on. A claim's status can never
  outrank the weakest thing in its `grounds` (rule M) — retract a ground and the tool can
  tell you exactly what falls with it.
]

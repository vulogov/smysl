# RFC SMYSL-11 — performance: rates at a release cut, and live in the library

**Author:** Vladimir Ulogov
**Status:** draft, R1 (2026-12-07): §10 lists what R1 found and how each finding is settled;
the text below is amended to match. PF-P1 done; PF-P2 done (A1): PF-1 and PF-7 met in CI (A1-7),
PF-3 met after per-thread counters (A1-4, A1-10), PF-5 met as A1-8 rewords it, PF-6 met after
the scaling tests' timer was fixed (A1-9). PF-P3 built (A2), PF-7 met for its workloads
(A2-7, A2-9); PF-2 met over three runs (A2-8, A4-11). PF-P4 built (A3): Part B complete, PF-4
met by the determinism matrix's meter axis. PF-P5 done (A4): `--against` and `--estimate` built; T6 runs
over three texts, so `measure` at `l` takes 18.5 min (A4-4, A4-5); GE-M7's per-call timer built
(A4-6): (b) adds 7.6 ms an agent step (A4-7), 5.8 ms once a commit's check is kept (A4-9);
READINESS §6 amended (A4-8); the first baseline committed, `--size l` at `6492b99` (A4-10).
Every phase is done and every gate met. Written before the 1.22 release cut, which it blocked
only in that the cut carries the first baseline (§8, PF-P5).
**Target compatibility:** smysl 1.x, strictly additive; format `smysl/1.0`, unchanged. A build
that never installs a probe gives the same bytes, the same API and the same diagnostics as
before.
**Crates:** `smysl-core` (`perf`: the `Meter` trait, `observe`, the `Recorder`, §5.2), the
facade (`smysl::perf`, and the one clock it offers), a new `smysl-bench` (the workloads and the
runner, reached by the CLI through the facade, rule A), the CLI (`smysl bench`, `--perf`), and
call sites in `smysl-ingest`, `smysl-text`, `smysl-lib`, `smysl-tel`, `smysl-series`,
`smysl-graph`, `smysl-check`, `smysl-retrieve`, `smysl-embed`, `smysl-query`, `smysl-pack`,
`smysl-measure`, `smysl-sign` and `smysl-provider`.
**Amends:** READINESS §6, which says the scaling tests are "worth running at a release cut" and
leaves that to whoever remembers.
**License:** MPL-2.0.
**Evidence baseline:** `dev/1.22.0` at `a941707`. Every code pointer below was read there.

---

## 1. Summary

smysl measures how its operations *scale*, and nothing else about its speed.
`scripts/bench-scaling.py` and the `#[ignore]`d `tests/scaling.rs` in `smysl-check`,
`smysl-graph`, `smysl-pack` and `smysl-thread` report the ratio per doubling of the store.
That found two quadratic paths (READINESS §6), and it is the right instrument for that.

It cannot answer the questions a user asks before deploying smysl:
- how many claims a second a ledger takes;
- how many log lines, spans, pages or chat messages a second it ingests;
- what one agent tool call costs on the user's own machine.

It also leaves smysl no way to tell a running program how fast it is going.

This RFC adds two things that share one set of definitions:

| Part | What | For whom |
|---|---|---|
| **A. Rates at a release cut** (§4) | `smysl bench`: fixed, seeded workloads; one rate per stage; a JSON baseline per release and machine; a comparison that flags a fall | The maintainer at a cut; a user sizing a deployment |
| **B. Live performance data** (§5) | `smysl::perf`: counters, rates over sliding windows, and latency histograms, per stage, read while the program runs | Any program embedding the library; the CLI's `--perf` |

Part A *is* Part B run on a fixed workload. A rate in a baseline and a rate a running
program reads are computed by the same code, so they are comparable.

### 1.1 What is not measured, and why

"Decisions a second" is not a smysl rate. In GE-M7 (RFC SMYSL-10) an agent's decision takes
3 to 10 s of model time on `qwen2.5:14b-instruct`, and smysl's share is milliseconds. A
decision rate would measure the model. smysl's own number for an investigation is its
**overhead per agent step** (§4.7): what a tool call costs in smysl, with the model's time
excluded. Model time is the `model` stage, timed at the provider's call site (`usage` holds
tokens, not durations), and Part B reports it beside smysl's own, kept apart (§5.3).

## 2. Invariants

| | Requirement | How this RFC meets it |
|---|---|---|
| **G1. Semver and format** | `smysl/1.0`; `cargo-semver-checks`; `API_CONTRACT.md` | New module, new crate, new command, new flag. No record or wire change. No existing signature changes: a meter is installed for a scope, never passed through an existing API. The API goldens (`tests/public-api.txt`, `public-api-pure.txt`) and the contract's name counts are updated with the module. `Meter` is open, so an embedder can forward to their own metrics; a method added later has a default that does nothing. |
| **G2. Purity** | Rule B; the clock bans of `xtask/src/purity.rs` (`CRATE_SYMBOLS`) | The pure crates count; they never time. A call site reports to `smysl_core::perf`, which reads no clock: the `Recorder` is given one. `smysl-measure`, `smysl-tel`, `smysl-series` and `smysl-sign` keep their bans on `Instant` and `SystemTime` unchanged. |
| **G3. Determinism** | Rule D; `xtask determinism` | A meter cannot reach an output: `done` and `end` return `()`, `begin`'s ticket is opaque and only handed back, and no call site branches on a meter. Outputs are byte-equal with a meter and without (PF-4). |
| **G7. No global state** | Guarantee A2 (`SMYSL_ARCHITECTURE_RFC.md:601`, `src/lib.rs`): no global state; clocks are passed in | A meter is the caller's, for a scope: `perf::observe(meter, \|\| …)` installs it on this thread for the closure and puts back what was there, also on a panic. No process-wide slot. The `Recorder` takes its clock as an argument; the facade's `perf::monotonic()` is one a caller may choose. A2's wording in `src/lib.rs` gains that sentence. |
| **G4. Epistemic safety** | Rule M | Performance data is not evidence about the world a store describes. It is never written into a store unless the user asks for an export (§5.4), and an export is a telemetry store of its own, attributed to the process that measured it. |
| **G5. Honest numbers** | Measured, not reasoned | A rate is a median over repeats with its spread. A debug build is refused, as `bench-scaling.py` refuses one. Rates from two machines are never compared; the machine's fingerprint is in every result. |
| **G6. Cost when off** | Near zero | No meter observing: each call site is one thread-local read and a branch. PF-3 measures it. |

## 3. Stages and their units

One vocabulary for both parts. A **stage** is an operation smysl performs; each has one
**unit of work**, counted where the work is done.

| Stage | Unit of work | Also counted | Call site |
|---|---|---|---|
| `ingest.tel` | record (span, log line, metric sample, change snapshot) | units written, bytes read | `smysl-tel` readers; `smysl-series` `Substrate::add` and `EventStore::add_events` |
| `ingest.text` | part (chapter, verse, message, …) | bytes, tokens | `smysl-text` `Library::add` and `Library::append` (`text add`, `text append`) |
| `ingest.doc` | unit staged | bytes, attestations | `smysl-ingest`: `Session::ingest`, `stage::prepare*`, `import::from_csv` |
| `ingest.lib` | file imported | bytes, units, inclusion-closure size | `smysl-lib` import (`lib import`) |
| `index` | token indexed | parts | `smysl-text` index; `smysl-retrieve` postings |
| `append` | record appended to a store | bytes, duplicates refused | `smysl-graph` `Store::append`; the redb shard's `append` |
| `ledger.claim` | claim or hypothesis made | quotes, grounds | `smysl-tel` `investigate::hypothesis` (built, not yet appended) |
| `ledger.quote` | quote verified | mismatches | `smysl-core`: `quote::verify_with` (a text quote against its source) and rule TQ, `rule_tq_violations` (a numeric quote against its unit) |
| `check` | unit checked | per pass (integrity, epistemic, …) | `smysl-check` `check` |
| `query` | query answered | units scanned, results | `smysl-query` planner and `exec`; `smysl-retrieve` (BM25); `smysl-embed` with `smysl-query` `exec` (semantic) and `fuse` (hybrid) |
| `pack` | pack built | units considered, budget | `smysl-pack` |
| `measure` | measure computed | tokens read | `smysl-measure` |
| `sign` / `verify` | signature made / checked | bytes | `smysl-sign` `sign_record` / `verify_record` |
| `model` | provider call | tokens in and out | `smysl-provider`, timed at the call (`usage` keeps tokens, not durations) |

**Counting.** A stage's units are counted once, where its work is done. A latency is
inclusive: `check` includes the quotes it verifies, which are also counted as `ledger.quote`
units, as quotes, not as checks. `model` is never inside another stage's latency: a stage that
calls a model (`Session::ingest`) ends its own span before the call and starts another after,
so `ingest.doc`'s latency is smysl's alone.

**The headline rate is a ledger step:** build a hypothesis with two numeric quotes and two
grounds (`ledger.claim`), append it to the store (`append`), and verify its quotes by rule TQ
(`ledger.quote`), as GE-M7's arm (b) does at every hypothesis. Rule TQ runs when a store is
read, not at append (`investigate.rs`: "Rule TQ is applied when the store is read"), so the
benchmark composes the three steps explicitly and reports them as one rate, **ledger steps a
second**, with each part's own rate beside it. Text quotes (`quote::verify_with`, what a
document analysis checks at every finding) are reported as their own rate on W-D.

## 4. Part A: `smysl bench`

### 4.1 What runs

```
smysl bench [--workload all|ledger|check|pack|tel|text|doc|lib|query|measure|sign] [--size s|m|l]
            [--claims N] [--repeats 5] [--out FILE] [--json] [--against BASELINE] [--seed S]
```

`--json` is the CLI's global flag: the JSON goes to stdout in place of the table (A1-2).

Each workload is generated from a seed, so two runs of one seed process the same bytes, and
the workload's BLAKE3 digest is in the result to prove it. The sizes are chosen so `s` runs in
seconds in CI, `m` in about a minute, and `l` at a release cut.

### 4.2 Workloads

| Workload | What it is | Sizes (s / m / l) |
|---|---|---|
| **W-T. A telemetry incident** | Services calling each other, as in Train-Ticket: spans with parents, log lines from templates with variables, metric samples at 1 s, and Kubernetes change snapshots, around one injected fault | 10³ / 10⁵ / 10⁶ records |
| **W-D. A book** | A generated text with parts at three levels (book, chapter, verse), drawn from a fixed word list with Zipf frequencies so the index sees realistic skew, in several scripts so normalisation does real work | 0.1 / 5 / 50 MB |
| **W-C. A conversation** | A chat export of messages with speakers and replies, as `telegram/1` JSON, which `smysl-text`'s reader takes in (`fixtures/library/readers/telegram.json` is its shape; `chat-wire` is what a chat `text add` emits, not an input) | 10³ / 10⁵ / 10⁶ messages |
| **W-L. A library** | Many small documents with inclusions between them, imported as a library | 10² / 10³ / 10⁴ files |
| **W-S. A store** | `bench-scaling.py`'s shape, ported to Rust and seeded: claims grounded on predecessors with depth and fan-out, payload fields, rebuttals, and hypotheses with numeric quotes for the ledger step. One generator, used by `smysl bench` and by the `scaling.rs` tests alike | 10³ / 10⁴ / 10⁵ units |
| **W-Q. Queries** | A fixed set over W-D and W-S: lexical, sq, pack at three budgets; semantic only with `embed-tiny`, reported apart | 10² queries |

The repository's own fixtures (the Bible slices and chat exports in `fixtures/library/`) run as
a realism check beside W-D and W-C. Their rates are reported, not baselined: they are too small
to time well.

A real case, such as one of GE-M7's Train-Ticket cases, may be run with `--data DIR`. It is
reported apart and never baselined, because its data is not in the repository.

### 4.3 Method

- **Release build only.** A binary built with `debug_assertions` refuses, with a message saying
  why (`bench-scaling.py` only looks for `target/release`).
- **Warm-up.** One untimed pass first.
- **Repeats.** Five timed passes. The result is the median rate, with the minimum, maximum and
  coefficient of variation. A rate whose CV is above 10 % is marked unstable.
- **One thread.** The library is synchronous; the stages run on the caller's thread, so the
  rate is the code's. (The only pool is `lingua`'s, inside language detection.)
- **Latency** for `query`: p50, p90 and p99 over the query set.
- **Fingerprint.** CPU model, cores, memory, OS, `rustc` version, the commit, the feature set and
  the build profile. Two results are comparable only if their fingerprints match apart from
  the commit.

### 4.4 The result

JSON, schema `smysl-bench/1`. Per stage: the unit of work, the median rate, the spread, the
latency percentiles where they apply, the workload's digest, and the bytes and units
processed. A plain-text table goes to stdout; progress bars go to stderr, as for every long
command, unless `--noprogress`.

### 4.5 At a release cut

1. Run `smysl bench --size l --json` on the release machine.
2. Compare it with the previous release's baseline, from the same fingerprint, with
   `--against`. A stage is **flagged** when its median falls by more than 10 % *and* by more than
   three times the larger CV of the two runs. A flag is reported, not a failure: the cut goes
   on, and the changelog says which rate fell and why.
3. Commit the new baseline to `Documentation/perf/<version>-<fingerprint>.json`, and the
   headline rates to the changelog's release entry.

CI runs `--size s` on every push for one reason only: to keep the command working. Its rates
are discarded, since shared runners time too noisily to compare (READINESS §6). It is a new
job, `bench-smoke`, on Linux, macOS and Windows, after a release build of the CLI; the build's
time does not count toward PF-1.

### 4.6 Sizing

`smysl bench --estimate FILE` reads a description of a deployment and answers with how much of
one core it needs. The description gives the arrival rate per stage: log lines a second,
claims an hour, books a day, queries a minute. The answer is the sum, over stages, of the
needed rate divided by the measured rate, with the stage that dominates named. It is a
first-order estimate, and says so: it ignores contention and caches, and it assumes the
workload looks like W-T, W-D or W-C.

### 4.7 Overhead per agent step

GE-M7's harness times a whole run, model included (`secs` in `runs.jsonl`), and M7-P5c runs
frozen (RFC SMYSL-10 A21-1), so its runs carry no per-call times and gain none. After M7-P5c,
the harness gains a per-call timer around each tool's execution, with the model's request
excluded, and a separate run measures it: 10 of M7-P5c's cases, arms (a) and (b). Arm (b)
against arm (a) gives what the smysl ledger adds to an investigation, per step. It scores
nothing and changes nothing M7-P5c reports.

## 5. Part B: live performance data in the library

### 5.1 What a program sees

```rust
use std::sync::Arc;
use smysl::perf::{monotonic, observe, Recorder, Stage};

let rec = Arc::new(Recorder::new(monotonic()));   // the caller chooses the clock (A2)
observe(rec.clone(), || {
    // … the program ingests, appends, checks, queries …
});
let s = rec.snapshot();   // from any thread, while the work runs or after
for st in &s.stages {
    println!("{}: {} done, {:.0}/s over 10 s, p99 {} ns",
             st.stage.name(), st.units, st.rate[1], st.latency[1].p99_ns);
}
```

A `Snapshot` holds, per stage:
- **totals** since the recorder started or was reset: units of work, bytes, operations;
- **rates** over sliding windows of 1 s, 10 s and 60 s (`WINDOWS`), each over the part of the
  window the recorder has lived;
- **latency** per operation: p50, p90 and p99 over the same windows and since the start, and
  the maximum. Percentiles come from a fixed histogram of four buckets to each power of two
  of nanoseconds, so a reported percentile is never below the true one and at most 25 %
  above it;
- **in flight:** operations begun and not ended.

`Recorder::reset()` zeroes it. Reading a snapshot takes each stage's lock in turn and copies;
it never holds two.

### 5.2 How it is built, and why this way

- **`smysl_core::perf`**, in the core and pure. `Meter` is the trait: `done(stage, units,
  bytes)`, `begin(stage) -> u64` and `end(stage, ticket)`. The ticket is opaque to the call
  site, which only hands it back. `Stage` is §3's enum, `#[non_exhaustive]` so a stage can be
  added in a minor release. (`Probe` was the first name; it already means `x.tel/probe`.)
- **Scoped, not global** (G7). `observe(meter, f)` puts the meter in a thread-local for the
  closure and puts back what was there after, also on a panic, so scopes nest. `done(…)` and
  `span(stage)`, which a call site uses, find it there; with none, a call site costs a
  thread-local read and a branch (G6). A library thread doing a scope's work (the redb store's,
  the ingest journal's) carries it: `current()` on the way in, `observe` inside.
- **The `Recorder`** is in the core too, because it reads no clock: it is given one, a
  function returning nanoseconds (`Clock`). The facade's `perf::monotonic()` is the one it
  offers, built on `Instant`; the facade is not under the clock bans. Each thread counts into
  a buffer of its own, with no lock, and the buffer reaches the recorder's figures (a lock per
  stage) every eighth of a second, as a scope ends (`Meter::flush`, which `observe` calls), on
  a model call's begin, and on a snapshot taken on that thread; a count inside an operation
  reuses the thread's last clock reading. A snapshot from another thread mid-run can lag by an
  eighth of a second; after the scope, it is exact. (Amended by A1-4: the draft had a lock per
  stage on every call, and PF-3 found it too dear.)
- **Call sites** are one line each, at the boundaries §3 names, never inside an inner loop.
  A stage reports its units in batches where its natural unit is small: a reader reports
  every 1,024 records, not each one.

### 5.3 What is kept apart

- **Model time** is not smysl's. `model` is a stage of its own, timed at the provider's call,
  and a snapshot never adds it into another stage's latency (§3, Counting). An
  investigation's view is therefore "smysl took 40 ms of this step, the model 6.2 s", not one
  blended number.
- **I/O wait** is inside a stage's latency where the stage does I/O (the redb store, the
  object store). The snapshot says which stages do, so a slow disk is not read as slow code.

### 5.4 Getting it out

- **The CLI.** `--perf` on any command prints the snapshot to stderr when the command ends.
  `--perf=json` prints it as JSON. Long commands (`ingest`, `lib import`, `tel`) also show
  the 10 s rate in their progress bar.
- **Prometheus text.** `Snapshot::to_prometheus()` returns the exposition format, so a host
  program can serve it from its own endpoint. smysl opens no socket (rule B).
- **Its own telemetry.** `Snapshot::to_series(now_ms)`, with the `tel` feature, returns
  samples as `smysl-series` series: one per stage and measure, at one sample a window, stamped
  with the time the caller passes (A2). A program can keep its own performance
  as smysl telemetry, and investigate a slowdown with smysl itself. Writing them into a store
  is the program's choice (G4).

## 6. Gates (pre-registered)

| Gate | Statement | Fails means |
|---|---|---|
| **PF-1. It runs** | `smysl bench --size s` passes in CI's `bench-smoke` job on Linux, macOS and Windows, in under 2 minutes after the build | The command is not ready to ship |
| **PF-2. Repeatable** | On the release machine, three runs of `--size m` a day apart: the headline rate's CV across runs ≤ 5 %, and every other stage's ≤ 10 % | The rates are noise; the release comparison (§4.5) cannot flag anything real |
| **PF-3. Cheap** | On the release machine, the ledger step (§3) observed by a `Recorder` is at most 2 % slower than unobserved; unobserved, it is within the noise of the same workload at the parent commit, which has no call sites | Part B costs too much to leave on |
| **PF-4. Invisible** | Outputs are byte-equal with a meter and without: in PF-P1, a test runs the ledger step and `check` both ways and compares the bytes; from PF-P4, `xtask determinism` gains a meter axis (each op also run with `--perf`, stdout compared across the two) | A meter reaches an output (G3); the design is wrong, not tuned |
| **PF-5. Agrees with itself** | On W-S, a running program doing only the measured work (any setup, such as copying a store, on another thread) reads over 10 s a rate within 5 % of the one `smysl bench` reports (worded so by A1-8) | Part A and Part B are not measuring the same thing |
| **PF-6. Agrees with the scaling tests** | For `check` and `pack`, the two stages both instruments time: per-call time at sizes doubling from 1k to 16k units, from `smysl bench` on W-S, gives the ratios per doubling of the `scaling.rs` tests within 10 % | One of the two instruments is wrong |
| **PF-7. Same workload** | One seed gives one workload digest on all three platforms of `bench-smoke` | The workloads are not what §4.2 says |

## 7. Questions for R1

1. **Where the clock lives.** Settled in R1 (§10, R1-1): passed in; the facade offers one.
2. **The global probe.** Settled in R1 (§10, R1-1): no global; a meter is scoped. Two stores in
   one process can be observed by two recorders, in two scopes.
3. **`--estimate`.** Worth shipping as first-order, or does it get read as a guarantee?
4. **The 10 % flag.** Right for a release, or should the headline have a tighter one?
5. **Baselines in the repository.** One JSON per release per machine. Is the history worth the
   files?

## 8. Phases

| Phase | What | Exit |
|---|---|---|
| **PF-P1** | `Meter`, `Stage`, `observe`, `span`, `done`, `Recorder`, `Snapshot`, the facade's `perf` and `monotonic`; call sites for `ledger.claim`, `ledger.quote`, `append` and `check`; A2's sentence in `src/lib.rs`; the API goldens | PF-4's test; PF-3 once the machine is free |
| **PF-P2** | `smysl-bench`, reached through the facade (rule A), with W-S ported and seeded and the ledger step; `smysl bench` with JSON, fingerprint, repeats, and the debug refusal | PF-1, PF-5, PF-6 |
| **PF-P3** | The ingest stages and W-T, W-D, W-C, W-L; `index`, `query`, `pack`, `measure`, `sign` and W-Q | PF-7; every stage of §3 reported |
| **PF-P4** | `--perf`, Prometheus text, `to_series`, the progress bars' rate; the `model` stage from `usage` | Part B complete |
| **PF-P5** | `--against`, `--estimate`; the first baseline at the 1.22 cut; GE-M7's per-call timer and the overhead per agent step (§4.7) | PF-2; READINESS §6 amended |

## 9. Amendments

### A1. PF-P2: `smysl bench` built, and its gates read (2026-12-08)

- **A1-1. What was built.** `crates/smysl-bench`, pure and on `check-purity`'s list, with a
  clock, environment, file and generator ban (A2 as a check): W-S (`ws::store`), the ledger step
  (`ws::ledger_step`), the runner (`run`, given a `Clock`) and `smysl-bench/1` (`Results::to_json`).
  The facade's `bench` feature, in `cli`, re-exports it as `smysl::bench`; `smysl bench` is
  `src/bench.rs`, which refuses a debug build, reads the clock and the machine, and draws the
  bars. A `build.rs` records the compiler and the commit, the commit only when the facade is the
  checkout's top level. `bench-smoke` runs `--size s` on Linux, macOS and Windows. The
  `scaling.rs` tests of `smysl-check` and `smysl-pack` time W-S from the same generator.
  `Recorder` gains `busy_ns` per stage, so a part's own rate is its units over its own time, and
  `ledger.claim` gains a span.
- **A1-2. Where the build differs from the text** (amends §4.1, §4.2):
  - `--json FILE` collided with the CLI's global `--json` (machine-readable stdout). `--json`
    prints `smysl-bench/1` in place of the table, and `--out FILE` writes it.
  - `pack` is a workload, and `--claims N` sets W-S's size outside the three: PF-6 needs both.
  - W-S keeps the scaling tests' claims unchanged, so their history stays comparable; the seed
    draws what has randomness, the telemetry: eight series of an hour at 1 s, a tenth as many
    exact windows as claims (16 to 960), and which windows each step quotes. The claims carry
    no payload field, which `bench-scaling.py`'s did.
  - `check` and `pack` time as many calls a pass as make it 200 ms, fixed by the warm-up.
- **A1-3. Rates on the development machine** (Apple M5 Pro, 18 cores, 24 GiB; release; seed 11;
  not a baseline, which waits for the cut, §4.5):

  | Size | Ledger steps/s | `ledger.claim`/s | `append` records/s | `ledger.quote`/s | `check` a call | `pack` a call | Wall |
  |---|---|---|---|---|---|---|---|
  | s (1,110 units) | 123,527 | 901,226 | 453,645 | 1,246,803 | 0.49 ms | 0.92 ms | 0.8 s |
  | m (10,970) | 115,623 | 960,322 | 410,119 | 1,094,256 | 6.8 ms | 11.5 ms | 2.1 s |
  | l (100,970) | 102,480 | 978,898 | 340,348 | 1,031,271 | 110 ms | 158 ms | 9.2 s |

  Every CV is under 4 %. The sizes run far faster than §4.1 planned (`m` "about a minute");
  W-S alone is quick, and the other workloads are PF-P3's.
- **A1-4. PF-3, met after per-thread counters.** On the ledger step at `m`, observed and
  unobserved alternating in one process, 42 passes each, the first build cost **+3.24 %,
  +2.76 % and +2.97 %** in three runs, against 2 %. A step makes about seven meter calls
  (`ledger.claim`'s span and count, `append`'s span and count, `ledger.quote`'s span and two
  counts), each then two locks and a clock read: about 270 ns of an 8.4 µs step. §5.2 named
  the remedy, per-thread counters or fewer clock reads, and the author chose it; both are
  built (§5.2 as amended):
  - Each thread counts into its own buffer, unlocked, flushed to the per-stage lanes when the
    thread's clock passes an eighth of a second, when an `observe` scope ends (`Meter::flush`,
    a new trait method whose default does nothing), when a `model` operation begins, on the
    thread's own snapshot, and at thread exit. A reset drops counts held from before it.
  - A count inside an operation reuses the thread's last clock reading (the operation's begin
    or a nested end), so it lands in a second the operation was in; outside one, it reads the
    clock. On this machine a clock read is 16 ns and an uncontended lock 4.6 ns, so the clock
    reads were most of the cost.

  With both, five runs: **+1.65, +1.52, +1.50, +1.41 and +1.85 %**, median +1.52 %. The bench's
  rates are unchanged in kind: a pass's snapshot is taken after its scope ends, so it is exact.
  (Three runs taken while a system crash reporter held a core read −1.11, −2.76 and +2.57 %;
  they are noise and are not counted. `oko_ledger`'s attempt in PF-P1 could not resolve 2 % at
  its 20 % noise; this one can.)
- **A1-5. PF-5, not met as stated; the two instruments agree.** A program running the ledger
  step at `m` for 13 s, pass after pass on a fresh copy of the store, read **−6.3 % and −7.1 %**
  below the bench (106,785 against 114,975 steps/s). Between passes it copies the store (2.7 ms)
  and drops the grown one (4.5 ms), 7.2 ms against an 87 ms pass, which the program's wall clock
  holds and the bench's timed passes do not. With that setup added, the bench's rate is 106,168:
  **+0.6 %** from the live one. The gap is the test program's own work, not a difference in
  measurement; the gate as written counts it. `tests/agreement.rs` printed both. (Reworded
  and read again: A1-8.)
- **A1-6. PF-6, met at 7 of 8 doublings.** Per-call time from 1k to 16k claims, five runs of
  each instrument, median ratios per doubling:

  | Doubling to | `check` bench | `check` scaling | Δ | `pack` bench | `pack` scaling | Δ |
  |---|---|---|---|---|---|---|
  | 2k | 2.29 | 2.10 | +8.8 % | 2.25 | 2.03 | **+10.9 %** |
  | 4k | 2.20 | 2.07 | +6.4 % | 1.93 | 1.86 | +4.1 % |
  | 8k | 2.30 | 2.13 | +8.0 % | 2.30 | 2.32 | −0.9 % |
  | 16k | 2.13 | 2.26 | −5.6 % | 2.12 | 2.19 | −3.2 % |

  The bench's ratios spread ±0.03 across runs, the test's ±0.2. The miss is at the smallest
  size, and the bench reads higher at the first doubling in both stages: the test times one
  sub-millisecond call (median of 5, 0.53 ms for `check` at 1k against the bench's 0.45 ms over
  113 warm calls), so its 1k is slow and its first ratio low. Both say what READINESS §6 says:
  `check` and `pack` are linear, at 2.1 to 2.3 a doubling (`check` at 16k: 11 ms). (The
  test's timer fixed, and read again: A1-9.)
- **A1-7. PF-1 and PF-7, met** in `bench-smoke`'s first run (CI run 48107072677, commit
  `0f92884`). `smysl bench --size s` passed on all three platforms, in far less than the 2
  minutes PF-1 allows after the build:

  | Runner | Bench | Ledger steps/s | `check` a call | `pack` a call |
  |---|---|---|---|---|
  | ubuntu-latest | 1.9 s | 77,186 | 0.85 ms | 1.80 ms |
  | macos-latest | 1.2 s | 57,408 | 1.29 ms | 2.22 ms |
  | windows-latest | 2.1 s | 46,894 | 1.55 ms | 3.39 ms |

  Every workload's digest is the same on all three (ledger `3bab871a…`, `check` and `pack`
  `e45f474c…`), which is PF-7, read early: its phase is PF-P3, whose workloads it must hold for
  too. The macOS runner's `check` read UNSTABLE (CV 10.5 %), a shared runner's noise; the
  rates are not a baseline (§4.5).
- **A1-8. PF-5, reworded and met.** The author reworded the gate (§6): the running program
  does only the measured work, and any setup, such as copying a store, runs on another thread.
  A1-5 showed the gap was the program's setup, not the instruments; the gate is about the
  instruments. `tests/agreement.rs` now makes the fresh copies on one thread and drops the grown
  stores on another, handing them over by channel, so the observed thread's 10 s hold the
  ledger step and the hand-over. Three runs at `m`, about 150 passes each: live **114,779,
  115,134 and 116,092** steps/s against the bench's 117,134, 116,928 and 117,913: **−2.0 %,
  −1.5 % and −1.5 %**, within 5 %. The live rate still reads a little low; the hand-over and
  the 10 s window's partial second are in it.
- **A1-9. PF-6, met at 8 of 8 doublings, after the scaling tests' timer was fixed.** The
  `check` and `pack` scaling tests timed each size as the median of five single calls (A1-6).
  Their timer now makes one untimed call, then times each of five samples over as many calls
  as fill 50 ms, and reports milliseconds a call. The bench was not changed. Five runs of each
  instrument, median ratios per doubling:

  | Doubling to | `check` bench | `check` scaling | Δ | `pack` bench | `pack` scaling | Δ |
  |---|---|---|---|---|---|---|
  | 2k | 2.28 | 2.22 | +2.5 % | 2.22 | 2.19 | +1.2 % |
  | 4k | 2.23 | 2.18 | +2.4 % | 1.96 | 1.89 | +3.7 % |
  | 8k | 2.22 | 2.22 | −0.2 % | 2.28 | 2.29 | −0.3 % |
  | 16k | 2.10 | 2.03 | +3.1 % | 2.07 | 2.05 | +1.0 % |

  The worst is +3.7 %, against 10 %.
- **A1-10. PF-3's second half, met.** Unobserved, the ledger step at HEAD (call sites in,
  per-thread counters) against the parent of PF-P1 (`00a79a2`, no call sites): one timing
  program, with HEAD's W-S generator, built against each tree's crates in release. Twelve rounds,
  the order alternating, each the median of 21 passes after an untimed one. Parent 86.60 ms a
  pass (CV across rounds 1.4 %), HEAD 85.78 ms (2.2 %): HEAD **−0.96 %**, 95 % interval
  **[−1.70 %, +0.33 %]** (10,000 bootstrap draws of the rounds, seed 20261208). The interval
  holds zero and is narrower than either build's round-to-round spread: an unobserved call
  site's cost is within the noise. One HEAD round read 92.0 ms; it is in the figures.

### A2. PF-P3: every stage reported, and the workloads of §4.2 (2026-12-08)

- **A2-1. Call sites, every stage of §3 but `model`** (PF-P4's). Each counts once, where the work
  is done, and never inside an inner loop:

  | Stage | Where | Units, bytes |
  |---|---|---|
  | `ingest.tel` | each `smysl-tel` reader (`prom`, `otlp` JSON and protobuf, `otlp-traces` both, `k8s/1`, `zabbix/1`, Zabbix history and trends, `journald/1`, CloudEvents), through one wrapper | records produced, bytes read |
  | `ingest.text` | `Library::add`, `append` and `supersede`, at their common `add_with` | parts added, the input's bytes |
  | `ingest.doc` | `stage::prepare_under` and `prepare_checked`; `import::from_csv` | units staged; the CSV's bytes |
  | `ingest.lib` | `smysl-lib` `import`, once its files are decoded | files, their bytes |
  | `index` | `smysl-retrieve` `MemPostings::index`; `smysl-text`'s table builders (`rebuild`, `rebuild_over`, `on_append`) | tokens indexed, the text's bytes |
  | `query` | `smysl-query` `exec::run` | one query answered |
  | `pack` | `smysl-pack` `pack` | one pack built, fitting or not |
  | `measure` | `smysl-measure` `run_with`, around each measure's own run, after its recipe is stamped and admitted | one measure computed; a declined one is not counted |
  | `sign`, `verify` | `sign_record`; the private `verify_with` behind `verify_record`, `verify_store` and `verified_attesters` | one signature, the record's bytes |

  Where the text differs from §3: there is no `Session::ingest` (the model path is
  `Ingestor::ingest`, which stages through `prepare_under`, so it is counted there) and no
  `EventStore` (it is `Substrate::add_events`). `ingest.tel` is counted at the readers and not
  again at `Substrate::add` and `add_events`, which take the same records. `Bm25::index_with`
  is not counted: its tokens are inside the BM25 crate's embedder and could only be counted by
  tokenising twice. "Also counted" in §3 (tokens read by a measure, mismatches, duplicates
  refused) is not: a `Meter` hears units and bytes only. Spans nest as §3 says they may: staging,
  `lib import` and a query's own index each hold a `check` or `index` span inside theirs.
- **A2-2. The workloads, all generated from the seed in the bench crate** (§4.2, as built):
  - **W-T:** six services on a fixed call path; spans in OTLP JSON exports of a thousand,
    journald pages of log lines from templates, Prometheus scrapes once a second (two counters
    and a gauge), and a `k8s/1` Deployment snapshot of each service; `payment`'s image changes
    halfway, and its spans, logs and gauge show it. Spans and log lines are 40 % each of the
    records, samples 16 %, snapshots the rest. A pass reads, records and adds them to an
    in-memory substrate.
  - **W-D:** USFM books, a megabyte at most and at least one in each of three scripts (Latin with
    diacritics, Cyrillic, Greek), words from fixed lists at Zipf frequencies. A text library's
    search runs over units, which `text add` does not make, so a pass appends a unit a verse, as
    an extraction would, before completing the index: W-Q's library queries need them.
  - **W-C:** `telegram/1` exports of at most 10,000 messages, five speakers, replies and links,
    words from W-D's Latin list. The reader needs `serde_json`, so W-C is behind the bench
    crate's `chat` feature, which the facade's `bench` turns on (purity's `NOT_IN_THE_CORE`).
  - **W-L:** W-S's records cut into files of ten claims, as CBOR; each claim's grounds are in
    earlier files, so the files include one another. All are imported as one batch.
  - **W-Q:** a hundred queries: over W-S, finds, a filter, walks over grounds and rebuttals, and
    packs at 500, 2,000 and 8,000 tokens; over W-D, finds of words at three Zipf bands, alone,
    with a pack, an order or a limit. sq's `measure` stage dispatches through the facade, so the
    measures are a workload of their own, not queries. A query over a store with no postings
    builds its index first, and that is in its latency (p90 5 ms at `s`, where a library query
    is 0.2 ms).
  - **`doc`, `measure` and `sign`** need no set of their own: `doc` imports a CSV of readings and
    stages W-S's claims as one batch; `measure` runs T1 to T7 over W-D (T3 needs 50,000
    characters a text and declines at `s`); `sign` signs every record of W-S with a key from a
    fixed seed and verifies each.
- **A2-3. The library workloads need a disk**, which the bench crate may not touch. The CLI
  makes a directory under the system's temporary one and passes it in (`Options::scratch`), as
  it passes the clock; `smysl-text` and `smysl-lib` write there, a subdirectory a pass, and the
  CLI removes it. A library workload without one is refused, not run.
- **A2-4. The result** gains, per run, the set, its size and unit (`items`, `item`) and its
  bytes, in place of `claims` and `units`; and, per stage, `p50_ns`, `p90_ns` and `p99_ns`. A
  workload's headline is what it does a second over the pass; beside it, every stage the pass
  heard, each over its own busy time. `ledger`, `check` and `pack` keep PF-P2's digests.
- **A2-5. At `s` on the development machine** all ten workloads take 9.3 s: `tel` 205,000
  records/s (readers alone 1.0 M/s), `text` 412 parts/s with `index` at 6.9 M tokens/s, `doc`
  230,000 units/s, `lib` 4,800 files/s, `query` 576/s (p50 164 µs), `measure` five measures a
  second (T1 to T7 are statistics, not lookups), `sign` and `verify` 32,000 records/s together.
  Not a baseline (§4.5).
- **A2-6. PF-P3's exit.** Every stage but `model` is reported: `tests/cmd_bench.rs` runs every
  workload and requires each. PF-7 for the new workloads waits on `bench-smoke`.
- **A2-7. PF-7 met for every workload.** `bench-smoke` at `944841b` gives each of the ten
  workloads one digest on Linux, macOS and Windows (seed 11, size `s`): ledger `3bab871a…`,
  check and pack `e45f474c…` (W-S's store), tel `2b7ea724…`, text `96792ae6…`, doc `d793c07d…`,
  lib `173b22b5…`, query `d9d12999…`, measure `7171e49b…`, sign `5290c64e…`. W-Q changes after
  this reading (A2-8), so its new digest is read again on the next `bench-smoke`.
- **A2-8. W-Q failed at `m`, found by PF-2's first run.** Its packs took a whole find; at 10^4
  claims the find's units oblige more than the smallest budget (518 tokens against 500), `pack`
  declined, and the bench panicked. `bench-smoke` runs `s`, so CI could not see it. Each pack now
  bounds its find with `limit 5` (twenty already oblige 518), and the set runs at `s`, `m` and
  `l`. The set is checked once, untimed, before the passes, so a query that fails is an error the
  command reports. PF-2's first run used the build with this fix; runs two and three use the same
  binary.
- **A2-9. PF-7 read again after A2-8.** `bench-smoke` at `dfaca9d` gives all ten workloads one
  digest on Linux, macOS and Windows; query's is now `ebab5250…`, and the other nine are A2-7's.

### A3. PF-P4: Part B's outputs, and the `model` stage (2026-12-08)

- **A3-1. `--perf` and `--perf=json`** (§5.4), a global flag. When the command ends, each stage
  that did anything is printed to stderr: units and the stage's unit (`Stage::unit()`, new), bytes,
  operations, the rate over the stage's own busy time, and p50, p90, p99 and the maximum since the
  start. `--perf=json` is one object, schema `smysl-perf/1`. The form needs the `=`, so
  `--perf check` is the flag and a command. The CLI makes a recorder only when `--perf` or a rated
  progress display asks for one; any other invocation's call sites stay a thread-local read (G6).
- **A3-2. `Snapshot::to_prometheus()`** (§5.4), in the core: the text exposition format 0.0.4.
  Counters `smysl_stage_{units,bytes,operations,busy_seconds}_total`; gauges
  `smysl_stage_in_flight`, `smysl_stage_rate` (by `window`), `smysl_stage_window_latency_seconds`
  (by `window` and `quantile`) and `smysl_stage_latency_max_seconds`; the summary
  `smysl_stage_latency_seconds` since the start, its `_sum` the busy seconds and `_count` the
  operations; and `smysl_elapsed_seconds`. Every stage series is labelled `stage`. Seconds are
  written exactly from nanoseconds, and no sample is stamped.
- **A3-3. `to_series` is the facade's, not a method** (§5.4 wrote `Snapshot::to_series(now_ms)`).
  The core cannot reach `smysl-tel`, so it is `smysl::perf::to_series(snapshot, now_ms, instance,
  history)`, with `tel`. It reads `to_prometheus()` with smysl's own Prometheus reader as a scrape
  of the target `job="smysl"`, `instance`, and records it as `smysl tel read` records one: `prom`
  series, one per stage and measure, a sample each at `now_ms`, with the process as their origin.
  Counter resets need what came before, hence `history`; `Unrecorded` is a first scrape's. Under
  an observing meter the read is `ingest.tel` work, like any other.
- **A3-4. The `model` stage** (§3). `smysl_provider::complete(provider, request)` brackets one
  call; the six call sites in `smysl-ingest` (`ingest`, `text ingest`, `attest`, `summarise`,
  `link`, the answer path), the registry's routed call and the facade's query translator use it,
  so every call smysl makes is timed where it is made. Each attempt is an operation; a call that
  reached a provider, failed or not, is a unit, with the reply's bytes, as the ingest ledger counts
  calls. An attempt that never left (`Unreachable`, `OfflineViolation`, `Config`) is no call.
  **Deviation:** §3 counts tokens in and out beside calls; a meter has units and bytes, so tokens
  stay in `usage`, the ledger's. No stage's span is open across a call: the ingest spans are
  staging's, after the model has answered.
- **A3-5. Progress shows a rate** where a command has progress to show: `ingest`'s spinners
  show `ingest.doc`'s rate over 10 s, and `lib import` gains a spinner with `ingest.lib`'s.
  **Deviation:** `tel read` has none. It prints a line per object as it reads, which a spinner on
  the same terminal would overwrite; its rate is in `--perf`.
- **A3-6. A percentile is capped at the maximum.** `check --perf` printed a p50 above the
  operation's maximum: a percentile is the top of its bucket, and one operation's bucket can top
  out above it. The true percentile is never above the maximum, so the capped one is still never
  below the true one (§5.1).
- **A3-7. PF-4's meter axis** (PF-4 from PF-P4). `xtask determinism` runs the second of each
  operation's two passes in each environment with `--perf` (after `cargo run`'s `--`, or after
  every smysl in a pipeline), so each operation's stdout is compared across a meter and none at no
  extra run. All 19 operations are identical across their 16 runs. `tests/cmd_perf.rs` checks the
  same for `check`, `pack`, `salience` and `fmt` directly.
- **A3-8. PF-P4's exit.** Part B is complete: §5.4's three ways out are built, every stage of §3
  is reported, and PF-4 is met by the matrix.

### A4. PF-P5, begun: `--against`, `--estimate`, and what `l` costs (2026-12-08)

- **A4-1. `--against FILE`** (§4.5). Runs are matched by workload, size and seed, and stages by
  name; a stage is flagged when its median fell by more than 10 % and by more than three times the
  larger CV, and the exit is 0 either way. "The same fingerprint" (§4.5) is read as the same
  machine and profile: OS, architecture, CPU, cores, memory and build profile must agree, or the
  baseline is refused before any workload runs (G5). Version, commit, compiler and features are
  reported, not refused, since they are what a release changes. A workload whose digest changed
  (A2-8's W-Q) is a different workload, named and not compared.
- **A4-2. `--estimate FILE`** (§4.6). The deployment is an HJSON object from stage to rate,
  `N/s`, `N/min`, `N/h` or `N/d` in the stage's own unit; §4.6's "books a day" is written in parts,
  the unit `ingest.text` counts. A stage's rate is the run's where it is the headline, else the
  first run that measured it; the answer is the sum of shares, as a percentage of one core, with
  the dominant stage named.
- **A4-3. `--from FILE`**, not in §4: either flag over a saved result, without running. A release
  cut compares two results, and a deployment is sized from the committed baseline.
- **A4-4. `measure` at `l` is T6's matrix.** At `m`, `measure` is 6.5 of the run's 7.2 minutes.
  Timed alone on W-D (seed 11): T6, NCD over every pair of texts with T2's codec (Brotli, quality
  11), takes 0.36 s, 3.9 s and 36.4 s at 0.1, 1 and 5 MB (3, 3 and 5 books); T4, 0.72, 6.2 and
  25.8 s, linear at about 50 µs a word; T2, 0.08, 0.80 and 4.1 s; the others under a second. T6
  is quadratic in texts by definition (SMYSL-2.6 §3.7), and its codec is part of its identity. At
  `l`, W-D is about 48 books of up to 1 MiB, 1,128 pairs: about an hour a T6 run, and some seven
  hours over `measure`'s six passes. §4.5's baseline at `l` is not affordable as W-D stands.
- **A4-5. Settled (the author's decision): T6 runs over three texts.** `measure` gives T6 W-D's
  first book in each script, three texts and three pairs at every size (`wd::pairwise`); T1 to
  T5 and T7 keep the whole corpus. T6's cost then grows with a book's length alone. At `m` a pass
  takes about 42 s, from 65 s; at `l`, the six passes take 18.5 min (0.038 measures a second, CV
  0.1 %, 0.9 GB resident), T4 the longest at about 2 min a pass. W-D's digest is unchanged;
  `measure`'s rates are not comparable with earlier ones. PF-2's runs keep the binary they began
  with (A2-8), so they compare like with like.
- **A4-6. GE-M7's per-call timer** (§4.7), after M7-P5c (RFC SMYSL-10 A21). The harness times
  each tool call it executes, `dispatch` alone: the model's request, a repeated call refused
  unrun, and `answer` are outside it. The model's time is summed apart (`model_ns`, retries in
  it), and so is arm (b)'s and (d)'s setup before the first step, opening the ledger and, in
  (d), committing BARO's ranking (`setup_ns`). Each call runs under a `Recorder` of the run's
  own, so arm (b)'s record also says which smysl stages the time went to (`stages`, PF-P4).
  The fields are added to `runs.jsonl`; nothing scored reads them. `ge_m7 steps --runs FILE`
  reports per arm and tool, and (b) − (a) in tool time a step, paired by case, the mean of each
  run's calls.
- **A4-7. The overhead per agent step: 7.6 ms** (§4.7), at `ac2bc8d`, 2026-12-08. Ten of
  M7-P5c's 90 cases, every ninth as `scored-run-cases.txt` lists them (nine fault types), in arms
  (a) and (b), 20 runs. **Settled (the author's decision):** the agent was
  `qwen2.5:14b-instruct` on a local Ollama, not M7-P5c's Haiku, so the run spent nothing. A
  call's cost is the harness's, not the model's; the model decides only which calls are made,
  and the reading is per step.

  | | (a) | (b) |
  |---|---|---|
  | Tool calls | 153 | 121 |
  | A call: mean, p50, p90 | 3.7, 0.13, 2.0 ms | 11.4, 8.5, 13.1 ms |
  | A run: tools; setup; model | 56 ms; 0; 78.6 s | 138 ms; 44 ms; 61.3 s |

  Paired by case, (b) − (a) in tool time a step: mean 7.6 ms, median 7.3 ms, from 5.4 to
  11.3 ms. A step's model request takes seconds, so smysl's ledger is about a thousandth of an
  investigation's wall time. Where (b)'s time goes, per tool call: staging the tool's units
  (`ingest.doc`) 3.5 ms, of which 3.2 ms is the check it runs (`check`; stages nest, §3, so the
  two overlap); `append` 0.08 ms; `ledger.claim` and `ledger.quote` about 2 µs. `logs` is the dearest tool in both arms
  (30 and 51 ms a call, 225 ms at most). The arms made different calls, so a tool's means compare
  different mixes; the paired step is the reading. Not shown at 25 steps: whether `check` after
  each commit grows with the ledger. Nothing scored was read or changed.
- **A4-9. A commit's check grew with the store; it is kept now** (2026-12-09). A4-7 left open
  whether the check after each commit grows. It did: GE-M7's harness staged each commit with
  `prepare_attested`, which checks the whole store with the batch, so a commit cost about 1 µs
  a unit already in the ledger, and a session's total grew with the square of its length. The
  library has had the flat path since AC-8 (RFC SMYSL-3 §17.1), `prepare_checked` against a kept
  `Checked`, which OKO's ledger example uses; the harness did not. Timed on W-S, 25 commits of
  one hypothesis and its `explains` at each size, both paths giving the same diagnostics:

  | Units | Full check a commit | Kept check a commit |
  |---|---|---|
  | 1,210 | 1.3 ms | 0.046 ms |
  | 4,810 | 5.0 ms | 0.047 ms |
  | 18,570 | 24.5 ms | 0.075 ms |
  | 36,170 | 56.8 ms | 0.091 ms |

  In GE-M7 itself the growth was small: a ledger opens at about 630 units (1,620 records), the
  case's series and log templates, and an agent adds tens, so A4-7's 3.2 ms was that opening
  size. Three changes:
  - **`smysl bench`'s `ledger` workload reports `ledger.commit`**: the same steps staged against
    the store's kept check, appended, the check advanced, in passes of their own, so
    `ledger.step` and the digest are unchanged. `ledger.step` builds, appends and verifies but
    never stages, so it was not what an agent's commit costs, and nothing at a cut would have
    flagged a regression in AC-8's path. On the author's machine: 0.037, 0.040 and 0.045 ms a
    commit at `s`, `m` and `l`, flat while the store grows a hundredfold; the workload at `l`
    takes 35 s.
  - **GE-M7's harness commits through `prepare_checked`**, the investigation's view staged with
    its batch rather than appended apart. Its test asserts the kept check equals a full check of
    the ledger after an arm (b) run. Nothing scored changes: both paths report the same.
  - **A4-7's run again**, the same 20 runs at the change: staging a tool's units (`ingest.doc`)
    fell from 3.5 to 0.75 ms a call, and `check` no longer appears. Paired by case, (b) − (a) is
    **5.8 ms a step** (median 4.9, from 3.2 to 12.2), from 7.6. The machine timed slower that hour:
    arm (a), which writes nothing, took 5.1 ms a call against A4-7's 3.7, so the paired figure
    understates the gain the meter shows. What (b) still pays, about 5 ms a call, is outside
    every stage: building the tool's units and the library's write to disk, which `append` (0.14
    ms) does not cover.
  - **A correction to A4-7**: stages nest (§3), so its `check` 3.2 ms was inside `ingest.doc`'s
    3.5 ms, not beside it; the text above, READINESS §6 and the changelog say so now.
- **A4-8. READINESS §6 amended**: the release cut runs `smysl bench --size l` against the
  previous baseline (§4.5); the scaling tests stay as the instrument for a curve's shape.
- **A4-10. The first baseline** (2026-12-09): `Documentation/perf/1.22.0-macos-aarch64-apple-m5-pro-18c-24gib.json`,
  `--size l --workload all` at `6492b99`, a release build on the author's machine (Apple M5 Pro,
  18 cores, 24 GiB, macOS). It took 35 minutes and 4.1 GB resident. Every stage's CV is under
  10 %, the largest `lib`'s `append` at 5.9 %. §4.5 leaves `<fingerprint>` in the name open; it is
  the fields `--against` requires to agree (A4-1), and `Documentation/perf/README.md` says so.
  There is no 1.21 baseline, so nothing is compared; 1.23's cut compares against this one. It
  was taken before the tag: a change that could move a rate, landing before the tag, means
  taking it again.

  The run committed is the second of two. The first, an hour earlier, began on a quiet machine
  and ended with the 1-minute load near 11 from other work on the machine. Read with
  `--from` the second `--against` the first, it flagged nothing, yet the first was slower by 20 %
  on `lib`, 17 % on `measure` and 7 % on `sign` and `query`, while `ledger`, `check` and `doc`
  agreed within 2 %. Neither run's CV called it unstable. So a cut's run waits for a quiet
  machine and records the load while it runs (the second sampled it every 30 s: median 2.5, one
  four-minute spike to 12.6 during `measure`, whose rate, 0.038 a second, matches A4-5's). A
  cut whose run is flagged against its baseline is run again before the flag is believed.

  The headline rates, a second on one core:

  | Workload | Headline | Rate | CV |
  |---|---|---|---|
  | ledger (100,000 claims) | `ledger.step` | 101,157 steps | 1.1 % |
  | ledger | `ledger.commit` | 24,231 commits (0.041 ms) | 0.9 % |
  | check (100,000 claims) | `check` | 942,818 units (107 ms a check) | 1.0 % |
  | pack | `pack` | 6.59 packs (152 ms) | 1.0 % |
  | tel (1,000,001 records) | `tel` | 84,931 records | 0.4 % |
  | text (308 MB) | `text` | 678 parts | 0.8 % |
  | doc | `doc` | 14,705 units | 0.5 % |
  | lib (10,000 files) | `lib` | 128 files | 2.1 % |
  | query (100 queries) | `query` | 3.97 queries (p50 117 ms) | 1.3 % |
  | measure (50 MB) | `measure` | 0.038 measures | 2.0 % |
  | sign | `sign+verify` | 32,547 records | 0.1 % |

  `query`'s `pack`, the stage PF-2 watches, was the one rate slower in the quiet run (2,771
  against 3,111 a second, −10.9 %, within its flag at −16 %).
- **A4-11. PF-2 met** (2026-12-10). Three runs of `--size m --workload all` on the author's
  machine with one binary, `944841b` with A2-8's W-Q fix (`~/smysl-pf2`, its SHA-256 checked
  before each run): 2026-12-08 14:40, 2026-12-09 10:28 and 2026-12-10 13:22, about 20 and 27
  hours apart, each about 7 minutes, the 1-minute load between 1.7 and 2.9 in run 3. Every
  workload's digest is the same in all three. The CV across the three runs' medians, as a
  population standard deviation over the mean (a sample one is 1.2 times larger, and changes no
  verdict):

  | Headline | Run 1 | Run 2 | Run 3 | CV (≤ 5 %) |
  |---|---|---|---|---|
  | `ledger.step` | 111,600 | 106,500 | 110,800 | 2.0 % |
  | `check` | 1,598,000 | 1,523,000 | 1,620,000 | 2.6 % |
  | `pack` | 86.8 | 88.4 | 88.2 | 0.8 % |
  | `tel` | 109,600 | 112,700 | 112,900 | 1.3 % |
  | `text` | 703 | 686 | 694 | 1.0 % |
  | `doc` | 99,950 | 99,540 | 102,000 | 1.1 % |
  | `lib` | 1,900 | 1,895 | 1,908 | 0.3 % |
  | `query` | 43.8 | 43.2 | 43.8 | 0.6 % |
  | `measure` | 0.1077 | 0.1072 | 0.1076 | 0.2 % |
  | `sign+verify` | 32,750 | 32,730 | 32,720 | 0.0 % |

  Of the other sixteen stages (≤ 10 %), the largest is `query`'s `pack` at 5.1 % (22,690,
  20,540 and 20,270 a second: the first run faster, the two since alike), then `lib`'s `check`
  at 2.6 %; the rest are at 2.1 % or under. Run 2 was the slowest in `ledger` and `check`, by 4
  to 5 %. The binary predates
  `ledger.commit` (A4-9), which PF-2 therefore does not cover; A4-10's two `--size l` runs agreed
  on it within 1 %.

## 10. R1 (2026-12-07)

R1 read the draft against `dev/1.22.0` at `a941707`, by grep and reading only. What held: the
design passes `check-purity` as written (smysl-core has no symbol ban, and the four clock bans
are untouched); stdout-only output with `--perf` on stderr makes "invisible" provable; the
`scaling.rs` tests, READINESS §6, `text add`/`append`, `lib import`, `from_csv`, sign and verify,
the planner, the index and the postings are where §3 said; a new `#[non_exhaustive]` enum and
module are additive, with `pub mod translate` as precedent. What it found, and how each is
settled; the text above is amended to match.

- **R1-1. A2.** The global slot broke guarantee A2 ("no global state … clocks and randomness
  are passed in"), which the draft did not mention; and a fat `&'static dyn` cannot be one
  atomic load without `unsafe`, which both crates forbid. **Settled** (the author's decision):
  a meter is scoped to a closure on a thread (`observe`), and the `Recorder` is given its
  clock. New invariant G7; G6 restated.
- **R1-2. The headline measured a path that does not exist.** Rule TQ runs when a store is
  read, not at append; TQ checks numeric quotes against payloads, while text quotes are
  `quote::verify`; W-S had no quotes. **Settled:** the headline is the ledger step, composed
  explicitly (§3); text quotes are their own rate; W-S gains hypotheses with quotes.
- **R1-3. Model time is not in `usage`,** which keeps tokens and a timestamp per run.
  **Settled:** `model` is timed at the provider's call; `smysl-provider` is in the header.
- **R1-4. Nested stages were undefined** (`ingest` calls a model; `check` runs TQ).
  **Settled:** §3's counting rule: units once where done, latency inclusive, model time never
  inside another stage.
- **R1-5. PF-4 was not testable at its phase,** the determinism matrix having no on/off axis.
  **Settled:** a library test in PF-P1, the matrix's meter axis in PF-P4.
- **R1-6. PF-3 compared against a build that cannot exist.** **Settled:** against the parent
  commit.
- **R1-7. §4.7 contradicted the freeze.** M7-P5c's runs carry no per-call times. **Settled:** a
  separate run after M7-P5c, 10 cases, arms (a) and (b).
- **R1-8. Call sites named wrongly:** retrieve is BM25 only; there is no `stage` function; the
  investigation builders append nothing; the series append is `Substrate::add`. **Settled:**
  §3 corrected, and `append` added as a stage of its own.
- **R1-9. `chat-wire` is output, not input.** **Settled:** W-C generates `telegram/1` JSON.
- **R1-10. W-S had no seed, is Python, and differs from the `scaling.rs` stores.** **Settled:**
  ported, seeded, one generator for both.
- **R1-11. PF-6 compared unlike things** (×10 sizes, stages bench does not have). **Settled:**
  `check` and `pack` only, per-call time at doubling sizes.
- **R1-12. PF-1 and PF-7 needed a CI job that does not exist.** **Settled:** `bench-smoke`,
  three platforms, build time excluded.
- **R1-13. Rule A, the API goldens and the contract** were not addressed, and an open trait
  binds later methods. **Settled:** G1 and the header: the CLI reaches `smysl-bench` through
  the facade; goldens and counts updated with the module; `Meter` stays open, later methods
  with defaults.
- **R1-14. Smaller.** G3 said every method returns `()`, but `begin` returns a ticket (G3
  restated); "Probe" already names `x.tel/probe` (renamed `Meter`); per-thread counters were
  justified by contention a synchronous library does not have (a lock per stage, PF-3 to say
  more); `--threads` undefined (dropped); the histogram's resolution unstated (§5.1);
  `bench-scaling.py` does not detect a debug build (§4.3 checks `debug_assertions`).

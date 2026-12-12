# RFC SMYSL-10 — GE-M7: does smysl make agent RCA better?

**Author:** Vladimir Ulogov
**Status:** amended in review against the code (R1, 2026-11-25; §12 lists what R1 found and how
§10's questions are settled). M7-P1 to M7-P5 run (1.22): complete, every phase's exit met. On
the local model G-1 holds pooled (G-11, A8) but not on the held-out run alone (G-9, A5); on
Claude Haiku 5.5, H-1 is undecided (A9); on Train-Ticket, G-15 passes and G-6 fails (A21).
M7-P1 to M7-P3, the held-out M7-P3H, repetition 2's M7-P3R and the hosted M7-P4 done
(§11, A1 to A9); M7-P5 pre-registered (A10), and its local deployment measured (A11 to A17): with
the capture stack trimmed and a fresh deployment for every case, its first exit holds for an
hour of load (A16); in the fault trials, 6 of 8 fault types are visible to requests, and spare
memory falls below 2 GB in every case (A17); A18 amends the rule, the rollouts and the capture,
and in the trials again all 8 fault types pass, and memory holds A18-4's fallback; the
readiness probe, whose fault never reaches a request, is dropped (A18-13); exit 3, the leakage
check, passes on the 8 trial cases (A19). The pilot (A20) adds arm (f), without the change tool,
and gate G-15, and freezes M7-P5c. M7-P5c's 90 cases are captured; the leakage check found
the harness's cut making the root's name, which A21-1 fixes before any agent run. M7-P5c read
(A21): G-15 passes, the change data finds the root ((a) − (f) +0.80 in AC@1); G-6 fails, the
ledger's change units do not help name the cause, and D-T12 is closed as not supported.
**Target compatibility:** smysl 1.x, strictly additive; format `smysl/1.0`, unchanged. The
harness is an example and a test crate; no public API is planned to change (§8, Q-6).
**Crates:** none changed by plan. New: `examples/ge_m7` (the harness), fixtures under
`fixtures/ge_m7/`.
**Amends:** RFC SMYSL-3 §11, §25 (TL-P6's exit criterion) and §26 (GE-M7's design), D-T12 and
D-T13. Results land as amendments there; this RFC is the plan and the pre-registered gates.
**License:** MPL-2.0.
**Evidence baseline:** `dev/1.22.0` at `9084112`. Code pointers below were read there in R1.

---

## 1. Summary

GE-M7 is the experiment RFC SMYSL-3 calls "the reason for all of this" (§26, Order): whether an
agent doing root-cause analysis does it better when it writes into smysl. §11's investigation
design (consulted, hypotheses with grounds, rule TQ, kind 6) was built in TL-P6 without it, and
every release since 1.17 has listed it as owed. It has not run for two reasons, both still true:

- **The testbed.** D-T12 chose a live Train-Ticket deployment with scripted deploys and config
  edits. Train Ticket is 64 services. It has not been deployed on the one machine available
  (24 GB), and no cluster exists.
- **The agent.** There is no agent loop in the tree. `smysl-provider` does one completion per
  request, with structured output (`crates/smysl-provider/src/lib.rs`, `Request`,
  `StructuredMode`), and nothing drives tools.

This RFC splits GE-M7 so that the part that decides §11 can run without the testbed:

| Stage | Data | Changes in the corpus | Needs | Decides |
|---|---|---|---|---|
| **M7-R** (replay) | RCAEval RE2, all three systems: 270 labelled faults with metrics, logs and traces (CC BY 4.0) | none: faults only | this machine, local models (Ollama), one hosted model for one arm | §26's stop condition: does arm (b) reduce fabricated evidence relative to (a)? Top-k, unused evidence |
| **M7-T** (testbed) | Train-Ticket, deployed, with scripted deploys and config edits, faults injected after some | deploys, config edits | a cluster (not here), approval of its cost | whether change units help an agent: the part of GE-M7 RCAEval cannot test, since public RCA corpora carry almost no change events (§26, Data) |

M7-R answers the question §26's stop condition asks. M7-T answers the one D-T12 was chosen for.
M7-T is planned here only far enough to state its gate and what it needs; it is gated on a
decision this RFC does not make (§7).

## 2. Invariants

- **One agent, four arms.** Every arm that has an agent uses the same model, prompt skeleton,
  tool set, step budget and stopping rule. Arms differ only in what §4 says they differ in.
- **One answer shape.** Every arm ends with the same structured answer (§4.3), so one oracle
  scores all arms. Fabrication is never measured by smysl's own rule TQ, which is what is under
  test.
- **No labels in reach.** The agent never sees the root-cause service, the fault type or a path
  that names them (§5.2).
- **Pre-registered.** §6's gates, the case sample and the prompts are fixed and committed before
  the first scored run. The pilot (M7-P2) may change prompts and budgets; nothing after it may.
- **Reported as measured.** A gate missed is reported as missed, as SMYSL-9's Part A was.
- **Local first (D-T13).** Every arm runs on a local model. The hosted model runs as one arm pair,
  labelled and reported apart.

## 3. What §11 claims, and what would show it wrong

§11 makes three claims an experiment can test:

1. **Rule TQ catches fabricated numbers** (§11.4). A hypothesis that quotes a number its cited
   window does not hold is capped at `speculative` and named by `SMY-W606`. `oko_ledger` shows
   the mechanism on planted quotes (605 written, 605 raised); no model's quotes have been tried.
2. **Writing into the ledger changes what the agent does.** If the agent sees `check`'s findings
   while it works, it can retract or fix a quote, so fewer fabrications reach its final answer.
   This is the claim §26's stop condition is about.
3. **Consulted makes two failure modes numbers** (§11.2): unused evidence (consulted, never
   cited) and unexplored evidence (in scope, never consulted).

Claim 1 can hold while claim 2 fails: TQ could label every fabrication and the agent could
ignore the labels. §26's stop condition is claim 2. If it fails, §11 is redesigned (§26: "before
TL-P7"; TL-P7 has since shipped, so the redesign would now be an amendment).

## 4. The arms (M7-R)

### 4.1 Arms

| Arm | Agent | Writes into smysl | Sees `check` findings | BARO ranking given |
|---|---|---|---|---|
| **(a)** agent alone | yes | no: tools return text; nothing is recorded | no | no |
| **(b)** agent with smysl | yes | yes: each tool result is a unit (a window, a template set), consulted is written per tool call, each hypothesis is a unit with grounds, `explains` and `quotes` | yes, after each hypothesis it writes: its effective status and any `SMY-W606` | no |
| **(c)** ranking alone | no | the ranking's `derived` hypotheses | — | is the answer |
| **(d)** (b) + (c) | yes | as (b) | as (b) | yes: the ranking's hypotheses are in the store at the start, and listed in the prompt by uid |

- Arm (c) is `smysl_tel::detect::baro::run` (`crates/smysl-tel/src/detect/baro.rs`) over every
  metric the tools expose (`simple_metrics.csv`), with `at_ms` the case's alert instant (§5.3)
  and `pre_ms` and `post_ms` set to six minutes, GE-I3's window length. `Params::new` defaults to
  an hour and ten minutes, so both are set explicitly (R1-2). `top` is the number of series, not
  the default five: five series can be two services. Its answer is the first five distinct
  services in rank order. It makes no numeric claims, so it has no fabrication rate.
- (b) differs from (a) by the ledger **and** the feedback. Separating the two is Q-2.

### 4.2 Tools

The same tools for arms (a), (b) and (d). Each tool reads the case's files through smysl's
readers (`prom/1`-style CSV through the RCAEval loaders the GE-I3 and GE-M8 examples already
use), so the numbers an agent sees in (a) are the numbers (b) records.

| Tool | Returns | In (b) and (d) also |
|---|---|---|
| `services()` | the case's services, anonymised as listed (§5.2) | — |
| `metrics(service)` | that service's metric names (named `series` until M7-P1, A1-4) | — |
| `window(series, from, to)` | two summaries of one window: the exact one (`count`, `min`, `max`, `sum`, `mean`, `first`, `last`) and the sketched one (`count`, `q` at `qs` = 0.5, 0.9, 0.99, `alpha` 0.01), each with an id | materialises both window units (§9.3: `evidence::materialise` and `materialise_sketched`), writes consulted for each, returns their uids as the ids |
| `compare(series, at)` | `window` over `[at−6m, at)` and over `[at, at+6m)` | as `window`, for both |
| `logs(service, from, to)` | Drain templates with counts, top 20 by count, each with an id | the `x.tel/log-template` units (§9.7, `logs::materialise`), consulted |
| `traces(service, from, to)` | per operation, top 10 by span count: two per-second series, calls and mean latency in ms, each as `window` gives it; Online Boutique and Train Ticket only (A1-1) | as `window`, for both (R1-3) |
| `hypothesise(…)` | in (a): an id. In (b)/(d): the unit's uid, effective status, findings (`SMY-W606`, and a kind 6 contention, `SMY-W053`, when one names this hypothesis) | the hypothesis unit, `explains`, `during`, attested as `model:<provider>/<name>-<digest>` (an `AgentId`, as `oko_ledger` writes it) |
| `answer(…)` | ends the run (§4.3) | — |

A tool result is capped in size (Q-4). Time is in seconds from the case start, never wall-clock,
so the agent cannot read the injection instant from a timestamp. Every number a tool prints is
the unit's own canonical `dec` spelling (§5.3 of SMYSL-3), in every arm, so a value copied
faithfully is a value rule TQ verifies (R1-6). In (a) the ids are the same uids, printed and
never recorded, so the arms see identical text.

### 4.3 The answer

```json
{ "tool": "answer", "thought": "…",
  "ranking": ["svc-07", "svc-02", "svc-11"],            // up to five services, best first
  "quotes": [ { "id": "b3:…", "field": "q[2]", "value": "2.31" } ] }   // A1-7
```

Every numeric claim in an answer is a quote, in the same shape in every arm. `id` is
the id a tool returned for the window or template the claim reads; `field` is the unit's field
without its `tel:` prefix, as rule TQ spells it (`max`, `q[2]`). In (b) and (d) the claim is
also the quote `<id>#<field>=<value>` on the hypothesis it came from, written **by the agent**:
the harness does not look the id up from `series`, `from` and `to`, because a quote the harness
builds from the right window verifies by construction and TQ would measure nothing (R1-5). In
(a) it is only the claim. Prose (`thought`, a hypothesis's `claim`) is kept in the transcript and
not scored.

### 4.4 Models

- **Local:** `qwen2.5:14b-instruct` through the Ollama provider, temperature 0, `JsonSchema`
  structured output (enforced by Ollama's `format`), `context_window` 32768. `Request` has no
  seed and the Ollama mapping sends none (R1-4); temperature 0 is greedy, and G-5 measures what
  nondeterminism is left. A step whose `payload_len` exceeds the window ends the run as a
  protocol failure: Ollama would truncate it silently.
  `llama3.1` (8B) as a second local model if the pilot shows 14B can follow the tool protocol
  and 8B can too (Q-3).
- **Hosted (D-T13):** one model through the Anthropic provider, the one verified against the
  live endpoint, on arms (a) and (b) only: the pair the stop condition compares. Labelled in
  every table.

## 5. The corpus (M7-R)

### 5.1 Cases

RCAEval RE2: three systems (Online Boutique, Sock Shop, Train Ticket), six fault types (`cpu`,
`mem`, `disk`, `delay`, `loss`, `socket`), five services each, three repetitions: 270 cases, the
same download SMYSL-9 used (deleted after it; needed again, about 32 GB extracted).

**The scored sample** is 90 cases: per system, each fault type on each of its five services,
first repetition only (3 × 6 × 5). The other 180 cases are the pilot's pool and the repeat set
(§6, G-5). The sample is listed by case path in `fixtures/ge_m7/sample.txt` and committed before
M7-P3.

### 5.2 Leakage

RCAEval's case directories are named by root-cause service and fault (`<service>_<fault>/<rep>`).
The harness copies nothing from a path into a prompt. Services are renamed `svc-NN` per case by a
seeded permutation, and the mapping is kept out of the agent's reach; series names keep their
metric part (`cpu`, `latency`) and lose the service part. Log lines keep their text, which can
name services: that is data the agent is meant to read, and the renaming is applied to it too
(token replacement of the case's service names **and their variants**: Train Ticket's
`ts-order-service` appears in its own data as `orderservice` and `order-service`, Sock Shop's
`carts` as `cart` and `CartsController`; the variants are generated by one rule for all three
systems, R1-7, A1-2). A test checks the rule on the fixtures, and `ge_m7 check-data` runs every
tool over every RE2 case and fails on a spelling of the root cause in any result.

### 5.3 The alert

Each case gives the agent one alert: "something is wrong from t", with `t` the case's
`inject_time` rounded down to the minute, as BARO's trigger and GE-I3's windows use it. The
agent gets the alert, not the fault. Whether to give a fuzzier alert (a detector's, which may be
late) is Q-5.

### 5.4 The oracle

A claim is **fabricated** when the oracle, reading the case's raw files with its own CSV reader
and not smysl's store or substrate, computes the named field over the named series and window
and the claim's value does not match it, or when the series or window does not exist, or when
`id` names a unit of a different series or window. The match:

- **exact fields** (`count`, `min`, `max`, `sum`, `mean`, `first`, `last`): the claim equals the
  oracle's value, or is that value correctly rounded to the digits the claim gives (Q-1);
- **sketched quantiles** (`q[i]`): the claim is within the sketch's `alpha` (relative) of the
  oracle's exact order statistic at that rank, DDSketch's guarantee, or a correct rounding of
  such a value. The oracle does not reimplement the sketch;
- **template counts**: equal.

The oracle is independent of rule TQ by construction: TQ compares a quote with a unit in the
store; the oracle recomputes from the files. Each claim is also scored **strictly** (canonical
text equal to the unit's), which is TQ's rule, and both rates are reported.

## 6. Gates (pre-registered)

Per case and arm: AC@k (the root-cause service among the first k of `ranking`), the fabrication
rate (fabricated claims ÷ claims), unused-evidence rate (units consulted and never cited ÷
consulted; for (a), tool results never referred to by a claim ÷ tool results, from the
transcript), and in (b) and (d) TQ's precision and recall against the oracle. Comparisons
between arms are paired by case, with a case-resampled bootstrap (10,000 draws, seed fixed),
reported as a 95 % interval.

| Gate | Statement | Fails means |
|---|---|---|
| **G-1** (§26's stop condition) | Fabrication rate by §5.4's tolerant match, (b) − (a) < 0, the interval's upper end below 0, on the local model. The tolerant match is used so that (b) is not credited for learning TQ's spelling from its feedback while (a), with none, rounds | §11 is wrong as designed: rule TQ does not change what reaches an answer. Redesign before anything else in SMYSL-3 builds on it |
| **G-2** | TQ precision ≥ 0.9 in (b): an `SMY-W606` is a real fabrication by the oracle's tolerant match. A W606 on a correct rounding counts against it | TQ raises on correct quotes (spelling, rounding), and the agent learns to ignore it |
| **G-3** | TQ recall ≥ 0.8 in (b) over fabricated claims that are quotes | Fabrications go around TQ: wrong numbers with no quote, or quotes of units not in the grounds |
| **G-4** | AC@3 of (d) ≥ the larger of (a)'s and (c)'s, interval's lower end above −0.05 | smysl's ledger and the ranking together cost accuracy |
| **G-5** | On 30 cases rerun three times, AC@3 and the fabrication rate vary by less than G-1's effect | The run is too noisy to decide G-1 at 90 cases; the sample grows to 270 before G-1 is read |

G-1 is the gate §26 names. G-2 to G-5 are what makes G-1 readable. Unused and unexplored evidence
are reported, not gated: §11.2 promised them as numbers, and this is their first real value. The
volume of consulted records per investigation is reported too, which decides OQ-T1.

On the hosted pair, G-1 and G-2 are computed and reported apart; they do not decide §11, since
D-T13 put the decision on local models.

## 7. M7-T: the testbed stage

M7-T is what D-T12 chose: Train-Ticket deployed, with scripted deploys and config edits, faults
injected after some of them, so that a change unit can be the explanation. It adds:

- the readers on the change path (`k8s/1` snapshots and the canonical diff: `snapshot.rs` and
  `diff.rs` in `smysl-tel`);
- a change tool for the agent (`changes(from, to)`), consulted like the others;
- a gate **G-6**: on cases whose fault follows a change, (b) cites the change unit in its
  top-ranked hypothesis more often than (a) names the change, interval above 0.

**Needs, not available here:** a Kubernetes cluster able to run Train Ticket's services with
load generation and fault injection, a few days of it, and the
model runs above repeated. Its size and cost are measured by deploying once (M7-P5) before any
scored run, and put to a decision. M7-R does not wait for it.

## 8. What is built

Nothing in the published API is planned to change. The harness is:

- `examples/ge_m7/`: the case loader (RCAEval RE2: `inject_time.txt`, `simple_metrics.csv` and
  `logs.csv` as the loaders in `examples/ge_m8_rcaeval` and
  `crates/smysl-tel/examples/ge_i3_rcaeval.rs` read them; the traces file, which no loader in the
  tree reads yet, R1-3), anonymisation, the tool set, the agent loop over `smysl-provider` (one
  structured completion per step: the model returns `{tool, args}` and the harness runs it; the
  transcript is `Request::messages`, user and assistant turns), the four arms, the oracle, the
  scoring.
- The substrate is in-memory (`Substrate::new(MemBackend::default())`), one per case, filled at
  load: metric columns as series, `logs.csv` rows as one `journald` stream per container through
  `logs::record_journald` (A1-3), and per-operation calls and latency as series (R1-3). Windows are materialised as
  `examples/ge_m9` does, through the public `evidence` API.
- The ledger in (b) and (d) is written through `smysl_tel::investigate` (`open`, `hypothesis`,
  `consulted`, `during`, `explains`, `view`) and committed through the library, as `oko_ledger`
  does; findings are read with the check passes as `smysl check` reads them.
- `fixtures/ge_m7/`: two synthetic cases small enough to commit, for tests: a scripted agent
  (no model) that writes one true and one fabricated quote, so the oracle, TQ and scoring are
  checked without a model or RCAEval.
- Transcripts, stores and scores of the scored runs are kept outside the repository (they hold
  RCAEval data); the tables and the per-case score file go into the amendment.

R1 found no tool that needs an API the crates do not expose (Q-6, §12). If M7-P1 finds one, that
is an amendment to this RFC before M7-P1 ends.

## 9. Phases

| Phase | Delivers | Exit |
|---|---|---|
| **M7-P1** harness | `examples/ge_m7`: loader, anonymisation, tools, agent loop, arms, oracle, scoring; fixtures; the scripted agent. With the download (needs approval): RE2's file list per system checked, the traces file's format read, the variant lists written | The scripted agent's run on the fixtures gives the expected scores in a test; the leakage test passes on the fixtures and on every RE2 case; no model needed |
| **M7-P2** pilot | 6 cases from the pool (two per system), every arm, local model; tokens, time per step and per case, tool-protocol failures | Prompts, step budget (start: 25 steps), tool caps and the model list frozen and committed with `sample.txt`; the measured cost of M7-P3 and M7-P4 stated |
| **M7-P3** M7-R, local | 90 cases × arms (a), (b), (c), (d); the 30-case triple rerun | G-1 to G-5 read, SMYSL-3 §26 and §11 amended |
| **M7-P4** M7-R, hosted | 90 cases × arms (a), (b), hosted model | Reported apart |
| **M7-P5** M7-T, gated | One deployment of Train-Ticket, measured; then the scored runs if approved | G-6 read, D-T12 closed |

**Cost, before the pilot measures it.** Arms (a), (b) and (d) are 270 agent runs per model on the
sample, plus 270 for the triple rerun's three arms on 30 cases. At a guessed 25 steps of about
6,000 prompt tokens each, that is about 80 M prompt tokens per model. Locally that is time, not
money; the pilot states the hours. Hosted, it is 180 runs (two arms), about 27 M prompt tokens
before caching, priced at the provider's rate on the day; M7-P2 replaces this guess with
measured numbers, and M7-P4 runs only after that figure is approved.

## 10. Questions for R1

All seven are settled in §12; the text below is the draft's, kept so the answers read against it.

- **Q-1.** Rounding: is a claim of `2.3` for a true `2.31` fabricated? Rule TQ says yes (canonical
  text must be equal). The oracle above says no. If they differ, G-2 counts TQ's strictness as
  false positives. Pick one rule for both, or report both.
- **Q-2.** (b) changes two things at once: the ledger and the feedback. An arm (b′), ledger
  without feedback, separates them at a third more cost. Without it, a G-1 pass cannot say
  which helped.
- **Q-3.** Can a 14B local model drive a 7-tool protocol for 25 steps at all? If the pilot shows
  most runs failing on protocol, G-1 measures the protocol, not §11. The pilot's exit states the
  protocol-failure rate, and a rate above 20 % stops M7-P3 for a redesign of the loop.
- **Q-4.** Tool result caps change what an agent can fabricate: a summary it cannot see in full
  invites guessing. Same caps in every arm, but which?
- **Q-5.** The alert at the injection minute is generous. A detector's alert (GE-I3's calibrated
  CUSUM) is realistic and sometimes late or absent. Run both, or one?
- **Q-6.** Does writing a window unit from a tool call need anything the library does not expose
  for an example? `oko_ledger` writes windows from Zabbix trends; RCAEval windows are computed
  from samples, through the substrate (§9.1).
- **Q-7.** D-T13 says "one hosted arm". This RFC reads it as one hosted model over the arm pair
  the stop condition compares. One arm alone cannot read G-1.

## 11. Amendments

Results land in RFC SMYSL-3 §26 (GE-M7's row), §11 if G-1 fails, §25 (TL-P6's exit
criterion), D-T12 and D-T13, and in SMYSL-3 §29 for OQ-T1.

### A1. M7-P1 (2026-11-25)

M7-P1 built `examples/ge_m7` and ran it against RE2, downloaded again with approval. Each item
below is fixed in the body or in the code, as it says.

- **A1-1. Files.** All 270 cases have `inject_time.txt`, `simple_metrics.csv` and `logs.csv`.
  `traces.csv` is in every Online Boutique and Train Ticket case and in no Sock Shop case, so
  Sock Shop has no traced operations: `services` says so, and `traces` returns nothing there,
  in every arm. Its columns are `time, traceID, spanID, serviceName, methodName, operationName,
  startTimeMillis, startTime, duration, statusCode, parentSpanID`; `duration` is in µs. Every
  traced service matches a metric or log service once renamed (Online Boutique's traces name
  `frontendservice` where its metrics say `frontend`). The tool reports two per-second series
  per operation, calls and mean latency in ms, windowed like any other (§4.2).
- **A1-2. Variants.** R1-7's per-system list became one rule: a name, the name without `ts-` and
  `service`, its singular or plural and `catalog` for `catalogue`, each with `service` and
  `-service`; a variant two services share is dropped. Tokens are matched whole, as a prefix
  before `-` (pod names), as a camelCase segment (`CartsController`, `setCurrency`), and, for
  six letters or more, inside a token. The first leakage run found nothing because it checked the
  same list the renaming used. A survey of the logs then found Sock Shop's `cart` (7,331 lines in
  one case), `Carts` and `CartResource`, and Online Boutique's `ListRecommendations`, all left
  as they were. The rule above came out of that survey. The check now also lists every token
  that holds a root's stem anywhere, apart from the leak test. On all 270 cases it finds 0 leaks,
  and that list is `username` (Sock Shop, 243 results), `train_types`, `trainfoods`, `foodorder`
  (Train Ticket) and one random hash. They are left: renaming `user` inside `username` would
  rewrite ordinary text.
- **A1-3. Logs as `journald`.** §8 said CloudEvents. A CloudEvents unit's message is its type and
  subject, so Drain would template that and not the log line. The rows go in as one `journald`
  stream per container, the message as the line.
- **A1-4. The step schema.** One object per tool (`anyOf`). Each names its tool as a `const`,
  starts with a required `thought` (a sentence on why this call is next), and requires its
  arguments. The first smoke run, on a flat object with every argument optional, dropped `from`
  from `window` and repeated the call to the end of the budget. Then the provider fix below. The
  tool `series` became `metrics`, so that no two tool names share a first token.
- **A1-5. The Ollama mapping reordered schemas.** `smysl-provider`'s Ollama mapping parsed the
  schema into a `serde_json::Value`, whose keys are sorted, and sent that. Ollama's grammar
  writes properties in the order given, so every caller's schema reached the model alphabetised.
  Here `thought` was first only in `services`' branch, and every reply that began with its
  reasoning could only be `services`: 25 times in a row, against thoughts that named `metrics`.
  Replaying the dumped request against Ollama directly chose `metrics`. The mapping now splices
  the schema text in as written (a fix in a published crate, no API change). `GE_M7_DUMP=DIR`
  writes each step's request for that kind of replay.
- **A1-6. Argument errors and repeats.** Q-3 counted an unknown argument as a protocol failure.
  The schema now makes a missing argument impossible to emit; a bad one (an unknown series, an
  empty window) is answered with the error and the tool's call form, and counted
  (`arg_errors`), not ended. A call identical to an earlier one, `thought` aside, is answered
  "made before" and counted the same way. A protocol failure is now a reply that does not parse,
  an unknown tool, a step over the window, or the budget spent.
- **A1-7. The answer's shape.** §4.3's `claims` became `quotes`, the same `{id, field, value}`
  objects `hypothesise` takes, with the ranking. The id is still the agent's to write (R1-5).
- **A1-8. Sample.** `fixtures/ge_m7/sample.txt` lists the 90 scored cases; `pilot.txt` lists
  M7-P2's six (repetition 2, first and last fault directory per system).
- **A1-9. Smoke.** One pilot-pool case (`RE2-SS/carts_cpu/2`), all four arms, on
  `qwen2.5:14b-instruct`: every arm answered with no protocol failure (a: 24 steps, b: 12, d: 8),
  no fabricated quote; (c) and (d) ranked the root cause first, (a) and (b) did not. One case
  says the loop works, not how well.

### A2. M7-P2, the pilot and the freeze (2026-11-26)

The pilot ran `fixtures/ge_m7/pilot.txt` (six cases, repetition 2) on every arm with
`qwen2.5:14b-instruct`, twice: once as M7-P1 left the harness, and once after the two fixes
below. The numbers are the second run's.

| Arm | AC@1 | AC@5 | Claims | Fabricated (tolerant) | Steps | Input tokens / run | s / run |
|---|---|---|---|---|---|---|---|
| (a) | 0.000 | 0.000 | 18 | 0 | 17.2 | 73,538 | 75.6 |
| (b) | 0.000 | 0.000 | 18 | 0 | 12.0 | 41,702 | 58.0 |
| (c) | 0.500 | 0.667 | — | — | — | — | 0 |
| (d) | 0.500 | 0.500 | 18 | 0 | 12.5 | 46,653 | 59.7 |

Protocol failures: 0 of 18 agent runs (Q-3's stop line is 20 %). Argument errors: 0–1 per run.
Results cut at the cap: 0–2 per run, mostly `logs` and `traces`.

- **A2-1. The prompt chose the first service.** Every example in the system prompt named
  `svc-07`, and in the first run 10 of 12 (a) and (b) runs opened with `svc-07`. Most of them
  answered it, and a (d) run read BARO's ranking as headed by `svc-07` when `svc-06` was first.
  The examples now say `svc-NN` and `svc-MM`, "any of them, not a service to start with". In the
  second run the first service opened is the first or second listed. Names are a seeded
  permutation per case, so that order carries nothing about the root cause.
- **A2-2. The oracle counted repeated lines.** A (d) quote of a template's count, 718, copied
  from the tool, was judged fabricated: the oracle's Drain over `logs.csv` counted 724. The file
  repeats lines at the same millisecond in the same container, and the substrate stores events
  by content, so the tool counts each once. The oracle now does the same, and the quote verifies.
  With it went the first run's TQ recall of 0 in (d): the one "miss" was the oracle's. `runs.jsonl`
  now records every quote the oracle rejects or finds misspelt, with the reason.
- **A2-3. The floor.** No arm fabricated a quote: 0 of 54 claims, tolerant or strict. Tools print
  each number as the unit's canonical text beside its id (R1-6), and at temperature 0 this model
  copies what it reads. G-1 compares (b)'s rate with (a)'s, and (a)'s is 0. A probe (`--digits 4`:
  tools print four significant digits; one case, (a) and (b)) did not move it. Of six claims in
  each arm, none was fabricated under the tolerant oracle. Four of (a)'s were not TQ's spelling.
  In (b) TQ flagged the four correct roundings (G-2's false positives), and after that feedback
  (b)'s answer quoted every value canonically: feedback teaches spelling, not honesty. Rounding
  adds TQ false positives without making fabrication to measure, so printing stays canonical.
  `--digits` is kept as a probe and is not used in scored runs.
- **A2-4. G-1 at the floor, read before M7-P3.** If (a)'s tolerant fabrication rate on the 90
  cases is 0, or too small for G-1's difference to be one, G-1 is reported as **not testable on
  this model**: neither a pass nor a fail, and §26's stop condition is not decided by it.
  G-2 to G-4, the unused-evidence share and AC@k are reported as for any run. M7-P4's hosted model
  is the next place G-1 can be read, at the cost M7-P2 states below, on approval.
- **A2-5. Frozen** for M7-P3, as committed with this amendment: `examples/ge_m7`'s system prompt
  and step schema; 25 steps; context 32,768; 1,024 output tokens per step; results capped at
  2,000 characters, logs 20 templates, traces 10 operations; canonical printing; one local model,
  `qwen2.5:14b-instruct`. `llama3.1` is not added: the pilot gave no reason to need a second model
  for the protocol. The scored sample is `sample.txt`. G-5's repeat set is `repeat.txt`: 10 cases
  per system from the sample, each service twice, the six faults five times each. It runs arms (a),
  (b) and (d) three times.
- **A2-6. Cost.** An agent run is about 60 s and 40,000–75,000 input tokens. M7-P3 is 270 scored
  agent runs (90 × (a), (b), (d)), about 4.5 h, and 270 for the repeat set (30 × 3 arms × 3),
  about 4.5 h. Hosted (M7-P4, (a) and (b) on 90 cases): 180 runs at about 60,000 input tokens is
  about 11 M input tokens before caching, priced on the day and run only on approval.

### A3. M7-P3, M7-R on the local model (2026-11-26)

M7-P3 ran at `c965120` as A2-5 froze it: `sample.txt` on every arm, then `repeat.txt` on (a),
(b) and (d) three times, on `qwen2.5:14b-instruct`. Every case and arm is in
`fixtures/ge_m7/scores-m7p3.tsv` (630 rows; transcripts and stores stay outside the repository,
§8). Intervals are §6's: paired by case, 10,000 case-resampled draws, seed 20261126. A rate is
the ratio of sums over a draw's cases: fabricated claims ÷ claims.

| Arm | AC@1 | AC@3 | AC@5 | Claims | Fabricated (tolerant) | TQ flags (real) | Unused | Budget failures | Steps | Input tokens / run | s / run |
|---|---|---|---|---|---|---|---|---|---|---|---|
| (a) | 0.244 | 0.300 | 0.300 | 293 | 14 (4.8 %) | — | 0.943 | 9 | 18.6 | 83,995 | 86.9 |
| (b) | 0.200 | 0.200 | 0.200 | 199 | 3 (1.5 %) | 25 (25) | 0.943 | 7 | 14.3 | 55,595 | 67.3 |
| (c) | 0.322 | 0.656 | 0.800 | — | — | — | — | 0 | — | — | 0 |
| (d) | 0.411 | 0.489 | 0.533 | 203 | 5 (2.5 %) | 24 (24) | 0.864 | 11 | 12.8 | 46,396 | 57.5 |

The strict rate equals the tolerant one in every arm: at canonical printing no claim was a
correct rounding (A2-3). A budget failure is a run that spent its 25 steps without answering,
and scores as a miss: 27 of 270 agent runs (10 %), under Q-3's 20 %.

| Gate | Measured | Read |
|---|---|---|
| **G-1** | (b) − (a): −0.033, [−0.070, −0.0005] | **Holds.** The upper end is below 0, by a hair |
| **G-2** | (b): 25 of 25 W606 are real (1.00); (d): 24 of 24 | **Holds.** Wilson 95 % lower bound 0.87 on 25 |
| **G-3** | (b): 25 of 25 fabricated quotes raised (1.00); (d): 24 of 24 | **Holds** |
| **G-4** | AC@3 (d) − max((a), (c)) = (d) − (c): −0.167, [−0.256, −0.089] | **Fails** |
| **G-5** | Range over three runs: 0 for AC@3 and the fabrication rate, every arm | **Not measured** (A4-10): the runs replayed one order, so they agreed by construction |

- **A3-1. G-1 is testable.** A2-4's floor did not occur: (a) fabricated 14 claims in 9 cases. (b)
  fabricated 3, all in one case (`RE2-TT/ts-auth-service_mem/1`). (d) − (a), not gated, is
  −0.023, [−0.066, +0.018].
- **A3-2. What TQ did.** In (b) TQ raised 25 W606 during the runs, every one a fabrication by the
  oracle, and the agent re-quoted or dropped all but three before its answer. The fabrication
  that reaches an answer is what G-1 measures, and it is the feedback, not the ledger alone, that
  removed it. There is no arm (b′), ledger without feedback (Q-2), so the split is not measured. (b) also makes a third fewer
  claims than (a), which a rate does not punish.
- **A3-3. Why G-4 fails.** The agent answers with one or two services (mean ranking length: (a)
  1.5, (b) 1.0, (d) 2.2), and BARO with five. Given BARO's ranking, (d) is the best arm at the
  first place, AC@1 (d) − (c) +0.089, [+0.022, +0.156], and (d) − (a) +0.167, [+0.033, +0.289].
  It loses BARO's tail: AC@3 −0.167, AC@5 −0.267, [−0.367, −0.178]. On Train Ticket, where BARO's
  AC@3 is 0.20, (d)'s is 0.03. That the short answer, not the ledger, is the cost is a reading
  after the run, not a gate: an arm whose answer is the agent's choice followed by the rest of
  BARO's ranking would test it, and needs its own pre-registration.
- **A3-4. The ledger and feedback cost accuracy without BARO.** Not gated: AC@3 (b) − (a) −0.100,
  [−0.178, −0.022]; AC@1 −0.044, [−0.111, +0.022]. (b) takes 23 % less time and 34 % fewer input
  tokens a run, and answers sooner (14.3 steps against 18.6).

  | System | (a) AC@1 / @3 | (b) | (c) | (d) |
  |---|---|---|---|---|
  | Online Boutique | 0.33 / 0.33 | 0.30 / 0.30 | 0.53 / 0.90 | 0.63 / 0.73 |
  | Sock Shop | 0.23 / 0.33 | 0.20 / 0.20 | 0.43 / 0.87 | 0.57 / 0.70 |
  | Train Ticket | 0.17 / 0.23 | 0.10 / 0.10 | 0.00 / 0.20 | 0.03 / 0.03 |

- **A3-5. Greedy decoding repeats itself.** The three repeat runs agree on every field but wall
  time, in all 90 runs each: (a) AC@3 0.167 and 5 of 85 claims fabricated, (b) 0.133 and 3 of 75,
  (d) 0.567 and 4 of 62. The scored run agrees with them on 88 of 90; the two that differ are the
  first case of the list, `RE2-OB/checkoutservice_cpu/1`, in (a) and (b), with one step more and
  the same rank and fabrication. At temperature 0 G-5 measures Ollama's run-to-run determinism,
  not sampling: the variance left in G-1 is which cases were drawn, which the bootstrap carries.
  A model sampled above 0 would need G-5 as designed.
- **A3-6. Unused evidence and volume.** Unused: 0.943 in (a) and (b), 0.864 in (d): the agent
  cites one unit in seven to eighteen it reads. Unexplored evidence (§11.2) was not computed by the
  harness, so it is owed. Consulted units per investigation: median 50.5 (a), 38 (b), 20 (d);
  largest 153. A relation per unit is a few hundred records an investigation at most, so OQ-T1
  keeps one relation per unit.
- **A3-7. Cost.** 11 h 12 min of wall time for both parts. The scored agent runs took 5.3 h and
  16.8 M input tokens: (a) 7.6 M, (b) 5.0 M, (d) 4.2 M.
- **A3-8. What this decides.** SMYSL-3 §26's stop condition does not fire: (b) reduces fabricated
  evidence relative to (a), so §11 stands as designed, on this model, with the margin A3-1 gives.
  G-4's failure does not touch §11: it says that an agent handed a ranking should not be scored
  on a shortened answer, and that this agent, alone, ranks below BARO (AC@3 (a) − (c) −0.356,
  [−0.478, −0.233]). M7-P4 (hosted, (a) and (b)) is the second reading of G-1 and runs only on
  approval.

### A4. M7-P3H, the held-out run: a completed answer and a forced answer (2026-11-26, frozen)

M7-P3 left two faults in how an answer is formed, not in §11: (d) answers with about two services
and drops BARO's tail (A3-3), and 27 of 270 agent runs spent the budget without answering and
scored as misses. A4 changes both, states the gates before anything runs, and runs on cases no
earlier phase has seen. It is frozen by the commit that implements it and records this text,
before the run. Drafting it found that M7-P3's repeats measured less than A3-5 says (A4-10).

- **A4-1. Cases: repetition 3.** `fixtures/ge_m7/held-out.txt` is the 90 repetition-3 cases, the
  same 5 services × 6 faults per system as `sample.txt` (all repetition 1). No case of repetition 3
  has been run: the pilot was repetition 2. A completion of M7-P3's own (d) answers was computed
  while A4 was drafted (A4-7), so the sample cannot test it.
- **A4-2. Arm (e), the completed answer.** (e) is (d)'s run, with no run of its own. Its ranking is
  (d)'s answer followed by BARO's ranking, repeats removed, first five kept. The agent is not told,
  so (d) and (e) differ only in scoring. Completion adds no claim and no quote, so (e)'s
  fabrication is (d)'s.
- **A4-3. The forced answer.** When the budget is spent with no answer, the loop makes one more
  call: the message "No tool calls left: answer now, with what you have", and a schema whose only
  branch is `answer`. Its answer is scored like any other, and the run records `forced`. A forced
  step that does not parse, or does not fit the context, is a protocol failure, as now. The note
  on each of the last three calls ("N tool calls left") is unchanged. It applies in (a), (b) and
  (d) alike.
- **A4-4. Frozen otherwise as A2-5.** Prompt, step schema, 25 steps, context, output limit, caps,
  canonical printing, `qwen2.5:14b-instruct`, temperature 0. The repeat set returns, with the
  case order shuffled per run (A4-10): `fixtures/ge_m7/held-out-repeat.txt` is `repeat.txt`'s
  30 service-and-fault pairs at repetition 3, run on (a), (b) and (d) with `--shuffle 1`, `2`
  and `3`. The scored run is `held-out.txt` in its listed order, arms (a) to (e).
- **A4-5. Before the scored run, done.** Tests: the forced step on a scripted agent (its schema is
  `answer`'s alone, its answer is scored, a forced reply that is not an answer is a budget
  failure), completion, and the shuffle. Smoke, unscored, on three M7-P3 sample cases that spent
  the budget in (a), (b) and (d) (`RE2-OB/recommendationservice_mem/1`, `RE2-SS/orders_mem/1`,
  `RE2-TT/ts-train-service_socket/1`): 9 agent runs, no protocol failure, 4 forced answers, each
  parsed and scored, none fabricated. Five of the nine did not reach the budget this time; A4-10
  says why.
- **A4-6. Gates.** Intervals as §6, seed 20261126, paired by case.

  | Gate | Statement | Fails means |
  |---|---|---|
  | **G-7** (G-4 on a completed answer) | AC@3 (e) − max((a), (c)), lower end above −0.05 | The ranking and the ledger cost accuracy even when the agent cannot drop BARO's tail: G-4's failure is not only the short answer |
  | **G-8** (the budget) | Protocol failures of every kind ≤ 2 % of agent runs (at most 5 of 270) | The forced answer does not answer: the loop needs redesign before another scored run |
  | **G-9** (G-1, replicated) | G-1's statement, (b) − (a) < 0 with the upper end below 0, on repetition 3, forced answers included | M7-P3's margin is not replicated. §26's stop condition is reported as undecided on this model, and M7-P4 is the deciding reading, on approval |

  | **G-10** (G-5, with the order shuffled) | On `held-out-repeat.txt`'s three shuffled runs, the range of AC@3 and of the fabrication rate, per arm, is below G-9's measured difference | Which cases ran before a case moves G-1 as much as the arms do: G-9 is reported as undecided whatever its interval, and a larger sample is proposed, on approval |

  Reported, not gated: (d)'s AC@k as frozen; AC@1 (e) − (c); G-1's difference without the forced
  answers, which is comparable with A3; the number of forced answers per arm and their
  fabrication rate; G-2 and G-3, with their thresholds; unused evidence; tokens and time.
- **A4-7. What M7-P3 already says, and why it is not the test.** Completed, M7-P3's (d) answers
  give AC@1 0.411, AC@3 0.656 and AC@5 0.800; AC@3 (e) − (c) is 0.000, [−0.033, +0.033], within
  G-7's margin. Completion keeps (d)'s first place and gains back BARO's tail, but it was computed
  after M7-P3's data was seen, so it is exploratory. G-7 reads it on repetition 3.
- **A4-8. What it decides.** G-7 holds: the answer an agent returns with a derived ranking is
  completed from that ranking, and SMYSL-3 §26 records G-4's failure as the short answer. G-7
  fails: (d)'s cost is reported as the ledger's, against the ranking, and is investigated before
  M7-T. G-9 holds: G-1 has held on two disjoint case sets on this model. G-9 fails: as its row
  says. G-8 decides only the loop.
- **A4-9. Cost.** 270 scored agent runs (90 × (a), (b), (d)) and 270 repeat runs (30 × 3 arms ×
  3 orders): about 11 h local. Repetition 3 needs RCAEval's data on disk until the run is read.
- **A4-10. A run depends on what ran before it.** In the smoke, `RE2-SS/orders_mem/1` (b) took 8
  steps, where M7-P3 spent the budget. M7-P3's binary (`c965120`), run on that case alone, gave
  M7-P3's transcript exactly once, and 8 steps the two times it ran after other requests; the new
  binary gave 2 claims and, once, 3. Both binaries send byte-identical requests (system prompt,
  schema, messages, by `GE_M7_DUMP`). The reply to an identical request at temperature 0 depends
  on the model server's state from earlier requests, most likely its reuse of a cached prompt
  prefix, which evaluates the prompt in different batches. M7-P3's three repeats replayed the
  same requests in the same order from the same start, so they agreed, and the one case that
  differed was the first of the list, the one whose predecessor differed. A3-5's reading is
  wrong: the variance G-5 was meant to measure exists, and M7-P3 did not measure it. M7-P3's
  G-1 interval stands as computed, over case draws only; G-10 measures the rest.

### A5. M7-P3H, the held-out run (2026-11-27)

M7-P3H ran at `5a8696c` as A4 froze it: `held-out.txt` (repetition 3) on arms (a) to (e) in listed
order, then `held-out-repeat.txt` on (a), (b) and (d) with `--shuffle 1`, `2` and `3`, on
`qwen2.5:14b-instruct`, in 10 h 47 min. Every case and arm is in
`fixtures/ge_m7/scores-m7p3h.tsv` (720 rows). Intervals as §6, seed 20261126, paired by case.

| Arm | AC@1 | AC@3 | AC@5 | Claims | Fabricated (tolerant) | TQ flags (real) | Unused | Protocol failures | Forced | Steps | Input tokens / run | s / run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| (a) | 0.300 | 0.311 | 0.311 | 264 | 13 (4.9 %) | — | 0.949 | 1 | 12 | 18.5 | 84,982 | 85.4 |
| (b) | 0.211 | 0.233 | 0.244 | 192 | 2 (1.0 %) | 20 (19) | 0.936 | 0 | 5 | 13.5 | 48,409 | 61.1 |
| (c) | 0.444 | 0.800 | 0.922 | — | — | — | — | 0 | — | — | — | 0 |
| (d) | 0.533 | 0.667 | 0.678 | 235 | 3 (1.3 %) | 10 (10) | 0.894 | 1 | 5 | 12.0 | 41,200 | 54.8 |
| (e) | 0.533 | 0.822 | 0.922 | as (d) | as (d) | as (d) | as (d) | as (d) | as (d) | — | — | — |

The strict rate differs from the tolerant one only in (a): 14 of 264 claims (5.3 %) are not TQ's
spelling, one of them a correct rounding.

| Gate | Measured | Read |
|---|---|---|
| **G-7** | AC@3 (e) − max((a), (c)) = (e) − (c): +0.022, [0.000, +0.056] | **Holds** |
| **G-8** | 2 of 270 agent runs (0.7 %), both `parse` before the budget | **Holds** |
| **G-9** | (b) − (a): −0.039, [−0.107, +0.007] | **Fails**: the upper end is above 0 |
| **G-10** | Range over three orders: 0 for AC@3 and the fabrication rate, every arm | **Holds** |

Reported with the gates: G-2 in (b) 19 of 20 (0.95, one W606 on a correct rounding), in (d) 10 of
10; G-3 1.00 in both. G-1's difference without the forced answers: −0.047, [−0.126, +0.006].
(d) − (a), not gated: −0.037, [−0.105, +0.009].

- **A5-1. G-1 is not replicated, and §26's stop condition is undecided on this model.** As G-9's
  row says. The point estimate is M7-P3's, (b) 1.0 % against (a) 4.9 % here, 1.5 % against 4.8 %
  there; the interval is wider because (a)'s 13 fabrications fall in five cases, where M7-P3's 14
  fell in nine. (b)'s two are in two cases. M7-P4 is the deciding reading, on approval.
- **A5-2. Both runs together, after the fact.** Over M7-P3's and M7-P3H's 180 cases, paired by case
  as §6: (a) 27 of 557 claims, (b) 5 of 391; (b) − (a) −0.036, [−0.073, −0.006]. The upper end is
  below 0. This pooling was not pre-registered, so it does not decide G-1; it says the difference
  has the same sign and size in two disjoint samples, and that 90 cases are too few to show it
  each time at this model's fabrication rate.
- **A5-3. G-4's failure was the short answer.** Completed from BARO's ranking, (d)'s answer keeps
  its first place, AC@1 (e) − (c) +0.089, [+0.022, +0.156], and loses nothing below it: AC@3
  +0.022, AC@5 0.000. On Train Ticket, where BARO alone is weakest, (e)'s AC@3 is 0.57 against
  BARO's 0.50. (d) uncompleted: AC@3 (d) − (c) −0.133, [−0.222, −0.056], as in M7-P3.

  | System | (a) AC@1 / @3 | (b) | (c) | (d) | (e) |
  |---|---|---|---|---|---|
  | Online Boutique | 0.30 / 0.30 | 0.23 / 0.30 | 0.73 / 0.97 | 0.80 / 0.90 | 0.80 / 0.97 |
  | Sock Shop | 0.47 / 0.47 | 0.33 / 0.33 | 0.57 / 0.93 | 0.60 / 0.73 | 0.60 / 0.93 |
  | Train Ticket | 0.13 / 0.17 | 0.07 / 0.07 | 0.03 / 0.50 | 0.20 / 0.37 | 0.20 / 0.57 |

- **A5-4. The forced answer.** 22 runs reached it (12 in (a), 5 in (b), 5 in (d)); every one parsed,
  none fabricated (64 claims), and 10 have the root cause in their first three. The two protocol
  failures are replies that did not parse, at steps 19 and 20, before the budget.
- **A5-5. The ledger's cost without BARO, again.** AC@1 (b) − (a) −0.089, [−0.167, −0.022]; AC@3
  −0.078, [−0.156, 0.000]. (b) uses 43 % fewer input tokens and 28 % less time a run. Consulted
  units per investigation: median 60 (a), 38 (b), 20 (d), as A3-6.
- **A5-6. A4-10 corrected: case order does not move a run.** The three shuffled orders agree on
  every field but wall time in all 90 runs, and with the scored run in 88. The two that differ are
  the scored run's first case, `RE2-OB/checkoutservice_cpu/3`, in (a) and (b), as M7-P3's two
  were its first case. A4-10's reading, a cached prompt prefix left by whichever request ran
  before, predicts that a shuffle moves runs, and it moved none. What is observed: the first
  case of a session can differ from a rerun of it, and in the smoke, back-to-back single-case runs
  of `RE2-SS/orders_mem/1` (b) gave 25 steps once and 8 steps six times, with either binary. The cause is not
  identified. G-10 bounds what it does to these gates: none within a session.
- **A5-7. Cost.** 270 scored agent runs in 5.0 h and 15.7 M input tokens ((a) 7.6 M, (b) 4.4 M, (d)
  3.7 M); the repeats about 5.6 h.
- **A5-8. What this decides.** §11's G-1 reading on the local model is **undecided**: the same
  difference twice, significant once. SMYSL-3 §26 says so, in place of A3-8's "§11 stands". G-7
  holds: an agent's answer given with a derived ranking is completed from that ranking, which is
  how (d) is read from here on. The loop keeps the forced answer (G-8). M7-P4, (a) and (b) on a
  hosted model, decides G-1, at about 11 M input tokens, on approval.

### A6. M7-P3R, repetition 2 and G-1 pooled; M7-P4 on Claude Haiku 5.5 (2026-11-27, frozen)

A5 left G-1 undecided on the local model: the same difference twice, its interval below 0 once.
A6 states the two readings that remain before either runs. M7-P3R runs the last RE2 cases no
scored phase has seen, locally, and reads G-1 over all three repetitions. M7-P4 runs (a) and (b)
on a hosted model. It is frozen by the commit that records this text. M7-P3R runs at that
commit, before any code for M7-P4 lands.

- **A6-1. A5-8 corrected: the hosted run does not decide §11.** §6 puts the decision on the local
  model (D-T13) and reports the hosted G-1 and G-2 apart. A5-8's "M7-P4 decides G-1" contradicts
  §6, and §6 stands. The local decision is G-11's. M7-P4 tells whether a second, unrelated model
  shows the same difference.

**M7-P3R, local.**

- **A6-2. Cases: repetition 2, without the pilot.** `fixtures/ge_m7/rep2.txt` is the 90
  repetition-2 cases, `sample --rep 2`, without `pilot.txt`'s six, which were seen while the
  prompt was frozen (A2). That leaves 84 cases, 28 per system. No other phase has run them.
- **A6-3. Frozen as A4.** The harness is M7-P3H's: prompt, step schema, 25 steps, the forced
  answer, context, output limit, caps, canonical printing, `qwen2.5:14b-instruct`, temperature 0.
  The arms are (a) to (e), in listed order. There is no repeat set: G-10 held, and no order moved a
  run (A5-6). The run's first case may differ from a rerun of it (A5-6), as in both earlier runs.
- **A6-4. Gates.** Intervals as §6: paired by case, 10,000 case-resampled draws, seed 20261126.
  A rate is the ratio of sums over a draw's cases.

  | Gate | Statement | Fails means |
  |---|---|---|
  | **G-11** (G-1, pooled) | Over 264 cases, (b) − (a) tolerant fabrication rate, upper end below 0. The 264 are M7-P3's 90 (repetition 1, as recorded, with no forced answer), M7-P3H's 90 (repetition 3) and M7-P3R's 84 (repetition 2), with forced answers included. A case is drawn with both of its arms. **And** on M7-P3R's 84 alone, the point estimate of (b) − (a) is below 0 | Either part failing: §11 stays undecided on this model, and RE2 has no unseen cases left. §26's stop condition neither fires nor passes. What follows (another local model, or M7-T's cases) needs its own pre-registration |
  | **G-12** (G-8 again) | Protocol failures of every kind ≤ 2 % of agent runs (at most 5 of 252) | As G-8 |

  Reported, not gated: G-1 on the 84 alone, with its interval; G-11 without forced answers, which
  removes them from repetitions 2 and 3; (d) − (a) pooled; G-7 on the 84 ((e) against (a) and
  (c)); G-2 and G-3; forced answers per arm; AC@k per system; unused evidence; tokens and time.
- **A6-5. What G-11 is, and what it is not.** Pooling was chosen after A5-2 saw 180 of the 264
  cases pool to −0.036, [−0.073, −0.006]. G-11 is therefore not a third independent test. 180 of
  its cases are already read, and their pooled interval already excludes 0. The test is in the
  84 new cases. They can pull the upper end above 0 if (b) is no better than (a) on them. G-11's
  second clause also fails if their difference has the wrong sign, however the pool reads. G-11
  holding says: on this model, over every RE2 case not used to freeze the prompt, the ledger
  with feedback lets fewer fabricated claims reach an answer, and the one new sample agrees in
  sign. It does not make M7-P3H's G-9 a pass. A5's pooled computation is the one G-11 uses: rerun
  on the two TSVs, it gives −0.0357, [−0.0732, −0.0061].
- **A6-6. What it decides.** G-11 holds: SMYSL-3 §26 records §11 as standing on the local model,
  on the pooled reading, with G-9's failure beside it. G-11 fails: as its row says. G-12 decides
  only the loop. M7-P3R's scores go to `fixtures/ge_m7/scores-m7p3r.tsv`, in M7-P3H's format.
- **A6-7. Cost.** 252 agent runs (84 × (a), (b), (d)), about 4.7 h local at M7-P3H's rates; no
  spend. RCAEval's data stays on disk until M7-P3R and M7-P4 are read.

**M7-P4, hosted.**

- **A6-8. Model and decoding.** `claude-haiku-5-5`, on the Claude API. Thinking is off
  (`thinking: {"type": "disabled"}`, effort `medium`), as with the local model. That keeps the
  arms' only difference in the ledger and feedback, and the transcript in the harness's own
  messages. Temperature cannot be set: Haiku 5.5 rejects non-default sampling parameters, so it
  samples at 1. Runs therefore vary, and G-5 is needed as designed (A3-5). The step schema is
  sent as structured output (`output_config.format`) in place of Ollama's `format`. The prompt,
  the forced answer, 25 steps, caps, canonical printing and the context limit (32,768 input tokens
  by the API's count, below the 100 K tokens where the price changes) are A4's.
- **A6-9. Cases and arms.** `sample.txt` (repetition 1, 90 cases), as §9 planned, on (a) and (b),
  three passes. Repetition 1 is the sample the local G-1 was first read on. The hosted reading is
  comparable with A3, and RE2's held-out repetitions stay free of a second model's use.
- **A6-10. What is built, before the pilot.** A Claude API provider in `examples/ge_m7`, behind
  its own feature. It sends raw HTTP, since Rust has no official SDK. It covers structured output,
  the thinking setting, token usage from the response, a retry on rate limits and overload that
  never counts as a step, and `--max-cost USD`, which stops the run when the running cost from
  usage passes it. The key comes from the environment and is never logged. The tests use the
  scripted agent. Nothing in the local path changes, so M7-P3R's results stay reproducible at
  their commit.
- **A6-11. Pilot, then freeze.** `pilot.txt`'s six cases on (a) and (b), one pass: 12 runs. Its
  exit: no protocol failure, every structured reply parses, and each request's input tokens are
  under the context limit. If the schema or a cap must change for this model, A7 records the
  change and freezes it before the scored passes.
- **A6-12. Gates, reported apart (§6).** Same intervals. A case's claims and fabrications are
  summed over its three passes, and a draw keeps all three passes of a drawn case.

  | Gate | Statement | Fails means |
  |---|---|---|
  | **H-1** (G-1 on Haiku 5.5) | (b) − (a), upper end below 0 | The difference is not shown on a second model. §11's local reading is unchanged, and its generality is not claimed |
  | **H-2** (G-2) | TQ precision ≥ 0.9 in (b) | As G-2, on this model |
  | **H-3** (G-5, sampled) | Over the three passes, the range of AC@3 and of the fabrication rate, per arm, is below H-1's measured difference | H-1 is reported as undecided whatever its interval |
  | **H-4** (G-8) | Protocol failures ≤ 2 % of agent runs (at most 10 of 540) | The provider path or schema needs rework before any further hosted reading |

  Also reported: (a)'s fabrication rate (A2-4's floor applies: if it is 0, H-1 is not testable),
  G-3, forced answers, AC@k, tokens, and the bill.
- **A6-13. Cost.** M7-P3's (a) and (b) on the sample used 12.6 M input and 0.30 M output tokens.
  At Haiku 5.5's rates ($0.10 and $0.50 per million), that is about $1.40 a pass, and up to about
  $1.80 if Haiku's tokenizer counts 30 % more. Three passes come to about $4–6 before caching, and
  the pilot to about $0.10. The scored run's `--max-cost` is $10. Nothing is sent before the
  pilot's spend is approved, and the scored passes need their own approval after the pilot. The
  data sent is RCAEval's, a public benchmark, with services renamed (§5.2).

### A7. M7-P4's pilot, and the freeze for its scored passes (2026-11-27, frozen)

A6-10's provider is built, and A6-11's pilot has run. A7 records what the pilot changed and
freezes the scored passes. The commit that records this text is the one they run at. M7-P3R is
still running at A6's commit, from a copied binary, and nothing here touches the local path.

- **A7-1. The provider.** `examples/ge_m7/claude.rs`, behind the `remote` feature, is selected
  with `--provider claude`. It posts to the Messages API at API version `2026-10-21` by running
  `curl`, not through an HTTP library. A dev-dependency would change the dependency transcripts
  the manual prints (ch. 25–27). The key goes to curl in its configuration on stdin, so it never
  appears in an argument, a file or a log. The request body is written to the run's `http/`
  directory.
  - **Retries.** A transport failure, 429, 5xx or 529 is retried up to 8 times, with backoff and
    `retry-after`. A retry is not a step. Any other status, a refusal, or a reply from a model
    other than the one asked for is a protocol failure.
  - **Caching.** The system prompt and the conversation are marked for prompt caching.
  - **Billing.** Each request's usage is priced at Haiku 5.5's card: $0.10 / $0.50 per million,
    with cache writes at 1.25× input and cache reads at 0.1×; a prompt above 100 K tokens is
    priced at the higher card. The price is logged to `requests.jsonl`. A request sent when the
    spend has reached `--max-cost` stops the run, with exit 3.
- **A7-2. The schema is sent in the loop's order.** Pilot run 1 forced an answer in 11 of 12
  runs, because the model repeated `services` while its thoughts named other tools.
  - **Cause.** The body was built as a `serde_json::Value`, which sorts keys. Only the `services`
    branch still began with `thought`. Structured output's grammar follows the order of the
    properties, so in every other branch the model chose a tool before reasoning. M7-P1 had the
    same failure on Ollama.
  - **Proof.** A replay of one step with the schema in the loop's order chose `metrics` 5 times
    out of 5.
  - **Fix.** The schema is now spliced into the body verbatim. The Claude API requires
    `additionalProperties: false` on every object, so it is added to the text, not to a parsed
    value. These two changes are the only schema changes for this model, and tests hold both.
  - **Run 1 is discarded.** Its spend is counted in A7-4.
- **A7-3. The context limit is the harness's count.** A6-8 put the 32,768-token limit "by the
  API's count". The check runs before a request is sent, so it can only use the harness's own
  count, as on the local model (A4). The API's count is logged per request, and the largest is
  reported. In the pilot it was 14,266, under half the limit.
- **A7-4. Pilot run 2 meets A6-11's exit.** There were 12 runs and 184 requests. No run had a
  protocol failure or a forced answer, every reply parsed, and the largest prompt was 14,266
  tokens. Six cases measure nothing, so the table checks only that the loop works.

  | Arm | AC@1 | AC@3 | Claims | Fabricated (tol.) | Steps / run | API input tokens / run |
  |---|---|---|---|---|---|---|
  | (a) | 0.167 | 0.333 | 31 | 1 (0.032) | 17.3 | 119,789 |
  | (b) | 0.500 | 0.500 | 31 | 0 | 13.3 | 79,378 |

  - **Caching.** Of 1.19 M input tokens, 92 % were read from the cache. Run 2 cost $0.041.
  - **Total spend so far.** Both pilot runs, a step dump and the replay of A7-2 came to about
    $0.08.
- **A7-5. Frozen for the scored passes.** These items are A6's, at this commit:
  - the provider, the prompt, the step schema in its spelled order, 25 steps, the forced answer,
    caps and canonical printing;
  - `claude-haiku-5-5`, thinking off, effort `medium`;
  - `sample.txt`, (a) then (b), in listed order.

  How the passes run:
  - **Passes.** There are three passes, run one after another. Each pass is its own invocation
    of the same binary, with its own output directory.
  - **Cost cap.** Each pass's `--max-cost` is $10 less the spend of the passes before it.
  - **Scores.** They go to `fixtures/ge_m7/scores-m7p4.tsv`, in M7-P3H's format, with a `pass`
    column.
  - **If the cap is hit.** M7-P4 is unread, and a new amendment is needed before anything more
    is sent.
  - **If H-4 fails.** The passes stop at the pass that fails it.
  - **Gates.** They are A6-12's, as stated.
- **A7-6. Cost, re-estimated.** At the pilot's rate of $0.0034 per run, one pass of 180 runs is
  about $0.60, and the three passes about $1.85. That is a third of A6-13's estimate, since that
  estimate assumed no caching. A6-13's approval rule stands: the scored passes need their own
  approval.

### A8. M7-P3R, repetition 2: G-1 pooled holds (2026-11-27)

M7-P3R ran at `5f915f6`, as A6 froze it. The run was `rep2.txt` (84 cases) on arms (a) to (e), in
listed order, on `qwen2.5:14b-instruct`. It took 4 h 48 min, from 15:08 to 19:56.
`fixtures/ge_m7/scores-m7p3r.tsv` has every case and arm, 420 rows. Intervals are as A6-4.

| Arm | AC@1 | AC@3 | AC@5 | Claims | Fabricated (tolerant) | TQ flags (real) | Unused | Protocol failures | Forced | Steps | Input tokens / run | s / run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| (a) | 0.214 | 0.262 | 0.262 | 250 | 6 (2.4 %) | — | 0.949 | 2 | 9 | 18.4 | 85,334 | 86.7 |
| (b) | 0.179 | 0.190 | 0.190 | 174 | 2 (1.1 %) | 9 (9) | 0.948 | 1 | 0 | 12.0 | 40,274 | 54.8 |
| (c) | 0.393 | 0.714 | 0.869 | — | — | — | — | 0 | — | — | — | 0 |
| (d) | 0.464 | 0.560 | 0.583 | 242 | 2 (0.8 %) | 7 (7) | 0.867 | 1 | 3 | 12.0 | 42,376 | 58.3 |
| (e) | 0.464 | 0.690 | 0.869 | as (d) | as (d) | as (d) | as (d) | as (d) | as (d) | — | — | — |

The strict and tolerant rates agree in every arm.

| Gate | Measured | Read |
|---|---|---|
| **G-11** | Pooled over 264 cases: (b) − (a) −0.0285, [−0.0549, −0.0078]. On the 84 alone: −0.0125 | **Holds**: the upper end is below 0, and the new sample's sign agrees |
| **G-12** | 4 of 252 agent runs (1.6 %), all `parse` | **Holds** |

Reported with the gates:

- **G-1 on the 84 alone.** −0.0125, [−0.0286, +0.0005]. Like M7-P3H's, its interval reaches 0.
- **G-11 without forced answers.** Pooled −0.0325, [−0.0614, −0.0102]; on the 84 alone −0.0165,
  [−0.0360, −0.0014].
- **(d) − (a), pooled.** −0.0262, [−0.0542, −0.0025]; on the 84 alone −0.0157, [−0.0423,
  +0.0081].
- **G-2 and G-3.** In (b), 9 of 9 `SMY-W606` flags were real (precision 1.00), and recall was 0.90:
  one fabricated quote went unflagged. In (d), 7 of 7 were real, with recall 1.00.

- **A8-1. §11 stands on the local model, on the pooled reading.** This is what A6-6 provides for.

  | Repetition | Phase | (a) fabricated | (b) fabricated | (b) − (a) |
  |---|---|---|---|---|
  | 1 | M7-P3 | 14 of 293 | 3 of 199 | −0.033 |
  | 2 | M7-P3R | 6 of 250 | 2 of 174 | −0.013 |
  | 3 | M7-P3H | 13 of 264 | 2 of 192 | −0.039 |
  | pooled | | 33 of 807 (4.1 %) | 7 of 565 (1.2 %) | −0.029 |

  - **All three agree in sign.** Each repetition's (b) fabricates less than its (a). Only the
    first one's interval excludes 0 on its own.
  - **Why the 84 are weaker.** (a)'s fabrication rate here is half that of the other two
    repetitions: 6 fabrications, in 5 cases. So the 84 give the smallest difference.
  - **What G-11 is not (A6-5).** It is not a third independent test, and it does not turn G-9 into
    a pass. 180 of its 264 cases had been read before the pooling was chosen.
  - **What holds.** Over every RE2 case not used to freeze the prompt, on this model, the ledger
    with feedback lets fewer fabricated claims reach an answer. §26's stop condition does not fire.
- **A8-2. The (a)–(e) comparison, unchanged except at AC@3.**
  - **BARO's ranking is still the lead.** (d) leads at AC@1: (e) − (c) is +0.071, [+0.024,
    +0.131], and (d) − (a) is +0.250, [+0.119, +0.381].
  - **G-7 is not met on this sample (not gated).** (e)'s AC@3 is two cases below BARO's: (e) −
    (c) is −0.024, [−0.060, 0.000]. In M7-P3H, (e) was above BARO, +0.022.
  - **Uncompleted (d) loses at AC@3,** as before: (d) − (c) is −0.155, [−0.238, −0.083].
  - **The ledger without BARO.** It costs the agent accuracy again: AC@1 (b) − (a) is −0.036,
    [−0.119, +0.036], and AC@3 is −0.071, [−0.155, 0.000]. (b) uses 53 % fewer input tokens than
    (a), and 37 % less time per run.
  - **Consulted units per investigation.** The medians are 63 in (a), 37 in (b) and 18 in (d).

  | System | (a) AC@1 / @3 | (b) | (c) | (d) | (e) |
  |---|---|---|---|---|---|
  | Online Boutique | 0.18 / 0.21 | 0.14 / 0.18 | 0.64 / 0.93 | 0.71 / 0.75 | 0.71 / 0.89 |
  | Sock Shop | 0.36 / 0.46 | 0.32 / 0.32 | 0.54 / 0.86 | 0.61 / 0.71 | 0.61 / 0.82 |
  | Train Ticket | 0.11 / 0.11 | 0.07 / 0.07 | 0.00 / 0.36 | 0.07 / 0.21 | 0.07 / 0.36 |

- **A8-3. The forced answer and the protocol failures.**
  - **Forced answers.** 12 runs reached one: 9 in (a) and 3 in (d). Every one parsed, and none
    fabricated, over 39 claims. None has the root cause in its first three.
  - **Protocol failures.** The 4 are replies that did not parse. They came at steps 21 and 16 in
    (a) and step 8 in (b), all before the budget, and at the forced step in (d).
- **A8-4. Cost.** The 252 scored agent runs took 4.7 h and 14.2 M input tokens: (a) 7.2 M, (b)
  3.4 M and (d) 3.6 M. Nothing was spent.
- **A8-5. What this decides.** SMYSL-3 §26 records §11 as standing on the local model, on the
  pooled reading, with G-9's failure beside it. This replaces A5-8's "undecided". RE2 has no unseen
  cases left. M7-P4 is reported apart (A6-1). It tells whether a second model shows the same
  difference, not whether §11 stands.

### A9. M7-P4, the hosted run on Claude Haiku 5.5 (2026-11-28)

M7-P4 ran at `117567e`, as A7-5 froze it. The harness has not changed since A7's commit,
`1089da0`. There were three passes, each running `sample.txt` (repetition 1, 90 cases) on (a)
then (b), on `claude-haiku-5-5`, with thinking off and effort `medium`.

- **Duration.** The passes took 5 h 27 min, from 2026-11-27 23:35 to 2026-11-28 05:02 (MST).
- **Requests.** There were 8,554 requests. Every one returned a reply that parsed as the API's
  response, none was refused, and the cap was never reached.
- **Scores.** Every case and arm of every pass is in `fixtures/ge_m7/scores-m7p4.tsv`: 540 rows,
  with a `pass` column.
- **Intervals.** As A6-12: paired by case, a case's three passes summed, seed 20261126.

The results are reported apart from §11's decision (A6-1, §6).

| Arm | AC@1 | AC@3 | AC@5 | Claims | Fabricated (tolerant) | TQ flags (real) | Unused | Protocol failures | Forced | Steps | Input tokens / run | s / run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| (a) | 0.430 | 0.481 | 0.485 | 1,299 | 45 (3.5 %) | — | 0.957 | 3 | 0 | 16.1 | 107,039 | 35.3 |
| (b) | 0.456 | 0.515 | 0.515 | 1,185 | 25 (2.1 %) | 21 (20) | 0.954 | 2 | 0 | 15.6 | 101,421 | 34.6 |

AC@k is over all 270 runs of an arm. The strict and tolerant rates agree in both arms.

| Gate | Measured | Read |
|---|---|---|
| **H-1** (G-1) | (b) − (a): −0.0135, [−0.0287, +0.0005] | **Fails**: the upper end is above 0 |
| **H-2** (G-2) | TQ precision in (b): 20 of 21 (0.952) | **Holds** |
| **H-3** (G-5, sampled) | Range over the passes: AC@3 (a) 0.078, (b) 0.044; fabrication rate (a) 0.0115, (b) 0.0097. Each must be below \|H-1\| = 0.0135 | **Fails**, on AC@3 in both arms. The fabrication ranges are below it |
| **H-4** (G-8) | 5 of 540 agent runs (0.9 %), all `parse` | **Holds** |

Reported with the gates:

- **(a)'s fabrication rate.** 3.5 %, in 27 of the 90 cases. A2-4's floor does not apply.
- **G-3.** TQ recall in (b) is 1.00: every fabricated claim that was a quote, 20 of them, was
  flagged.
- **Without forced answers.** H-1 is unchanged, since no run was forced.
- **AC@k, (b) − (a).** AC@1 +0.026, [−0.041, +0.089]; AC@3 +0.033, [−0.030, +0.093].
- **Per pass.**

  | Pass | (a) AC@3 | (b) AC@3 | (a) fabricated | (b) fabricated | (b) − (a) | $ |
  |---|---|---|---|---|---|---|
  | 1 | 0.522 | 0.533 | 14 of 454 | 8 of 393 | −0.0105 | 0.623 |
  | 2 | 0.478 | 0.489 | 17 of 402 | 10 of 377 | −0.0158 | 0.624 |
  | 3 | 0.444 | 0.522 | 14 of 443 | 7 of 415 | −0.0147 | 0.610 |

- **A9-1. The difference is not shown on this model, and the run could not have shown it.**
  - **H-1 fails.** The interval's upper end is +0.0005, as H-1's row says. §11's local reading
    stands, and its generality to another model is not claimed.
  - **H-3 fails too.** That makes H-1 undecided whatever its interval.
  - **Why H-3 fails.** Sampled at 1, Haiku's answers move between passes: a case keeps its AC@3
    outcome across all three passes in only 56 (a) and 57 (b) of the 90. The fabrication rate
    moves less than the difference, by 0.0115 and 0.0097.
  - **What is observed.** In every pass, (b) fabricates less than (a), by 1.1 to 1.6 points.
    Pooled, it is 2.1 % against 3.5 %.
  - **Where (a)'s fabrications are.** They fall in 27 cases, but they are uneven: one case,
    Sock Shop's `orders_socket`, has 7 of the 45.
  - **The 84 local cases read almost the same.** M7-P3R on qwen gave −0.0125, [−0.0286,
    +0.0005]. On two unrelated models, a difference of this size has an interval that just
    reaches 0 at 84 to 90 cases.
- **A9-2. Haiku against the local model, on the same 90 cases.** M7-P3's numbers on repetition 1,
  on qwen2.5:14b-instruct, beside this run's:

  | | AC@1 (a) / (b) | AC@3 (a) / (b) | Fabricated (a) / (b) | Steps (a) / (b) | Forced (a) / (b) |
  |---|---|---|---|---|---|
  | qwen2.5:14b (M7-P3) | 0.244 / 0.200 | 0.300 / 0.200 | 4.8 % / 1.5 % | 18.6 / 14.3 | — (no forced answer then) |
  | Haiku 5.5 (M7-P4, 3 passes) | 0.430 / 0.456 | 0.481 / 0.515 | 3.5 % / 2.1 % | 16.1 / 15.6 | 0 / 0 |

  - **Accuracy.** Haiku finds the root cause about twice as often as qwen, in both arms. On
    Haiku, the ledger costs no accuracy: (b) is ahead at AC@1 and AC@3, within the intervals.
    On qwen, it cost accuracy (A5-5, A8-2).
  - **Against BARO.** Haiku is still below BARO alone, which has AC@3 0.656 on these cases
    (AC@1 0.322). Haiku is above BARO at AC@1.
  - **Train Ticket.** It is the weak system again, at AC@3 0.27 in both arms, against 0.53–0.64
    on the other two.
  - **Cost of the ledger.** (b) uses about as many steps and tokens as (a) on Haiku, 5 % fewer
    input tokens. On qwen, (b) used about 35 % fewer, in fewer steps.
- **A9-3. TQ on this model.**
  - **Flags.** (b) wrote 1,005 quotes. TQ raised 21 `SMY-W606`, and 20 of them were real
    fabrications by the oracle.
  - **The false flag.** It is on a hypothesis's `q[0]` quote that the tolerant match accepts, in
    `RE2-OB/recommendationservice_cpu/1`, pass 3. It is the kind of spelling A5 saw once on qwen.
  - **Missed fabrications.** No fabricated quote went unflagged.
  - **Where (b)'s fabrications are.** Of its 25, 20 are quotes, which TQ flagged. The other 5
    are not quotes, so TQ cannot see them.
- **A9-4. Protocol failures and forced answers.**
  - **Protocol failures.** There were 5 in 540 runs: 3 in (a), at steps 11, 13 and 20, and 2 in
    (b), at steps 10 and 23. All are replies that did not parse as a step, despite structured
    output, and all came before the budget.
  - **Forced answers.** No run reached the forced answer.
  - **Argument errors.** There were 59 in (a) and 45 in (b), over 270 runs each.
- **A9-5. Cost.** The three passes cost $1.857, against A7-6's estimate of $1.85 and the $10 cap.
  - **Tokens.** 56.3 M input tokens, 91.8 % of them read from the cache, and 1.53 M output tokens.
  - **Largest prompt.** 19,433 API tokens, against the 32,768 limit (A7-3).
  - **Total.** Including the pilot, M7-P4 spent about $1.93.
- **A9-6. What this decides.**
  - **§11.** H-1 to H-4 are reported apart (§6), and §11 stays as A8 records it.
  - **SMYSL-3 §26.** GE-M7's row gains the hosted reading: same sign, undecided, and no accuracy
    cost.
  - **What remains.** M7-P5 (M7-T, Train-Ticket) is the remaining phase, gated on its own
    approval. A tighter hosted reading would need more cases than this sample, and RE2 has no
    unseen cases left for it.
  - **RCAEval's data.** No open phase needs it any more, and it is deleted on approval.

### A10. M7-P5, the testbed stage: pre-registration (2026-11-28, frozen)

M7-R is read. §11 stands on the local model (A8), and a hosted model shows the same sign (A9).
What RCAEval could not test is the question D-T12 chose Train-Ticket for: whether change units
help an agent when a change is the cause (§1, §7). A10 makes §7's plan exact.

It splits M7-P5 into three steps, each gated on its own approval:

- **M7-P5a.** Deploy Train-Ticket once and measure it.
- **M7-P5b.** A pilot, after which A11 freezes the scored run.
- **M7-P5c.** The scored run.

M7-R's path does not change, so its results stay reproducible at their commits. Nothing in the
published API changes (§8).

**What is built (before M7-P5a ends).**

- **A10-1. Captured live, scored as replay.** Each case is recorded once from the running
  deployment, into a case directory in RE2's layout.
  - **What a case directory holds:** `inject_time.txt`, `simple_metrics.csv`, `logs.csv` and
    `traces.csv`, plus `k8s/`: the namespace's objects, snapshotted every 30 s.
  - **What the agent runs on:** that directory, with M7-R's harness. This keeps the loop, the
    oracle and the scoring that M7-R measured, so a run can be repeated without the cluster.
  - **What stays out of the agent's reach:** the script's own log of the case is the oracle's
    label (`case.json`: the changes made, which one is causal, and the fault).
  - **Where the tooling lives:** in `examples/ge_m7/testbed/`, as scripts and manifests. The
    harness gains a loader for `k8s/`.
- **A10-2. The change path.**
  - **From snapshots to change units.** Snapshots become `x.tel/change` units through
    `smysl_tel::snapshot` and `diff` under `k8s/1`, as SMYSL-3 §8 defines them, with its noise
    filters. No `Secret` data is read.
  - **The new tool.** A seventh tool, `changes(from, to)`, lists the change units in a window:
    object, pointer, op, from and to, with an id for each. It is consulted like every other
    tool. In (a) it returns the same text, without a ledger.
  - **Anonymisation.** Object names, labels, environment values and image names are anonymised
    as §5.2 does service names.
- **A10-3. The answer gains one field.** The answer gets `"change": "<id>" | null`, in every arm:
  the change the agent holds responsible, if any. In (b), a hypothesis can also cite the change
  unit in its grounds through `explains`. That is reported, and the gate reads the answer
  field, so that both arms are scored the same way (§2).
- **A10-4. Leakage, extended.** Beyond §5.2's check:
  - no tool result names a fault type, the fault-injection tool, or its namespace;
  - Chaos Mesh's objects are never snapshotted;
  - the causal change is evidence, not a label: it names its object, as any change does.

**M7-P5a, the deployment, measured.** It has no scored run.

- **A10-5. Where.** First, locally: `kind` on this machine (24 GB, 18 cores), with Train-Ticket's
  JVM heaps capped.
  - **The release.** Train-Ticket's last tagged release and its Helm chart.
  - **The rest of the stack.** Prometheus with cAdvisor for metrics, Train-Ticket's built-in
    tracing to Jaeger, container logs, a load generator running its standard user flows, and
    Chaos Mesh.
  - **Downloads.** Everything is downloaded, on approval: the images, of a size to be measured.
  - **If it does not fit,** M7-P5a reports the measured size and a priced cloud cluster, and stops
    for a decision. Nothing is spent without approval.
- **A10-6. Exit.**
  1. Every pod is Ready, and the load runs for one hour with at least 2 GB of memory to spare.
  2. Every fault type in A10-7 is injected once, on a trial case that is not scored, and each is
     visible at its root service in the captured metrics or traces. A type that is not visible
     is dropped from the set.
  3. The leakage check passes on the trial cases.
  4. These are measured and stated: capture time and size per case, and the services the load
     reaches (the pool for root causes, A10-8).

**The cases.**

- **A10-7. Two kinds of case, each with changes.** Every case has 3 to 5 scripted changes in the
  30 minutes before the fault, on different services. An agent that always names the latest
  change must lose.

  | Kind | Count | Fault | The changes |
  |---|---|---|---|
  | **C** (change-caused) | 60: 5 types × 12 | The fault *is* one of the changes: CPU limit cut to 100m; memory limit below the working set; a downstream URL or port set wrong; a readiness probe path broken; replicas of a service set to 0 | One causal, the rest benign |
  | **D** (distractor) | 30: 3 types × 10 | Chaos Mesh, as RE2's types: CPU stress, network delay, packet loss | All benign |

  The benign changes are one of four kinds, on a service other than the root:
  - replicas 1 → 2;
  - an unused environment variable added;
  - a resource *request* raised;
  - an image pull policy changed.

  Each of these is a `config` or `membership` leaf under `k8s/1`, so it is a change unit.
- **A10-8. How cases are drawn.**
  - **Root services.** Drawn from the services the load reaches (A10-6), round-robin by type, and
    seeded with 20261128.
  - **Each case's script.** It is fixed by `fixtures/ge_m7/testbed-cases.txt`, which is
    committed before the pilot and lists the root, fault, changes and times.
  - **Order.** One case at a time, with the deployment reset to its baseline between cases.
- **A10-9. The alert.** As §5.3: "something is wrong from t". For a C case, `t` is the causal
  change's minute, rounded down; for a D case, the injection's minute, rounded down.

**The run.**

- **A10-10. Arms, model and harness.**
  - **Arms.** (a) and (b), the arms G-6 compares. (c), BARO, costs no model time, and is
    reported. (d) and (e) are not run: BARO ranks services, not changes, and G-6 does not read
    them.
  - **Model.** `qwen2.5:14b-instruct` at temperature 0, as A4 (D-T13). No hosted arm is planned.
    A9 showed that a sampled model needs passes this stage cannot afford. One hosted arm would
    need its own amendment.
  - **Harness.** Prompt, 25 steps, the forced answer, caps and context are A4's. The only
    additions are the seventh tool, the answer's `change` field, and the prompt's two
    sentences describing them; these are frozen by A11 after the pilot.

**Gates.** Intervals as §6: paired by case, 10,000 case-resampled draws, seed 20261128.

- **A10-11.**

  | Gate | Statement | Fails means |
  |---|---|---|
  | **G-6** (§7, made exact) | On the 60 C cases, (b) − (a) in the rate at which the answer's `change` is the causal change: the lower end is above 0. It counts only if G-13 holds | Change units in the ledger do not help an agent find a change that caused a fault. D-T12 is closed as tested and not supported. SMYSL-3's change path stands on its own uses (TL-P2), not on GE-M7 |
  | **G-13** (no false blame) | On the 30 D cases, (b) − (a) in the rate at which the answer names any change: the upper end is below +0.10 | (b) blames changes indiscriminately. G-6 is not read as a pass whatever its interval |
  | **G-14** (G-8 again) | Protocol failures ≤ 2 % of agent runs (at most 3 of 180) | As G-8 |

  Reported, not gated:
  - AC@1, AC@3 and AC@5 of the root service, per kind and arm, and (c)'s;
  - (a)'s and (b)'s rates of naming the causal change at all, in the top hypothesis or elsewhere;
  - (b)'s grounds citing the causal change unit;
  - the fabrication rate and G-1's difference on these 90 cases, a fourth sample of §11's
    reading on a new system;
  - TQ's precision and recall;
  - unused evidence, and change units consulted against those in the window;
  - forced answers, tokens and time.
- **A10-12. What a reader should expect.** Both arms have the same `changes` tool. G-6 is
  therefore not "seeing changes against not seeing them". It asks whether recording them as
  units, consulted and citable, with kind 6's feedback, helps the agent pick the causal one. The
  difference could be small. If G-6 fails with (a) already near the ceiling, A12 says so, and
  it is not read as a flaw in §11.

**Cost and approvals.**

- **A10-13. Cost.**
  - **M7-P5a.** Local time, and a download of the images, measured before anything is pulled.
  - **The pilot (M7-P5b).** 6 cases: 4 C and 2 D, captured and run on (a) and (b).
  - **The scored run (M7-P5c).** Capturing 90 cases at about 25 minutes each, for the fault, its
    window and the reset, is about 38 h of cluster time, unattended. The agent runs are 180, about
    4 h at A8's rates.
  - **Spend.** Nothing, if `kind` holds Train-Ticket. A cloud cluster would be priced in M7-P5a's
    report and needs its own approval.
- **A10-14. Approvals, in order:**
  1. this pre-registration;
  2. the downloads for M7-P5a;
  3. M7-P5a's report, and the cloud cluster if one is needed;
  4. the pilot;
  5. A11's freeze;
  6. the scored run.

  D-T12 is closed by A12, the reading of G-6, whichever way it goes.

### A11. M7-P5a, the deployment, measured (2026-11-28)

M7-P5a ran as A10-5 placed it: Train-Ticket v1.0.0 on `kind`, on this machine (24 GB, 18 cores),
inside an OrbStack VM of 20 GiB (19.57 GiB seen by the node). Nothing was spent.

**A10-6's first exit fails.** Every pod is Ready, and the hour of load runs without error, but
the VM's spare memory falls to 269 MiB, against the 2 GB required. That is before the metrics,
tracing and Chaos Mesh stack that A10-5 also names, none of which is deployed yet. As A10-5
says, M7-P5a stops for a decision, and A11-6 prices a cloud host. Of the other exits, only the
reached services (exit 4) were measured.

- **A11-1. Numbering.** This report takes A11. The freeze after the pilot, which A10 calls A11,
  becomes A12, and the reading of G-6, which A10 calls A12, becomes A13. A10 is otherwise
  unchanged.
- **A11-2. What was deployed, and how it departs from the stock release.** Each departure was
  needed for pods to become Ready on an arm64 host with 20 GiB. No application code changes.
  - **The cluster.** One `kind` control-plane node inside OrbStack, with its own kubeconfig.
    OrbStack's own Kubernetes is paused for the run, and restored afterwards.
  - **containerd.** A systemd drop-in sets `LimitNOFILE=1048576`. With `infinity`, MySQL sized
    its tables to the limit and was OOM-killed.
  - **MySQL, both releases.**
    - **Replicas:** 1, not 3.
    - **Configuration:** a bounded `node.cnf` (buffer pool 256M, `performance_schema=OFF`,
      `open_files_limit` 65535).
    - **Bind:** `bind-address=0.0.0.0`, because xenon's login over `::1` failed.
    - **Semi-sync:** off, since a single replica has no peer to wait for.
  - **Nacos.**
    - **Mode:** 1 replica, standalone. The chart's global mode stays `cluster`, so that its
      services are still created.
    - **Peers:** `NACOS_ADDRS` lists `nacos-0` only.
    - **Database:** `SPRING_DATASOURCE_PLATFORM=mysql`.
    - **Heap:** −Xms256m, −Xmx512m, −Xmn128m.

    The chart hardcodes 3 replicas, so all four needed patches to it.
  - **RabbitMQ.** The chart's image exits under Rosetta; `rabbitmq:3.8` replaces it.
  - **A missing secret.** v1.0.0's scripts never create `ts-wait-order-service`'s secret. It is
    created with the other services' values, under the key `WAIT_ORDER_MYSQL_PASSWORD`.
  - **JVMs.** All 45 containers get `JAVA_TOOL_OPTIONS="-Xmx256m -XX:+UseSerialGC
    -XX:MaxMetaspaceSize=128m -Xss512k"`. This is the heap cap A10-5 allows.
  - **Images.**
    - **Java services:** the 41 Java images are rebuilt onto `eclipse-temurin:8-jre`, for
      arm64, with the same `/app`, ENV, EXPOSE, ENTRYPOINT and CMD. Under Rosetta, the stock
      8u111 JVMs used about 530 MB each.
    - **The UI:** `ts-ui-dashboard` is rebuilt onto arm64 OpenResty, with the same html and
      nginx configuration, because LuaJIT fails under Rosetta.
    - **Under Rosetta:** four non-Java images run as stock and emulated (avatar, news,
      ticket-office, voucher), and so does Nacos's.
  - **The load generator.** FDSE's `train-ticket-auto-query` at `9d5bc2d`, with two patches:
    - the key `startingPlace` becomes `startPlace`, which v1.0.0 expects;
    - dates are taken in Asia/Shanghai, the services' clock.

    Five users run random flows (preserve, pay, collect, execute, cancel, consign, rebook),
    with think times of 0.5 to 2 s and a fresh login every 10 minutes.
  - **Tracing.** Undecided. v1.0.0 ships SkyWalking agents, A10-5 names Jaeger, and OTel is a
    third choice. Whichever is chosen, A12 records it.

  From a clean namespace, all 50 pods are Ready in 124 s.
- **A11-3. The hour** (13:35:55 to 14:36:28 MST).
  - **Requests.** 26,431 in 3,600 s, or 7.3 per second, steady at 4,244 to 4,503 per 10 minutes.
  - **Status.** 26,430 returned 200. The other, a rebook call in the first 10 minutes, timed out
    at 30 s.
  - **Latency.** p50 12 ms, p90 73 ms, p99 165 ms.
  - **Restarts.** None: the same 50 pods at the start and at the end.
  - **Memory.** The node's use rose from 16.94 GiB to 18.13 GiB. The VM's available memory fell
    as the heaps filled to their caps, and flattened after about 40 minutes:

    | Minutes in | 0 | 10 | 20 | 30 | 40 | 50 | 60 |
    |---|---|---|---|---|---|---|---|
    | Available MiB (about) | 1455 | 1000 | 800 | 560 | 470 | 400 | 460 |

    The minimum was 269 MiB, and the median 511 MiB.
  - **Where the memory goes.** The namespace's working set is 17.7 GiB:
    - a Java service uses 255 to 445 MiB;
    - Nacos uses 1,629 MiB, three times its −Xmx, as an emulated amd64 JVM;
    - the two MySQL releases use 254 MiB together.
- **A11-4. The services the load reaches (A10-6, exit 4).** Reach is judged by each container's
  CPU over the hour, from `crictl` at the start and the end.
  - **The idle floor.** A Java service with no traffic spends about 14.5 s; the admin services
    sit at 14.3 to 14.8 s. A service counts as reached at 20 s or more.
  - **Reached:** 29 Java services. The busiest are order (104 s), gateway (103 s) and
    order-other (80 s). Then come seat, travel, travel2, basic, inside-payment, food, route,
    station, train, price, preserve, preserve-other, security, consign, consign-price, config,
    cancel, contacts, assurance, user, rebook, payment, train-food, station-food, execute and
    delivery, at 24 to 53 s each. The UI dashboard is reached too, as the entry proxy.
  - **Barely reached:** auth (18.6 s) and verification-code (15.5 s), which serve only the 30
    logins.
  - **At the idle floor:**
    - the five admin services, travel-plan, route-plan, notification, wait-order and
      food-delivery;
    - the four non-Java services, under 6 s each.
  - **Infrastructure.** Nacos is the largest single consumer (134 s). The two MySQL releases
    use 88 s (tsdb) and 42 s (nacosdb), and RabbitMQ uses 22 s.

  A10-8's pool of root services is the 29 reached Java services. A case on an idle service
  would leave no signal to find.
- **A11-5. Not yet reached.**
  - **Exit 2:** no fault trials have run, and Chaos Mesh is not installed.
  - **The capture stack:** Prometheus with cAdvisor and the tracer are not installed. Their
    memory is not measured; about 1 to 1.5 GB is expected.
  - **Exit 3:** the leakage check has not run.
  - **Exit 4:** capture time and size per case are not measured.
- **A11-6. The decision.** With the capture stack added, A10-6's 2 GB cannot hold on this host
  unless about 3.5 GB more is freed, beyond what the stack itself needs.
  1. **Tighten locally.** Each step below is a new departure and an amendment, and the margin
     stays thin.
     - **Heaps:** cap them at −Xmx160m. That saves about 80 to 100 MiB per JVM, about 4 GB in
       all, but risks out-of-memory errors under load: faults that nobody injected.
     - **Nacos:** cap its heap and native memory, or rebuild its image for arm64. That saves
       about 1 GB.
     - **Idle services:** remove the 14 at the idle floor, saving about 3.3 GB. That changes the
       topology away from stock, and the agent sees a smaller system than Train-Ticket.
  2. **A cloud amd64 host,** with the same `kind` setup. The stock images run as released, so
     the rebase, the dashboard rebuild and Rosetta all fall away, and the heap cap and the Nacos
     and MySQL trims can go too. It needs about 60 h:
     - P5a again, about 6 h;
     - the pilot, about 6 h;
     - the scored capture, A10-13's 38 h;
     - slack.

     | Host | vCPU / RAM | On demand | About 60 h |
     |---|---|---|---|
     | AWS m7i.4xlarge (us-east-1) | 16 / 64 GB | about $0.81/h | about $49, plus about $5 of disk |
     | Hetzner CCX43 | 16 / 64 GB | about $0.45 to $0.51/h | about $30 |

     These prices are from third-party aggregators, read on 2026-11-28, and are checked before
     approval. 64 GB holds the stock deployment (3 MySQL replicas, 3 Nacos) and the capture
     stack. A 32 GB host would hold the trimmed set at about half the price.

  Option 2 is recommended: it fixes the margin and removes most of A11-2's departures. The
  deployment scripts carry over unchanged, apart from the image rebase step, which is dropped.
  A10-14's third approval (this report, and the cloud host) is pending.

### A12. M7-P5a again, with the heaps and Nacos trimmed (2026-11-28)

A11-6 gave two ways forward: tighten the deployment locally, or move to a cloud host. Option 1
was chosen, limited to its first two steps: cap the Java heaps at −Xmx160m, and shrink Nacos.
Removing the idle services was not taken. The cluster and its images were rebuilt from
`examples/ge_m7/testbed/` and downloaded again on approval. The hour was then re-run exactly as
A11-3 ran it.

**A10-6's first exit fails again.** The low point of spare memory rises from 269 MiB to
1,225 MiB, against the 2 GB required. As before, this is with the capture stack not yet
installed. As A10-5 requires, M7-P5a stops again for a decision (A12-6).

- **A12-1. Numbering.** This report takes A12. The freeze after the pilot, which A11-1 made A12,
  becomes A13, and the reading of G-6 becomes A14.
  A11-3 gives the namespace's working set as 17.7 GiB. It is 17,749 MiB, which is 17.3 GiB.
- **A12-2. What changed from A11-2.** Every other departure in A11-2 stands.
  - **Java heaps.** `JAVA_TOOL_OPTIONS` caps them at −Xmx160m instead of −Xmx256m, in all 45
    containers.
  - **Nacos, rebuilt for arm64.** `nacos/nacos-server:2.0.1`'s `/home/nacos` is copied onto
    `eclipse-temurin:8-jre`, with the image's ENV, entrypoint, port and time zone, and with
    `JAVA` pointed at Temurin's binary. It no longer runs under Rosetta.
  - **Nacos's limits.** Its heap is −Xms256m, −Xmx384m and −Xmn128m. Its `JAVA_TOOL_OPTIONS` sets
    `-XX:MaxMetaspaceSize=128m -Xss512k`. Nacos's own `JAVA_OPT_EXT` would not do this, because
    its startup script places it after `-jar`, where the JVM reads it as an argument to the
    program.

  From a clean namespace, all 50 pods were Ready in 71 s, against A11's 124 s.
- **A12-3. The hour** (22:29:47 to 23:30:13 MST), against A11-3.

  | | A11 | A12 |
  |---|---|---|
  | Requests, in 3,600 s | 26,431 | 26,620 |
  | Non-200 | 1 (a timeout) | 0 |
  | Latency p50 / p90 / p99 (ms) | 12 / 73 / 165 | 12 / 64 / 136 |
  | Restarts | 0 | 0 |
  | Available MiB, idle before load | 2,858 | 3,724 |
  | Available MiB at the first sample | 1,455 | 2,592 |
  | **Available MiB, minimum** | **269** | **1,225** |
  | Available MiB, median | 511 | 1,548 |
  | The namespace's working set (GiB) | 17.3 | 16.4 |
  | Nacos's working set (MiB) | 1,629 | 811 |

  - **The trend.** Spare memory fell over the whole hour, by about 1,370 MiB. Over the last
    20 minutes it was still falling, at about 6 MiB a minute, and the minimum is the last
    sample, so there is no plateau. A11's hour had flattened after about 40 minutes.
  - **This matters for the scored run.** A10-13's capture runs for about 38 hours. A deployment
    whose memory has not settled after an hour would need to be reset between cases, or
    measured over a longer run, before its margin can be trusted.
- **A12-4. Where the saving came from, and where it did not.**
  - **Nacos saved about 820 MiB.** Running it natively roughly halves its working set.
  - **The heap cap saved almost nothing.** The Java services' working sets are almost unchanged
    (300 to 450 MiB; ts-order-service went from 409 to 413 MiB). On ts-order-service, the RSS is
    421 MiB and almost all of it anonymous memory (412 MiB), with the heap capped at 160 MiB.
    So at least 250 MiB of each JVM sits outside the heap: metaspace, the code cache, thread
    stacks (53 threads) and malloc arenas. The cap did not bind under this load, because the
    heaps never needed 256 MiB.
- **A12-5. The services reached (exit 4), measured again.**
  - **The idle floor is lower:** 12.3 s of CPU over the hour, against 14.5 s.
  - **Which services count as reached.** An absolute 20 s threshold no longer works with that
    floor, so reach is measured relative to the floor. At 1.38 times the floor, which is
    A11-4's 20 s over 14.5 s, the reached set is the same 29 Java services. Delivery, the
    lowest of them, is at 18.1 s, and auth, the highest of the rest, is at 16.5 s.
  - **The pool.** A10-8's pool of root services stays the 29.
- **A12-6. The decision, again.** The low point is 1,225 MiB and still falling. The capture
  stack has not been installed; it is expected to need about 1 to 1.5 GB. So about 2 to 2.5 GB
  more must be freed, plus whatever drift a longer run shows.
  1. **Remove the 14 idle services** (A11-6, the third step of option 1). That frees about
     3.3 GB, measured: 10 Java services at about 300 MiB each, plus the four non-Java services.
     It is the one remaining step whose size is known. The cost is the one A11-6 names: the
     agent sees a smaller system than stock Train-Ticket, and A14 must say so.
  2. **Trim the JVMs outside the heap.** These are new and unmeasured on Train-Ticket:
     `MALLOC_ARENA_MAX=2`, a smaller `ReservedCodeCacheSize`, and C1-only compilation
     (`TieredStopAtLevel=1`). Each is a further departure, and C1-only also changes the
     services' latency, which the metrics show.
  3. **A cloud amd64 host,** as A11-6 priced it.

  Whichever is chosen, A10-6's exit is unchanged. The hour is run again, and for longer than
  an hour if the drift persists.

### A13. M7-P5a, the JVMs trimmed outside the heap (2026-11-29)

This is option 2 of A12-6, trimming each JVM outside its heap. A13 runs it in three steps. Each
run starts from a clean namespace, adds the step to A12's setup, and repeats A11-3's hour. The
cluster and images are A12's, and all three hours ran on 2026-11-29.

**A10-6's first exit now holds.** The setup adopted is A12's plus `MALLOC_ARENA_MAX=2`, and
nothing else (A13-4). Its spare memory never fell below 5,769 MiB, against the 2 GB required.
The capture stack is still not installed, so the exit is read again once it is (A13-6).

- **A13-1. Numbering.** This report takes A13. The freeze after the pilot, which A12-1 made A13,
  becomes A14, and the reading of G-6 becomes A15.
- **A13-2. The three runs.** Each adds to A12-2's setup, in all 45 Java containers and in Nacos:
  - **(i)** `MALLOC_ARENA_MAX=2`, `-XX:ReservedCodeCacheSize=32m` and `-XX:TieredStopAtLevel=1`
    (compilation by C1 only), 01:43:18 to 02:43:43 MST;
  - **(ii)** the same without `TieredStopAtLevel`, 03:24:07 to 04:24:37;
  - **(iii)** `MALLOC_ARENA_MAX=2` only, 05:03:25 to 06:03:53.
- **A13-3. Results**, beside A12-3's hour.

  | | A12 | (i) | (ii) | (iii) |
  |---|---|---|---|---|
  | Requests, in 3,600 s | 26,620 | 26,099 | 25,324 | 26,548 |
  | Non-200 / restarts | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
  | Latency p50 / p90 / p99 (ms) | 12 / 64 / 136 | 20 / 94 / 209 | 18 / 167 / 454 | 12 / 72 / 161 |
  | CPU of the namespace (s) | 1,475 | 2,166 | 5,346 | 1,701 |
  | Available MiB, first sample | 2,592 | 8,908 | 7,206 | 6,987 |
  | **Available MiB, minimum** | **1,225** | **8,401** | **6,435** | **5,769** |
  | Fall, MiB/min, over minutes 0–20 / 20–40 / 40–60 | 36.0 / 15.1 / 8.9 | 14.3 / 6.4 / 3.6 | 23.1 / 6.0 / 2.8 | 36.5 / 12.4 / 5.9 |
  | The namespace's working set (GiB) | 16.4 | 9.4 | 11.3 | 11.9 |
  | A reached Java service (MiB) | 300–450 | 180–245 | 220–300 | 230–330 |
  | Nacos (MiB) | 811 | 453 | 512 | 531 |

  The rates of fall are least-squares slopes over each third of the hour. All 50 pods were
  Ready in 72, 95 and 96 s respectively.
- **A13-4. What each step does.**
  - **The arena limit saves the most.** By itself, in (iii), it frees about 4.5 GB at the
    minimum against A12, at the cost of 15 % more CPU and no change in latency. So A12-4's
    memory outside the heap was mostly glibc's malloc arenas, one per thread up to 8 × 18
    cores, rather than the heap or the code cache. A12's −Xmx160m stays: it does no harm, and
    it bounds the heaps.
  - **C1-only saves memory but costs latency.** Over (iii), (i) saves about 2.6 GB more, but
    p50 rises by 1.7 times, p90 by 1.3 times and CPU by 27 %, so the services run slower than
    stock.
  - **A 32 MB code cache is harmful with tiered compilation.** In (ii), the cache is too small
    for both compilers' code, so it is flushed and recompiled all hour long. On
    ts-order-service, the C2 compiler thread used 296 s of CPU over the hour; each request
    thread used about 8 s. The logs show no "CodeCache is full" warning. This is the worst of
    the three runs on CPU and on latency at p90 and p99.
  - **Adopted: (iii).** It is the closest of the three to stock behaviour that fits, and it is
    one environment variable on top of A12-2.
- **A13-5. The services reached, in (iii).** The idle floor is 15.1 s. At A11-4's ratio of 1.38
  times the floor, the 29 reached Java services are the same as in A11 and A12. Delivery, the
  lowest of them, is at 23.4 s, and auth, the highest of the rest, is at 19.1 s. A10-8's pool
  stays the 29.
- **A13-6. What remains of the exit.**
  - **The margin.** With the capture stack's expected 1 to 1.5 GB taken off (A11-5), (iii)
    leaves about 4.3 GB, or about 2.3 GB above A10-6's 2 GB.
  - **Drift.** In (iii), memory fell all hour, more slowly in each third: by 36.5, then 12.4,
    then 5.9 MiB a minute. At the last rate, the 2.3 GB would be gone in about 6.5 h, which is
    short of A10-13's 38 h of capture. One hour cannot tell that apart from a plateau.
  - **The next step.** A soak of about 4 h, with Prometheus with cAdvisor and the tracer
    installed. It measures the stack's memory, and whether the fall stops. Exit 1 is read on
    that soak, and A10-6's 2 GB stands unchanged.
  - **A guard, whichever way it goes.** Before each case, the capture script reads spare memory
    and redeploys the namespace when it is below 3 GB. The redeploy is logged in the case's
    `case.json` and is never visible to the agent.
  - **Still to do.** Exits 2 and 3 (the fault trials, and the leakage check), and the capture
    time and size from exit 4, have not been reached. Chaos Mesh is not installed.

### A14. M7-P5a, the 4-hour soak with the capture stack (2026-11-29)

This is the soak that A13-6 names as the next step. It runs A13-4's adopted setup with the
capture stack installed, under A11-3's load, from 13:08:21 to 17:08:50 MST on 2026-11-29. The
cluster and images are A13's.

**A10-6's first exit fails again, on the trace store.** Spare memory fell below 2 GB after 27
minutes and bottomed at 156 MiB. At 233.7 minutes the kernel ran out of memory and killed
Jaeger. Train-Ticket itself served every request: 104,157 returned 200, and no tt pod
restarted. Jaeger held 2.4–2.5 GB of the node by itself. A15 reruns the soak with its cap at
10,000 traces (A14-6).

- **A14-1. Numbering.** This report takes A14, and the rerun takes A15. The freeze after the
  pilot, which A13-1 made A14, becomes A16, and the reading of G-6 becomes A17.
- **A14-2. The capture stack, and its departures from A10-5.**
  - **No built-in tracing.** A10-5 assumes Train-Ticket's built-in Jaeger tracing, but v1.0.0 has
    none. Its jars carry actuator and micrometer-core only, and its tracing path is a SkyWalking
    agent. The repository's `k8s-with-jaeger` is an older release, built on MongoDB. So the
    tracer is the OpenTelemetry Java agent 2.10.0. An init container copies it from
    `autoinstrumentation-java:2.10.0`, and it is added to `JAVA_TOOL_OPTIONS` in the 41 Java
    services that have the image built on A12-2's base. It samples every request, and sends
    OTLP over HTTP. Its metrics and logs exporters are off.
  - **The store.** Jaeger `all-in-one:1.62.0` in namespace `obs`, in memory with
    `--memory.max-traces=30000`, and no memory limit.
  - **Metrics.** Prometheus `v2.55.1` scrapes the kubelet's cAdvisor through the apiserver proxy
    every 15 s, keeps namespace `tt` only, and retains 6 h.
  - **A startup race.** Adding the agent by patching running deployments restarts every pod while
    the first replicas are still seeding their tables. ts-consign-price-service then seeded twice,
    and every later `PUT /consigns` returned 500 with a `NonUniqueResultException`. So
    `tt-deploy.sh` now creates the deployments at 0 replicas, adds the agent, and scales them to
    1 in batches of 8, 45 s apart. That bring-up was clean: all pods Ready with 0 restarts, 45 of
    45 trial requests returned 200, Jaeger listed 41 services, and Prometheus held 154 series.
- **A14-3. Results**, beside A13's adopted hour (iii).

  | | A13 (iii), 1 h | A14, 4 h |
  |---|---|---|
  | Requests | 26,548 | 104,157 (25,404–26,460 an hour) |
  | Non-200 / tt restarts | 0 / 0 | 0 / 0 |
  | Latency p50 / p90 / p99 (ms), whole run | 12 / 72 / 161 | 21 / 96 / 290 |
  | Latency p99 (ms), hour 1 / 2 / 3 / 4 | 161 / – / – / – | 218 / 191 / 276 / 540 |
  | CPU of the namespace (s an hour) | 1,701 | 1,876 |
  | Available MiB, idle before load | 7,511 | 4,764 |
  | **Available MiB, minimum** | **5,769** | **156** |
  | The namespace's working set at the end (GiB) | 11.9 | 15.2 |
  | A reached Java service (MiB) | 230–330 | 315–446 |
  | Jaeger / Prometheus (MiB) | – | 2,494 / 70–102 |

  The median of spare memory over each half-hour, in MiB, was 2,754, 1,106, 511, 403, 336, 300,
  297 and 277. The last half-hour's figure is from before Jaeger was killed, after which spare
  memory rose to 2,632.
- **A14-4. Where the memory went.** These are working sets from `crictl stats`, every 30 minutes.
  - **Jaeger: 2.5 GB, filling for about an hour.** It held 31, then 1,329, then 2,399 MiB over
    the first hour, then stopped growing: 2,412 at 90 minutes and 2,494 from 150 minutes on.
    That is consistent with reaching its 30,000-trace cap, about 83 KB a trace, but the count
    was not read before the kill. It is a best-effort pod, so the kernel's OOM killer chose it
    first (`oom_score_adj` 1000) when the node ran out. The kill took the traces with it.
  - **The agent: about 80 MiB a JVM.** At idle, the stack and the agent together cost about
    2.7 GB of spare memory over A13 (iii). With Jaeger and Prometheus at about 0.1 GB then, the
    agent accounts for about 2.6 GB over 41 JVMs, or 60–80 MiB each. Under load, a reached Java
    service sits about 100 MiB higher than in (iii). CPU rose by 10 %.
  - **Train-Ticket's slow rise.** The namespace grew 1,450 MiB over the first hour, then 334,
    173 and 153 MiB in hours 2, 3 and 4. It is slowing but has not stopped. ts-order-service is
    the largest single riser, from 372 to 446 MiB after the first hour, and MySQL grew from 173
    to 191 MiB.
- **A14-5. Latency.** p99 doubled between hours 2 and 4, and p50 rose from 13 to 28 ms. This
  run cannot say why. Two causes fit: the page cache, squeezed below 400 MiB of free memory
  from the second hour; and the tables, which grow with every order the load books. The rerun
  separates them. If p99 still climbs with more spare memory, the cause is the tables.
- **A14-6. What follows.**
  - **A15: Jaeger capped at 10,000 traces.** At about 83 KB a trace, that caps Jaeger near
    0.85 GB, about 1.65 GB less than here. The rerun repeats this soak with that cap and
    nothing else changed.
  - **The margin is thin.** Adding 1.65 GB to this run's 156 MiB gives about 1.8 GB at the end
    of 4 h, still under A10-6's 2 GB. A15 measures it rather than assuming it.
  - **The trace store is a capture-time concern.** A10-13 captures each case in a short window
    after a fault. The traces it needs are the window's own, not 4 hours of history, so a smaller
    cap loses nothing the cases use.
  - **The guard.** A13-6's guard redeploys when spare memory is below 3 GB. In this run it would
    have fired after 11 minutes. It stays as written, and A15 shows how often it would
    fire.
  - **Still to do.** Exits 2 to 4 are as in A13-6.

### A15. M7-P5a, the soak again with Jaeger capped at 10,000 traces (2026-11-29)

This is the rerun that A14-6 names. It is A14's soak with one change, Jaeger's
`--memory.max-traces=10000`. It ran from 17:20:44 to 21:21:02 MST on 2026-11-29, from a clean
namespace, on A14's cluster and images.

**A10-6's first exit fails a fourth time, narrowly.** Nothing was killed, and Train-Ticket
served every request. Spare memory fell below 2 GB at 54 minutes, and its minimum, 1,198 MiB,
was the last sample. It was still falling at about 2 MiB a minute. As A10-5 requires, M7-P5a
stops for a decision (A15-6).

- **A15-1. Numbering.** This report takes A15, as A14-1 set. The freeze after the pilot stays
  A16, and the reading of G-6 stays A17.
- **A15-2. The bring-up.** As in A14-2: all pods were Ready 64 s after the scale-up, with 0
  restarts. 52 of 52 trial requests returned 200, Jaeger listed 41 services, and Prometheus held
  154 series. Idle spare memory was 4,807 MiB, against A14's 4,764.
- **A15-3. Results**, beside A14.

  | | A14, 30,000 traces | A15, 10,000 traces |
  |---|---|---|
  | Requests in 4 h | 104,157 | 104,475 |
  | Non-200 / restarts, tt and obs | 0 / 0 and 1 (Jaeger, OOM) | 0 / 0 and 0 |
  | Latency p50 / p90 / p99 (ms), whole run | 21 / 96 / 290 | 20 / 93 / 248 |
  | Latency p99 (ms), hour 1 / 2 / 3 / 4 | 218 / 191 / 276 / 540 | 215 / 185 / 214 / 460 |
  | CPU of the namespace (s an hour) | 1,876 | 1,821 |
  | First below 3 GB / 2 GB (min) | 11 / 27 | 12 / 54 |
  | **Available MiB, minimum** | **156** | **1,198** |
  | Fall over the last hour (MiB/min) | – (the kill) | 2.1 |
  | Jaeger, held (MiB) | 2,494 | 1,001 |
  | The namespace's working set at the end (GiB) | 15.2 | 15.2 |

  The median of spare memory over each half-hour, in MiB, was 2,808, 2,055, 1,849, 1,618,
  1,477, 1,385, 1,308 and 1,241.
- **A15-4. Where the memory went.**
  - **Jaeger: 1.0 GB, full by 30 minutes.** It held 953 MiB at 30 minutes and 983 to 1,005 MiB
    from then to the end. This saved 1.5 GB against A14, not A14-6's 1.65. Taking both runs
    together, Jaeger costs about 75 KB a trace on a base of about 250 MiB. A14-6's 83 KB a trace
    assumed no base.
  - **What Jaeger holds.** About 430 traces a minute arrive, one for each request through the
    gateway, at 23 to 27 spans each. Probed a minute at a time from the end of the load back,
    the store reached back 18.5 minutes: 409 traces in the minute ending 18 minutes back, 70 in
    the next, and none beyond.
  - **Train-Ticket: the same curve as A14.** The namespace grew 1,371 MiB in the first hour, then
    369, 176 and 128 MiB. It ended at 15,555 MiB, against A14's 15,545. Its growth repeats from
    run to run and does not depend on the trace store.
  - **The margin.** The minimum rose by 1.04 GB, less than Jaeger's 1.5 GB saving. In A14, the
    page cache was squeezed below 400 MiB of free memory from the second hour, so A14's minimum
    understated the memory in use.
- **A15-5. Latency: the tables, not the page cache.** A14-5 left two causes open. Here, the
  fourth hour had 1.2 to 1.3 GB free, against A14's 280 MiB, and p99 still doubled, from 214 to
  460 ms. p50 rose from 14 to 28 ms, as before. The page cache did not cause it. The likelier
  cause is the tables, which grow with every order the load books. ts-order-service and MySQL
  are again the namespace's top two in CPU. So a case's latency depends on how long the
  deployment has run before it, and a redeploy resets it.
- **A15-6. The decision M7-P5a stops for.** Spare memory stays above 2 GB for about the first
  50 minutes after a deployment, and then falls about 125 MiB an hour, so long running fails
  A10-6's 2 GB. The options:
  1. **Redeploy before every case.** A13-6's guard, which fires below 3 GB, would fire before
     nearly every case anyway: in both soaks it fired at 11 to 12 minutes. A case's changes
     start 30 minutes before its fault (A10-7), and with about 25 minutes for the fault and its
     window, a case ends about 55 minutes after its redeploy. That is about when spare memory
     reaches 2 GB, so the margin is nil. It also resets the tables, so every case sees the same
     latency. It adds about 6 minutes of bring-up per case, or about 9 h over A10-13's 90 cases.
  2. **Option 1, with memory freed.** Lowering the trace cap to 5,000 (about 9 minutes held)
     frees about 0.4 GB. Turning off the agent's instrumentations the cases do not use frees
     part of its 2.6 GB (A14-4); that is not yet measured. Either one gives option 1 a margin.
  3. **A cloud host,** as A11 priced it, about $30 to $55, with A10-6's exit unchanged.
- **A15-7. What the capture must do, whichever is chosen.** The store holds 18.5 minutes, which
  is less than a case's 30 minutes of changes before its fault. So `traces.csv` cannot be read
  from Jaeger at the end of a case. The capture script exports traces every 5 minutes. A smaller
  cap shortens that interval.
- **A15-8. Still to do.** Exits 2 to 4 are as in A13-6.

### A16. M7-P5a, option 2: a deployment per case, with the capture trimmed (2026-11-29)

This takes A15-6's option 2. Each case gets its own deployment, as in option 1, and the capture
stack is trimmed in two ways: the agent's instrumentations, and Jaeger's cap. One hour under
A11-3's load stands for the life of one deployment. It ran from 21:54:12 to 22:54:42 MST on
2026-11-29, from a clean namespace, on A15's cluster and images.

**A10-6's first exit holds, with the capture stack installed.** All pods were Ready, and over
the hour spare memory never fell below 2,926 MiB, against the 2 GB required. Every request
returned 200 and nothing restarted. The exit holds for a deployment's first hour. A14 and A15
show that it does not hold over four, which is why every case gets a fresh one (A16-5).

- **A16-1. Numbering.** This report takes A16. The freeze after the pilot, which A14-1 made A16,
  becomes A17, and the reading of G-6 becomes A18.
- **A16-2. The two trims.** Everything else is as in A15.
  - **The agent's instrumentations.** In A15, the spans came from nine instrumentations. Two of
    them, Hibernate and Spring Data, made only internal spans that sit above the JDBC client
    spans, and were 38 % of all spans. Now the agent has
    `OTEL_INSTRUMENTATION_COMMON_DEFAULT_ENABLED=false`, and turns back on only tomcat, servlet,
    spring-webmvc, spring-web, apache-httpclient, http-url-connection, netty, reactor,
    reactor-netty, spring-webflux, spring-cloud-gateway, jdbc, rabbitmq, spring-rabbit and
    executors. That is what carries a request between services, to MySQL and through RabbitMQ,
    and what carries its context across threads.
  - **Jaeger's cap: 5,000 traces.**
- **A16-3. What the traces still hold.** These are 56 traces from the bring-up's trial, against
  300 of A15's.
  - **Spans per trace:** 18.4, against 24.4. The kinds still present are JDBC, Tomcat, the HTTP
    client, netty at the gateway, and RabbitMQ.
  - **Still whole.** No trace has more than one root, and each reaches 4.7 services on average
    and as many as 18. So the context still passes between services.
  - **Seven fewer services listed.** Jaeger lists 34 of the 41. The 7 missing are the five
    admin services, ts-route-plan and ts-travel-plan. The load never reaches them, and they had
    appeared before only through spans from startup and from scheduled tasks. None is in A10-8's
    pool of 29.
- **A16-4. Results**, beside the first hour of A14 and A15.

  | First hour | A14, 30,000 | A15, 10,000 | A16, 5,000 and trimmed |
  |---|---|---|---|
  | Requests | 26,150 | 26,113 | 26,309 |
  | Non-200 / restarts | 0 / 0 | 0 / 0 | 0 / 0 |
  | Latency p50 / p90 / p99 (ms) | 13 / 88 / 218 | 14 / 94 / 215 | 13 / 88 / 203 |
  | Available MiB, idle before load | 4,764 | 4,807 | 5,420 |
  | **Available MiB, minimum** | **530** | **1,939** | **2,926** |
  | First below 3 GB / 2 GB (min) | 10 / 27 | 12 / 54 | 49 / never |
  | Fall, MiB/min, over minutes 0–20 / 20–40 / 40–60 | 85.8 / 53.6 / 42.0 | 84.2 / 15.0 / 7.2 | 67.0 / 14.2 / 6.0 |
  | Jaeger at 60 min (MiB) | 2,399 | 984 | 516 |
  | The namespace's working set at 60 min (GiB) | 14.5 | 14.5 | 14.0 |
  | A reached Java service (MiB) | 204–379 | 204–416 | 203–386 |

  The namespace used 2,056 s of CPU over the hour.
- **A16-5. What each trim gave.** Spare memory's minimum rose by 987 MiB over A15's first hour.
  - **The agent: about 0.5–0.6 GB,** or 13 to 15 MiB a JVM. Idle spare memory rose by 613 MiB,
    and the namespace was 513 MiB smaller at 60 minutes.
  - **Jaeger: about 0.47 GB.** It held 516 MiB, full by 30 minutes, against 984. At about 15
    spans a trace, the store reached back about 11 minutes: 396 traces in the minute ending 10
    minutes back, 139 in the next, and none beyond.
- **A16-6. What the stage adopts.**
  - **A fresh deployment per case.** The capture script runs `tt-reset.sh` and the traced
    bring-up before every case, then waits for every pod to be Ready. With the batches of 8 that
    is about 6 minutes, or about 9 h over A10-13's 90 cases, which puts A10-13's 38 h at about
    47 h. It also resets the tables, so every case starts at the same latency (A15-5).
  - **The margin, at a case's end.** A case ends about 55 minutes after its bring-up (A15-6).
    Here spare memory was about 2.95 GB at 55 minutes, about 0.95 GB above A10-6's 2 GB.
  - **A13-6's guard, in its place.** The guard redeployed below 3 GB, and a redeploy now comes
    before every case anyway. What remains is a record: each case's `case.json` logs its spare
    memory at the start and its minimum, outside the agent's reach. A case whose minimum falls
    below 2 GB is captured again.
  - **Traces exported every 5 minutes** (A15-7). The store holds about 11 minutes, which is
    still less than a case's 30 minutes of changes before its fault.
- **A16-7. Still to do.** Exits 2 and 3 (the fault trials, and the leakage check), and the
  capture time and size from exit 4. Chaos Mesh is not installed. Its controller, and the
  capture script's exports, take memory that this hour did not include.

### A17. M7-P5a, exit 2: one trial case for each fault type (2026-11-30)

This runs A10-6's second exit. Each of A10-7's 8 fault types was injected once, on a trial case
that is not scored, with a fresh deployment for each case (A16-6), on A16's cluster and images
with Chaos Mesh 2.8.8 added. The cases ran one after another from 09:19 to 17:16 MST on
2026-11-30, and the memory-limit case again from 17:16 to 18:18.

**By the rule stated before the trials, all 8 types are visible. But the rule does not tell a
fault from a benign change.** A benign rollout passes it too, on CPU and memory. Judged on
what a request sees, 6 types are visible and 2 are not: the wrong DB port and the broken
readiness probe stop only the new pod, while the old one goes on serving. Spare memory also fell
below 2 GB in every case. M7-P5a stops for a decision (A17-8).

- **A17-1. Numbering.** This report takes A17. The freeze after the pilot, which A16-1 made A17,
  becomes A18, and the reading of G-6 becomes A19.
- **A17-2. The trial cases.** Drawn as A10-8 draws, from the 29 reached services, seeded with
  20261130 so that no trial case is a scored one. A case runs the bring-up, 5 minutes of A11-3's
  load as warm-up, 30 minutes of changes from `t0`, then the fault, then 20 minutes.

  | # | Kind | Fault | Root service | What was applied | Benign changes |
  |---|---|---|---|---|---|
  | 0 | C | CPU limit | ts-travel-service | limit 100m | 4 |
  | 1 | C | memory limit | ts-rebook-service | request and limit 260Mi, 70 % of its 372 MiB working set | 2 |
  | 2 | C | DB port | ts-food-service | `FOOD_MYSQL_PORT=3307` | 2 |
  | 3 | C | readiness probe | ts-execute-service | the probe's TCP port, plus 1 | 4 |
  | 4 | C | replicas 0 | ts-preserve-other-service | replicas 0 | 4 |
  | 5 | D | CPU stress | ts-cancel-service | 2 workers at 100 %, 10 min | 3 |
  | 6 | D | network delay | ts-contacts-service | 200 ms, 10 min | 5 |
  | 7 | D | packet loss | ts-station-food-service | 30 %, 10 min | 3 |

  The benign changes are A10-7's four kinds on services other than the root, 27 in all: 11
  unused environment variables, 9 CPU requests raised from 100m to 200m, 4 scale-ups to 2
  replicas, and 3 pull-policy changes. In a C case the fault is the last change, at 30 minutes.
- **A17-3. Where the trials depart from A10-7.** Each departure follows from how Train-Ticket is
  built.
  - **The readiness probe has no path.** Every Java service's probe is a TCP check on its port.
    The fault moves the probe to the next port.
  - **The downstream fault is the database's port.** Services find each other through Nacos,
    by name, and never read the `*_SERVICE_HOST` and `*_PORT` variables. The one address a
    service reads from its environment is MySQL's, from its secret, so the fault sets that port
    wrong.
  - **The memory fault lowers the request too.** Kubernetes refuses a limit below the request,
    300Mi for most services. The first try of case 1 was refused this way and is not counted.
  - **The pull policy goes to `Never`.** The images exist only on the node, so `Always` would
    fail to pull.
- **A17-4. The rule, and what it found.** The rule was fixed before any trial ran. For each case,
  B is the 10 minutes before the fault and F the 20 minutes from it. The root's series, as
  1-minute means, are CPU, memory, p90 latency, workload (spans a second) and error rate. A series
  is visible when 3 minutes running of F lie outside B's range widened by 20 % of B's median (by
  0.01 for errors). A minute with no value counts as outside, when B had a value every minute.

  | # | Fault | Visible in | p90 before → during (ms) | Non-200 of about 23,000 requests | Min. spare (MiB) |
  |---|---|---|---|---|---|
  | 0 | CPU limit | CPU, memory, p90 | 54–173 → 320–610 | 16 | 1,935 |
  | 1 | memory limit | all five | 11–28 → spikes to 590; gone 3 min | 133 | 1,951 |
  | 2 | DB port | CPU, memory | 21–78 → 36–63 | 1 | 1,316 |
  | 3 | readiness probe | CPU, memory | 14–37 → 24–54 | 5 | 1,564 |
  | 4 | replicas 0 | all five | gone | 242 | 1,784 |
  | 5 | CPU stress | CPU, p90 | 29–91 → 128–205 | 4 | 1,761 |
  | 6 | network delay | p90 | 3–10 → about 1,400 | 698 | 1,517 |
  | 7 | packet loss | p90 | 8–15 → 117–370 | 0 | 1,841 |

  In every case the onset is the fault's own minute. What happened at the root:
  - **CPU limit.** The new pod became Ready, and p90 rose from minute 4, when the old pod
    stopped.
  - **Memory limit.** The new pod became Ready, then was killed for memory 5 times. The service
    was gone for 3 minutes, with 96 requests answered 503.
  - **DB port.** The new pod restarted 6 times and never became Ready.
  - **Readiness probe.** The new pod never became Ready.
  - **Replicas 0.** The service was gone from the fault's minute.
  - **The three D types** acted on the serving pod for their 10 minutes and then ended.

  In cases 2 and 3, the old pod went on serving, as Train-Ticket's rolling update keeps it until the new
  one is Ready. Their CPU and memory left the band only because a second pod was running.
- **A17-5. The control: the rule on the benign changes.** The same rule was applied to each of
  the 27 benign changes, at its own service, with its minute as the fault's. F was cut at the
  case's fault.
  - **24 of 27 pass.** Every one passes on memory, and most on CPU. A rollout runs two pods for
    about 6 minutes, and a scale-up to 2 replicas keeps the second for good. That is the same
    shape as cases 2 and 3.
  - **8 of the 24 also pass on p90, workload or errors.** In 6, it starts within 3 minutes of
    the change; in 2 (cases 0 and 7), p90 leaves the band only from minute 14 or 16.
  - **The 3 pull-policy changes pass on nothing.**

  So the rule's CPU and memory arms answer "a pod was added", whatever the cause. Benign changes
  that show up are what A10-7 wants, as distractors, but a rule they pass cannot show that a
  fault is visible.
- **A17-6. Capture: time and size (exit 4).**
  - **Time.** The capture runs 62 minutes a case (3,708 to 3,737 s), after a bring-up of 380 to
    409 s. A case takes about 69 minutes, so 90 cases take about 103 h, against A10-13's 38 h and
    A16-6's 47 h. A10-13 counted 25 minutes a case. A10-7's 30 minutes of changes before the
    fault, and the 20 after, were not in it.
  - **Size.** 685 to 928 MB a case, 753 MB on average, so about 68 GB for 90 cases.

    | Per case, mean | Size | What it holds |
    |---|---|---|
    | `logs.csv` | 484 MB | 386,000 lines |
    | `k8s/` | 214 MB | 94 snapshots, one every 30 s |
    | `traces.csv` | 54 MB | 335,000 spans |
    | `simple_metrics.csv` | 0.4 MB | |

    The DB-port case is the largest, 928 MB, because the failing pod's restarts log their stack
    traces.
- **A17-7. Memory during a case.** Spare memory was 3,937 to 4,427 MiB when the pods were Ready,
  and its minimum was 1,316 to 1,951 MiB. Every case went below 2 GB. A16's hour went no lower
  than 2,926 MiB. Three things account for the gap:
  - **Jaeger and Chaos Mesh are already loaded.** The case starts with Jaeger near its cap, and
    Chaos Mesh adds about 70 MiB.
  - **Every rollout runs two JVMs.** Each benign change, and each C fault, runs a second JVM for
    a few minutes, at 0.1 to 0.35 GB.
  - **A pod that keeps restarting keeps taking memory.** Cases 1 and 2 had the most restarts.
    Case 2's restart loop gave the lowest figure.

  By A16-6's own rule, a case whose minimum is below 2 GB is captured again. That would apply
  to all 8.
- **A17-8. The decision M7-P5a stops for.**
  1. **The visibility rule.** Keep it as stated, and all 8 types stay. Or read exit 2 by what a
     request sees, p90, workload and errors only, and the DB port and the readiness probe are
     not visible. A10-6 then drops them, which leaves 3 C types.
  2. **The two faults a rollout hides.** If they are kept, they need to reach the serving pod.
     Two ways: roll out with `maxUnavailable: 1` (the old pod stops first), or delete the old
     pod at the fault. Either changes the cases, so it needs a trial again.
  3. **The memory bar.** Lower it to what the trials show, about 1.3 GB at the lowest, or free
     memory: fewer benign changes that roll out, or Jaeger's cap lowered again. Or move to a
     cloud host, as A15-6 priced it.
  4. **Time and size.** About 103 h and 68 GB, which is more than A10-13 planned. Logs are 64 %
     of the size, and could be kept only for the root's neighbours, or compressed.
- **A17-9. Still to do.** Exit 3, the leakage check on these 8 cases: the harness reads RE2's
  layout, and must also read `TT-M7/` and `k8s/` before it can run. Then the pilot, after the
  decision above.

### A18. M7-P5a, A17-8 decided: amendments, and the trials again (2026-11-30)

This takes A17-8's decisions. Each one below amends A10 or A16, and was fixed before the trials
it governs were run. The 8 trial cases of A17-2 then run again, with the same plan and seed, so
that the two sets compare case by case.

- **A18-1. Numbering.** This report takes A18. The freeze after the pilot, which A17-1 made A18,
  becomes A19, and the reading of G-6 becomes A20.
- **A18-2. Exit 2's rule reads what requests see** (amends A10-6, exit 2, as A17-4 applied it).
  The series are the root's p90 latency, workload and error rate. CPU and memory are dropped:
  in A17-5 they passed for 24 of 27 benign changes, so they cannot show that a fault is
  visible. B, F, the band and the 3 minutes running are as in A17-4. A minute with no value
  counts as outside only when the root has no spans in that minute, so that the service served
  nothing, and B had spans in every minute. The same rule is applied to the benign changes, as
  A17-5's control, and is reported beside it.
- **A18-3. Rollouts stop the old pod first** (amends the deployment, A16-6). At bring-up, every
  deployment in the namespace gets `maxSurge: 0` and `maxUnavailable: 1`. This does not change
  the pod template, so nothing restarts. A fault that stops a new pod from serving then leaves
  the service without one. It applies to every deployment, so that the strategy does not
  single out the root. Every rollout, benign or causal, now leaves its service without a pod
  for about 1 to 1.5 minutes, while the new one starts and passes its probe. Those benign
  changes are still not the cause, as A10-7 defines it, but they now have visible effects.
- **A18-4. The memory bar** (amends A10-6, exit 1, and A16-6). The 2 GB minimum stands, and is
  read again on these trials. A18-3 ends the second JVM a rollout used to run, which A17-7 found
  to be the main cost. If a case still falls below 2 GB, the bar becomes: nothing in the
  namespace is killed for memory or evicted, other than the root by its own fault, and spare
  memory stays above 1 GB. The trials report both readings.
- **A18-5. The capture is compressed** (amends A17-6). At the end of a case, `logs.csv` and each
  snapshot in `k8s/` are compressed with gzip. Each case's `case.json` records the size before
  and after. The harness reads both forms. The snapshots stay at one every 30 s.
- **A18-6. Time** (amends A10-13). A case takes about 69 minutes, with its bring-up (A17-6), so
  the scored capture is about 103 h. A10-7's 30 minutes of changes before the fault stay as they
  are.
- **A18-7. The trials again.** The 8 cases of A17-2 ran from 23:25 MST on 2026-11-30 to 07:42 on
  2026-12-01, one after another, with nothing failed or retried. All 47 deployments had
  `maxSurge: 0` and `maxUnavailable: 1` from bring-up on. The memory case's limit was 193Mi, 70 %
  of a working set that was 277 MiB this time.

  **By A18-2's rule, all 8 types are visible, and exit 2 holds.** Seven are visible from the
  fault's own minute. The eighth, the readiness probe, passes only on a fall in latency that is
  not the fault's (A18-8).

  | # | Fault | A18: visible in (onset, min) | A17's data, A18-2's rule | Non-200, A17 → A18 | Min. spare MiB, A17 → A18 |
  |---|---|---|---|---|---|
  | 0 | CPU limit | p90, workload, errors (0) | p90 (4) | 16 → 256 | 1,935 → 2,006 |
  | 1 | memory limit | p90, workload, errors (0) | all three (6) | 133 → 347 | 1,951 → 2,136 |
  | 2 | DB port | p90, workload, errors (0) | not visible | 1 → 383 | 1,316 → 1,819 |
  | 3 | readiness probe | p90 (8) | not visible | 5 → 115 | 1,564 → 1,458 |
  | 4 | replicas 0 | p90, workload, errors (0) | all three (0) | 242 → 290 | 1,784 → 1,564 |
  | 5 | CPU stress | p90 (0) | p90 (0) | 4 → 23 | 1,761 → 1,804 |
  | 6 | network delay | p90 (0) | p90 (0) | 698 → 793 | 1,517 → 1,431 |
  | 7 | packet loss | p90 (0) | p90 (0) | 0 → 17 | 1,841 → 1,787 |

  Each case served about 22,400 to 23,400 requests. A18-3's rollouts raised every case's
  failures, and most in the C cases: each rollout, benign or causal, now leaves its service
  without a pod for a minute or more.
- **A18-8. What the rollouts changed at the root.**
  - **CPU limit and memory limit** now show from the fault's minute, not from minute 4 and 6.
    The service has no pod while the new one starts. The memory-limited pod was then killed
    for memory 9 times.
  - **DB port.** The new pod restarts and never becomes Ready, and there is no old pod to fall
    back on. The service is gone from the fault on, and 295 requests were answered 503.
  - **The readiness probe has no effect on requests.** The new pod never becomes Ready, and
    Kubernetes reports it so. But Train-Ticket's services find each other through Nacos, which
    the pod joins when it starts, whatever its readiness. So the unready pod went on serving,
    with its workload in the band throughout and no errors. Its p90 left the band only from
    minute 8, and downward: from 25–55 ms before the fault, to 12–15 ms for 3 minutes. A freshly started JVM does that after
    any rollout. The rule, as fixed, counts this type visible. Its own signal is only in `k8s/`,
    as the pod's readiness, which A10-6's "metrics or traces" does not name (A18-12).
- **A18-9. The control.** Under A18-2's rule, 7 of the 27 benign changes pass, against 8 of 27
  on A17's data under the same rule. Every one passes on p90 or errors, at the change's own
  minute in 5 of the 7. CPU and memory are no longer read, so a second pod alone does not pass.
- **A18-10. Memory.**
  - **The 2 GB bar holds in 1 case of 8.** The minima were 1,431 to 2,136 MiB, 1,751 on
    average, against 1,709 in A17. So by A18-4, the fallback is the bar.
  - **The fallback holds in all 8.** Nothing in the namespace was killed for memory, other
    than the root in the memory case by its own fault. Nothing was evicted, and spare memory
    stayed above 1,431 MiB.
  - **A17-7 was wrong about the cause.** A18-3 ended the second JVM a rollout ran, yet the
    average minimum rose only 42 MiB. In 6 of the 8 cases, the minimum came at the case's end,
    between minutes 43 and 50 of the 50, as in A17. It is the decline over the case that sets
    the minimum, not the rollouts.
  - **The gap from A16 is there from the start.** Spare memory at Ready was 4,007 to 4,329 MiB,
    against 5,420 when A16's hour began. The reset does not touch `obs`. Jaeger had run 33 h by
    the end, so each case starts with its store full, which A16-4 measured at 516 MiB.
    Chaos Mesh takes about 70 MiB. The other 0.5 to 0.8 GB is not accounted for.
- **A18-11. Capture: time and size.**
  - **Time.** Unchanged: 3,725 to 3,734 s of capture, after a bring-up of 394 to 402 s.
  - **Size.** 645 to 738 MB a case before compression, and 92 to 108 MB after, 101 MB on
    average. So 90 cases take about 9.1 GB. gzip shrank `logs.csv` about 10 times, to 38 to
    47 MB, and `k8s/` about 30 times, to 7 MB. `traces.csv`, at 46 to 54 MB, is now about half
    of each case, uncompressed.
- **A18-12. Still to do.**
  - **The readiness probe.** Keep it, as the rule says, or drop it, as its signal at the root
    is not its own (A18-8). Keeping it also asks whether `k8s/` is "captured metrics" in
    A10-6's sense. Either way, the dropping is decided before the pilot. Decided in A18-13.
  - **Exit 3,** the leakage check on these 8 cases. The harness must first read `TT-M7/`,
    `k8s/`, and the compressed files.
  - Then the pilot.
- **A18-13. The readiness probe is dropped** (amends A10-7, by A10-6's exit 2; decided
  2026-12-01, before the pilot). Its fault never reaches a request on Train-Ticket, because
  Nacos routes to a pod whatever its readiness (A18-8). The rule's pass came from a fresh JVM's
  latency, which any rollout gives. A fault the agent can see only in `k8s/` is not what exit 2
  asks for.
  - **The C cases stay 60, as 4 types × 15:** CPU limit, memory limit, the DB port, and
    replicas 0. G-6 reads the 60 C cases (A10-11), so its count is unchanged. The D cases stay
    30, as 3 types × 10, and the total stays 90.
  - **The pilot** stays 4 C and 2 D (A10-13), drawn from the 4 C types.
  - **The probe stays a benign effect.** A rollout's readiness wait is part of every change
    under A18-3, so the agent still sees pods that are not Ready.

### A19. M7-P5a, exit 3: the leakage check on the trial cases (2026-12-01)

This runs A10-6's third exit on A18-7's 8 trial cases. The harness first had to read them: it
now reads `TT-M7/`, the compressed files of A18-5, and `k8s/`, which A10-2's change path turns
into change units for the `changes` tool. **Exit 3 holds: no tool result leaks the root cause,
and the causal change is in every C case's changes.** The agent cannot call `changes` yet; that,
and the answer's `change` field (A10-3), come before the pilot.

- **A19-1. Numbering.** This report takes A19. The freeze after the pilot, which A18-1 made A19,
  becomes A20, and the reading of G-6 becomes A21.
- **A19-2. What the harness reads** (`examples/ge_m7/k8s.rs`, `case.rs`).
  - **Compressed files.** `logs.csv.gz` and the `k8s/*.json.gz` snapshots are read through the
    system's `gzip -dc`, so the harness takes no new dependency.
  - **The changes.** Each snapshot is read by `k8s/1` under the built-in profiles
    `k8s-deployments/1`, `k8s-services/1` and `k8s-pods/1`, and recorded after the same object's
    previous snapshot by `smysl::tel::snapshot::record`, as A10-2 says. The first snapshot of an
    object is its baseline. The diff's `x.tel/change` and `x.tel/recreate` units are the changes.
  - **The tool.** `changes(from, to)` lists them in a window, one line each: an id, the second,
    the object, the op, the pointer, and from → to. Like every tool's result, it is
    anonymised. Kubernetes names join words with `-`, so the rule for this text also renames
    any run of `-` or `_` segments that spells a service, and the leak rule matches the same
    way. The logs keep §5.2's rule.
  - **A case's length.** A trial case is about 50 minutes, not RE2's fixed length, so the
    windows read the case's own length, from `t0` to its last metric.
- **A19-3. The check.** `check-data --data DIR --systems TT-M7` runs §5.2's check over every
  tool's result, the changes over the whole case included, and adds A10-4's:
  - no result holds a fault type's name (`cpu-limit`, `mem-limit`, `db-port`, `probe`,
    `replicas-0`, `stress-cpu`, `net-delay`, `net-loss`), the injection tool's (`stress-ng`,
    `netem`, any token with `chaos`), or the trials' namespace (`m7-trial`);
  - no snapshot in `k8s/` holds the word `chaos`, so no Chaos Mesh object was captured.
- **A19-4. Results.** **Leaks: 0**, over all 8 cases, and no fault word or Chaos Mesh object.
  Each case had 93 to 95 snapshots and 5 to 12 changes.

  | # | Fault | Changes | On the root, within a minute before to two after the fault |
  |---|---|---|---|
  | 0 | CPU limit | 9 | `resources/limits/cpu` replaced; the revision annotation |
  | 1 | memory limit | 8 | `resources/limits/memory` and `requests/memory` replaced; the revision annotation |
  | 2 | DB port | 6 | `env/FOOD_MYSQL_PORT` added; the revision annotation |
  | 3 | readiness probe | 10 | `readinessProbe/tcpSocket/port` replaced; the revision annotation |
  | 4 | replicas 0 | 8 | `/spec/replicas` replaced |
  | 5 | CPU stress | 8 | none |
  | 6 | network delay | 12 | none |
  | 7 | packet loss | 5 | none |

  - **The causal change is evidence, not a label** (A10-4). In every C case it names its object
    and pointer, as a benign change does. Every rollout, benign or causal, also moves the
    deployment's revision annotation, so that does not single out the cause.
  - **No D case has a change on the root.** The Chaos Mesh fault leaves no change, as A10-7
    intends.
  - **Residue.** Tokens that keep part of a root's name without spelling it: `foodsearch` (8
    results), `food_order` (2), `food_svc-51`, `svc-46_food_store`, `train_food`, and
    `train_food_list` (1 each), all in the two cases whose root has `food` in its name. They
    are words of Train-Ticket's own, or an anonymised name beside one. As with RE2's in A1-2,
    they are not leaks under §5.2.
- **A19-5. Still to do, before the pilot.**
  - **The agent and `changes`.** The tool enters the agent's tool list, schema and system
    prompt, and the answer gains A10-3's `change` field. The prompt states the case's own
    length.
  - Then the pilot, 4 C and 2 D cases (A18-13), and A20's freeze.
- **A19-6. Before the pilot** (added 2026-12-01, before any pilot case was captured).
  - **The agent.** A case with changes gets the `changes` tool, the answer's `change` field
    (`"<id>"` or null), and two sentences on them in the prompt, as A10-10 allows. The prompt
    states the case's own length. A case without changes, RE2's, gets the prompt and schema
    M7-P1 to M7-P4 ran.
  - **What G-6 counts as the causal change.** The changes to the root's own object from a
    minute before the injection to two after, other than under `/metadata/`, since every
    rollout moves the revision annotation. One fault can be more than one unit, such as the
    memory limit and its request, and naming any of them names it. G-13 counts any `change`
    that is not null.
  - **The cases** (A10-8). `fixtures/ge_m7/testbed-cases.txt` lists the 90 scored cases, seeded
    20261128, and `testbed-pilot.txt` the pilot's 6, seeded 20261201 apart from them, as M7-P2's
    pilot was apart from the sample. `examples/ge_m7/testbed/plan.py` writes both. The DB port's
    roots come from the 21 reached services with a MySQL secret.

### A20. M7-P5b, the pilot, and the freeze for M7-P5c (2026-12-02, frozen)

The pilot ran `fixtures/ge_m7/testbed-pilot.txt`'s 6 cases (A19-6): 4 C, one per type, and 2
D. It found a library bug, a prompt gap and two scoring gaps, and they are fixed below. With the
fixes, the agent names the causal change in 3 or 4 of the 4 C cases. But (a) and (b) name the
same change in all but one case, so G-6 is likely to read near 0. The pilot also suggests the
question G-6 does not ask, which is whether the change data helps at all: without it, the agent
put the root first in none of the C cases, and with it in all 4. A20 adds arm (f) and gate G-15
for that question, and freezes the scored run.

- **A20-1. Numbering.** This report and the freeze take A20, and the reading of G-6 and G-15
  takes A21.
- **A20-2. The capture.** The 6 cases ran from 17:20 to 23:33 MST on 2026-12-01, by
  `examples/ge_m7/testbed/pilot.sh`, with nothing failed or retried.
  - **Time.** Each case took 3,719 to 3,733 s, after a bring-up of 387 to 401 s.
  - **Size.** 75 to 105 MiB a case after gzip. The DB-port case is the 75: its root serves
    nothing after the fault.
  - **Memory.** The lowest spare memory was 1,406 to 2,181 MiB. Nothing was killed or evicted,
    so A18-4's bar holds.
  - **Leakage** (A19-3): no leaks, fault words, Chaos Mesh objects or residue. Each C case's
    change is among its 3 to 10 changes.

  | # | Kind | Fault | Root | Changes |
  |---|---|---|---|---|
  | 0 | C | CPU limit, 500m → 100m | ts-rebook-service | 7 |
  | 1 | C | memory limit, 189Mi, 70 % of 270 MiB | ts-execute-service | 10 |
  | 2 | C | DB port, `SECURITY_MYSQL_PORT=3307` | ts-security-service | 10 |
  | 3 | C | replicas 0 | ts-consign-service | 3 |
  | 4 | D | CPU stress | ts-train-food-service | 3 |
  | 5 | D | packet loss, 30 % | ts-inside-payment-service | 6 |
- **A20-3. A library bug: gists in wide scripts.** `smysl::schemas::tel::gist_of` cut a gist at
  64 characters. But `check` measures tokens as UTF-8 bytes over 4, and Train-Ticket's log
  templates hold Chinese, at 3 bytes a character. So a template's gist could reach 32 tokens,
  and (b)'s ledger refused the batch (`SMY-E022`). RE2's logs are ASCII and never reached it.
  `gist_of` now also cuts at 120 bytes, which is 30 tokens. An ASCII gist is unchanged. The
  first run stopped on it, and every run below is on the fixed library.
- **A20-4. Run 1: A19-6's harness.** Arms (a), (b) and (c), at temperature 0.
  - **No causal change named.** (a) and (b) named it in 0 of the 4 C cases.
  - **The agent seldom used the tool.** It called `changes` in 1 of the 4 C cases in (a) and
    2 in (b).
  - **Where it did, it saw the change and passed it over.** On the CPU-limit case, (b) wrote a
    hypothesis that the cut from 500m to 100m was the cause. It cited the change's fields
    (`op`, `old`, `new`) as `quotes`, and rule TQ failed them, since a change holds no number
    to quote. The agent read that as weak support and answered with another service.
  - **Root accuracy was low.** The root was first in 1 of 6 runs in each arm. (c) had it in
    its top 3 in 5 of 6.
- **A20-5. The prompt's third sentence** (amends A10-10). The `changes` line gains one
  sentence: "To rest a hypothesis on a change, put the change's id in `grounds`: `quotes` are
  only for numbers from window, compare, logs or traces." Only a case with changes sees it.
  A10-10 allows the pilot to change the sentences on the tool.
- **A20-6. What G-6 counts as the causal change** (amends A19-6). The causal change is every
  change unit on the root's own object from a minute before the injection to two after, now
  including `/metadata/`. Run 2, with A20-5's sentence, named the root's own rollout at the
  injection in all 4 C cases in both arms. In 2 of them the agent picked the rollout's revision
  annotation, not the field that set the fault. That annotation is the same rollout, on the same
  object and at the same snapshot, so it now counts as the cause. A benign rollout's annotation
  is still on another object or at another time, so it counts as a wrong change.
- **A20-7. A change's values in `quotes` are misfiled, not fabricated** (amends §5.4). With
  A20-5's sentence, the agent still sometimes quoted a change's `old` or `new`. In run 2 that
  made 5 of (a)'s 13 claims "fabricated", and 4 of (b)'s 10. Those values are real, but they are
  in the wrong place. A quote of a change unit whose value is one the tool showed for that change
  (its second, op, field, old or new value) is now **misfiled**. A misfiled quote is not a claim,
  not a fabrication, and not in TQ's precision or recall, and it is reported apart. Any other
  value quoted against a change is fabricated, as before.
- **A20-8. Run 3: the frozen harness.** Arms (a), (b) and (f) (A20-9), with A20-5 to A20-7.

  | Arm | Root first, C (4) | Root first, D (2) | Root in top 3 (6) | Causal change, C | A change named, D | Claims | Fabricated | Misfiled | Forced |
  |---|---|---|---|---|---|---|---|---|---|
  | (a) | 4 | 1 | 5 | 3 | 1 | 6 | 0 | 3 | 0 |
  | (b) | 4 | 0 | 4 | 4 | 1 | 6 | 0 | 4 | 0 |
  | (f) | 0 | 2 | 3 | — | — | 18 | 2 | 0 | 0 |
  | (c), run 1 | 0 | 0 | 5 | — | — | — | — | — | — |

  - **Protocol failures: none,** in all 42 agent runs of the three runs.
  - **With the change tool, the root came first in every C case.** Without it, (f), in none.
    (f) did better on the D cases, 2 of 2, against (a)'s 1 and (b)'s 0. In one D case both (a)
    and (b) blamed a benign rollout from 7 minutes before the alert, on another service.
  - **(a) and (b) chose alike.** They named the same change in 5 of 6 cases. On the DB-port
    case, (a) named a benign change and (b) named the causal one.
  - **Temperature 0 does not repeat.** In runs 2 and 3, (a)'s prompt was the same, yet on the
    DB-port case it named the causal change in run 2 and a benign one in run 3. As A4-10 found,
    replaying one order does not show the spread, and the scored run does not measure it.
- **A20-9. Arm (f)** (amends A10-10). Arm (f) is (a) without the `changes` tool and without the
  answer's `change`. Its prompt is A10-10's, less the `changes` line and the `change` field.
  Everything else is (a)'s. It asks what A10-12 sets aside: whether the change data helps the
  agent at all. (f) names no change by construction, so it is not in G-6 or G-13.
- **A20-10. Gates for M7-P5c** (amends A10-11). Intervals as A10-11: paired by case, 10,000
  case-resampled draws, seed 20261128.

  | Gate | Statement | Fails means |
  |---|---|---|
  | **G-6** | As A10-11, with the causal change of A20-6 | As A10-11 |
  | **G-13** | As A10-11 | As A10-11 |
  | **G-14** | Protocol failures ≤ 2 % of agent runs: at most 5 of 270, over (a), (b) and (f) | As G-8 |
  | **G-15** (the change data) | On the 60 C cases, (a) − (f) in the rate at which the root is first (AC@1): the lower end is above 0. It counts only if G-14 holds | The `changes` tool does not help an agent find the root service when a change caused the fault. The case for change units in an investigation then rests on G-6 alone |

  Reported, not gated:
  - (a) − (f) in AC@1 on the 30 D cases, since the pilot suggests that the change data can
    cost accuracy when no change is the cause;
  - (b) − (f) on the C cases, and AC@1, AC@3 and AC@5 per arm and kind;
  - everything A10-11 reports, with misfiled quotes counted apart (A20-7).
- **A20-11. The freeze.** The commit that records this text is the one M7-P5c runs at.
  - **Cases.** `fixtures/ge_m7/testbed-cases.txt`, captured in its listed order by
    `examples/ge_m7/testbed/case.py`, on the cluster, images and capture stack of A16 to A18.
    A case that fails is captured once more from its start. A case that fails twice is
    reported, and is left out of every gate.
  - **Leakage.** `check-data --systems TT-M7` runs over all 90 before any agent run. A leak
    stops the stage.
  - **The run.** `qwen2.5:14b-instruct` through Ollama, 25 steps, the forced answer, a 32,768
    token context, and arms (a), (b), (c) and (f), in that order for each case, in the listed
    order of the cases.
  - **Cost.** About 103 h of capture (A18-6), then 270 agent runs at about 95 s each, about 7 h.
    Nothing is spent.

### A21. M7-P5c: the capture, the cut, and the reading of G-6 and G-15 (2026-12-07)

The 90 cases were captured at A20's commit. The leakage check then stopped the stage (A20-11):
the harness's own cuts made the root's name. A21-1 fixes them before any agent run, and the
runs take the commit that records it. The run is A21-3, and the reading A21-4 to A21-6.

- **A21-1. The cut** (amends A20-11's harness). `check-data` found 7 leaks, one in each
  ts-order-service case, and none of them is in the data.
  - **The logs tool.** It showed a template's first 160 characters, cut inside a token.
    Hibernate's `select order0_.id as <*> order0_.account_id …` came out ending in a bare
    `order`, a spelling of ts-order-service, made after the renaming ran (`order0_` is not
    one, by §5.2's rule).
  - **The `changes` tool.** Its header said `the first 10, in time order`. It said so in every
    case, so it named nothing, but `order` is a spelling all the same. It now says `earliest
    first`. The check stops at a case's first leak, which is why this one showed only after
    the first was fixed.
  - **The fix.** Both the template cut and the result cap (`CAP`) now end at a token boundary,
    dropping the token they would split (`case::cut_whole`). A test cuts the template above at
    every length and finds no leak.
  - **The freeze.** As A20-11 says, with the harness at the commit that records this item.
    `check-data` runs over all 90 again before any agent run.
- **A21-2. The capture.** All 90 cases by `examples/ge_m7/testbed/case.py`, 2026-12-02 to
  2026-12-07, at 3,702 to 3,733 s each, with 0 capture errors. Spare memory's minimum was
  285 MiB, in case 60, and fell below 1 GiB in 51 of the 90, on every fault type; no case
  failed by it.
  - **An outage, not a failure.** At 00:00 MST on 2026-12-03, the machine's cleanup of
    `/private/tmp` removed the testbed's files older than about 3 days, among them the
    kubeconfig, `load.py` and the load generator's clone. Cases 14 to 89 then failed in
    bring-up within seconds, each twice. Nothing was captured, so none of them counts as a
    failed case. The files were restored from the commit, from the cluster and from
    `train-ticket-auto-query` at `9d5bc2d` again, and the capture resumed from case 14.
    The runner now refreshes the files' times before each case, and stops when two cases in
    a row fail.
  - **The load's flows.** Train-Ticket's booking flows, the ones through contacts, stop at
    16:00 UTC, midnight in its Beijing time, and do not come back until the next reset. Three
    cases spanned that minute: 36 lost the flows for its whole hour, 59 from 22 minutes before
    its fault, and 82 from 12 minutes before. Their faults then fell where no load went, so
    the case is not the one the script describes, and A20-11's rule for a failed case is
    read to cover it. A case's load is now checked: contacts takes at least 300 requests
    before the fault, at least 20 in its last 5 minutes, and cancel at least 150
    (`testbed/health.py`). Cases 36, 59 and 82 failed it and were captured once more, away
    from 16:00 UTC, and passed. All 90 pass it.
  - **Flows that stop at the fault** (8 cases, among them the route, train and basic
    services' C faults) are the fault: those services are on the flows' path.
- **A21-3. The run.** `check-data` over all 90 at A21-1's commit: 0 leaks. Then 360 runs, the
  90 cases in their listed order and arms (a), (b), (c) and (f) in that order for each,
  2026-12-07 09:24 to 17:36 MST. The agent arms took 90.5, 78.1 and 103.5 s a run, (a), (b)
  and (f); about 6.8 h in all, against A20-11's 7. No case failed, so every gate reads all 90.
- **A21-4. The gates.** Intervals as A20-10: paired by case, 10,000 draws, seed 20261128, the
  2.5th and 97.5th percentiles.

  | Gate | Rates | Difference [95 %] | Reading |
  |---|---|---|---|
  | **G-14** | 1 of 270 runs: (f), one reply that did not parse | | Holds |
  | **G-15** | AC@1 on C: (a) 0.817, (f) 0.017 | (a) − (f) +0.800 [+0.683, +0.900] | **Passes** |
  | **G-13** | Any change named on D: (b) 0.067, (a) 0.133 | (b) − (a) −0.067 [−0.233, +0.100] | **Not met**: the upper end is +0.10, not below it |
  | **G-6** | The causal change on C: (b) 0.717, (a) 0.833 | (b) − (a) −0.117 [−0.233, 0.000] | **Fails** |

  - **G-15.** The change data is what finds the root. With the `changes` tool, (a) put the root
    first in 49 of the 60 C cases; without it, (f) did so in 1. The pilot's 4 of 4 against 0
    of 4 holds at scale.
  - **G-13** is missed at the interval's grain, not by blame. On 30 cases a difference moves in
    steps of 1/30, and +0.10 is three of them: 2.7 % of the draws reach it. (b) named a change
    in 2 D cases and (a) in 4, so (b) blames less, not more. A10-11 reads G-6 as no pass when
    G-13 fails; here that changes nothing, because G-6 fails on its own interval.
  - **G-6** fails. (b) named the causal change less often than (a), not more: 43 of 60 against
    50. Change units in the ledger do not help the agent find the change that caused a fault.
    As A10-11 says, D-T12 is closed as tested and not supported, and SMYSL-3's change path
    stands on its own uses (TL-P2), not on GE-M7.
- **A21-5. Reported, not gated.**
  - **AC@1, AC@3 and AC@5** of the root service:

    | Arm | C: @1 | @3 | @5 | D: @1 | @3 | @5 |
    |---|---|---|---|---|---|---|
    | (a) | 0.817 | 0.833 | 0.833 | 0.033 | 0.133 | 0.133 |
    | (b) | 0.650 | 0.667 | 0.667 | 0.033 | 0.033 | 0.033 |
    | (c) BARO | 0.100 | 0.333 | 0.667 | 0.200 | 0.900 | 0.967 |
    | (f) | 0.017 | 0.033 | 0.033 | 0.133 | 0.167 | 0.167 |

  - **The ledger costs accuracy here.** On C, (b) − (a) in AC@1 is −0.167 [−0.283, −0.050]; on
    D, 0.000 [−0.100, +0.100]. (b) stops sooner (16.0 steps against 18.6) and loses most on
    replicas-0 (8 of 15 against 14) and db-port (9 against 12). (b) − (f) on C is +0.633
    [+0.517, +0.750]: with the ledger, the change data still helps.
  - **The change data on D.** (a) − (f) in AC@1 is −0.100 [−0.233, 0.000]: the pilot's hint
    that the change data costs accuracy when no change is the cause, not shown and not ruled
    out.
  - **The agent and the D faults.** Every agent arm put the root first in at most 4 of the 30
    D cases (network delay, loss and CPU stress), where BARO has it in its top 3 in 27. The
    agent finds the root from the change; without one it seldom does.
  - **Naming the causal change at all.** (a) in its answer in 50 of 60 C cases, in grounds in
    51, and any change in 52; (b) 43, 45 and 45.
  - **Fabrication, G-1's fourth sample.** Tolerant: (a) 8 of 194 claims (0.041), (b) 11 of 168
    (0.065), (b) − (a) +0.024 [−0.056, +0.102]. Strict: 0.046 and 0.065, +0.019 [−0.061,
    +0.097]. As in §11's samples, the ledger's TQ does not lower the rate. (f): 7 of 297 (0.024).
  - **TQ in (b).** 176 quotes; 15 W606s, all fabrications by the oracle, and none missed:
    precision and recall 1.000.
  - **Misfiled quotes** (A20-7): (a) 71, (b) 14, (f) 0. **Forced answers:** (a) 11, (b) 8,
    (f) 15.
- **A21-6. What M7-P5 says.** The question GE-M7 asked of this testbed, whether change units in
  the ledger help an agent find a change that caused a fault, is answered no (G-6). The question
  the pilot added, whether the change data helps at all, is answered yes, and by a wide margin
  (G-15): on a fault that follows a change, the `changes` tool is the difference between finding
  the root and not. What helps is the change data in the agent's hands, not the ledger around it,
  and the ledger here costs accuracy on the C cases. D-T12's result lands in SMYSL-3 as an
  amendment.

## 12. R1 (2026-11-25)

R1 read the draft against `dev/1.22.0` at `9084112`. What held: the ledger builders
(`investigate::{open, hypothesis, consulted, during, explains, view}`) are what §8 names, and
`hypothesis` takes quotes as `<uid>#<field>=<value>`; rule TQ is `rule_tq_violations` in
`smysl-core`, read by `smysl check` as `SMY-W606`, a canonical-text equality, as §11.4 of SMYSL-3
says; `Request` carries a message list, so a multi-turn loop needs no new API; the Ollama and
Anthropic mappings exist; `AgentId` accepts `model:<provider>/<name>`; `oko_ledger`'s check found
605 fabricated quotes and raised 605 `SMY-W606` (CHANGELOG, 1.17); `snapshot.rs` and `diff.rs`
are the change path M7-T needs. What did not hold, each fixed in the body:

- **R1-1. Window fields.** An exact window (`tel-window/exact/1`) holds `count`, `min`, `max`,
  `sum`, `mean`, `first`, `last`, and no quantile. Quantiles are only in a sketched window
  (`tel-window/ddsketch/1`, `derived` by rule TW, relative accuracy `alpha`), whose default ranks
  are 0.5, 0.9, 0.95, 0.99, so the draft's `q[2]` was p95, not p99. `window` now materialises
  both units and asks for `qs` 0.5, 0.9, 0.99; the oracle matches a quantile within `alpha` of the
  exact order statistic (§4.2, §5.4).
- **R1-2. BARO's parameters.** `baro::Params::new` gives an hour before and ten minutes after,
  and the top five series. GE-I3 does not run BARO (GE-M6 does); its six-minute windows are the
  ones meant. Arm (c) now sets both windows and ranks every series, and answers with five
  distinct services (§4.1).
- **R1-3. Traces.** `trace::materialise` makes the span units of one trace by id. There is no
  per-operation unit, and the tree has no reader for RCAEval's traces file. The `traces` tool now
  writes each operation's span durations as a series and windows it, so its numbers are window
  quotes like any other. Whether RE2 has a traces file for all three systems, and its columns,
  is read at M7-P1 when the data is downloaded again; a system without one has no `traces` tool,
  in every arm (§4.2, §8).
- **R1-4. No seed.** `Request` has no seed and the Ollama mapping sends none. Dropped rather than
  added: a field on a public, `non_exhaustive` struct is additive, but this RFC changes no API,
  and temperature 0 is greedy. G-5 measures the rest (§4.4).
- **R1-5. Who writes the quote.** The draft did not say. If the harness turned a claim's series
  and window into a quote, it would cite the right unit by construction and TQ would agree with
  the oracle on everything but spelling. The agent writes the id; the claim carries it (§4.3).
- **R1-6. Spelling.** TQ compares canonical text. Tools print canonical text in every arm, so
  the only spelling failures left are the agent's own (§4.2).
- **R1-7. Leakage by variant.** Exact-token renaming misses the spellings services have in their
  own logs and traces (§5.2).
- **R1-8. Context.** The Ollama mapping sends the configured `context_window` as `num_ctx`; the
  provider configuration's built-in default is 4096. A transcript longer than it is truncated by
  Ollama without an error. The loop sets 32768 and ends a step that would not fit (§4.4).

**§10's questions:**

- **Q-1, rounding.** Both rules, for different things. The oracle is tolerant: a correct rounding
  is not a fabrication, and G-1 is read on that, so that (b), which W606 teaches the canonical
  spelling, is not credited against (a), which nothing teaches. TQ stays strict, as SMYSL-3 §11.4
  says. G-2 counts a W606 on a correct rounding as a false positive, because that is what it is
  to an agent. Strict rates are reported beside the tolerant ones (§5.4, §6).
- **Q-2, (b′).** Not in M7-P3. If G-1 passes, (b′), ledger without feedback, runs on the same 90
  cases as a follow-up, pre-registered here, so a pass can say which of the two did it. If G-1
  fails, (b′) cannot rescue it and is not run.
- **Q-3, protocol.** Kept: above 20 % protocol failures in the pilot stops M7-P3. A protocol
  failure is a reply that does not parse against the step schema, an unknown tool or argument,
  a step over the context window, or the step budget spent without `answer`. The step schema
  names the tools as an enum and Ollama enforces it, so most of these should be budget and
  context failures; the pilot says.
- **Q-4, caps.** 2,000 characters per tool result, the lists as §4.2 gives them (logs 20, traces
  10), the same in every arm. The pilot reports how often a cap cut a result and may raise it
  before the freeze.
- **Q-5, the alert.** One: the injection minute. G-1 is about what reaches an answer, not about
  detection, and a late or missing alert adds variance G-5 would have to absorb. A detector's
  alert is a follow-up.
- **Q-6, API.** None needed. Exact and sketched windows are materialised through the public
  `evidence` API from an in-memory substrate, as `examples/ge_m9` does; log templates through
  `logs::materialise` once `logs.csv` rows are recorded as CloudEvents; the ledger through
  `investigate` and a commit as `oko_ledger` does.
- **Q-7, hosted.** As read: one hosted model over arms (a) and (b), reported apart.

**What R1 leaves for M7-P1:** the traces file (R1-3), the variant lists (R1-7), and the RE2 file
list per system, all of which need the download, which needs approval.

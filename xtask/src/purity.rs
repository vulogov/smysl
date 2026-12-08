//! `xtask check-purity` - enforces rules A and B (§14).
//!
//! Three checks. The first two are rule B, and either alone is escapable:
//!
//! 1. **Dependency graph.** `cargo tree --no-default-features` for the facade must not
//!    contain an async runtime, an HTTP client, an argument parser, or a TUI library.
//!    This is rule B stated as a fact about the build, not an intention. Each pure crate is
//!    checked on its own as well, and for the runtime and socket crates at `--all-features`
//!    too — see `NEVER` and `NOT_IN_THE_CORE`, which 1.10 split apart because one list was
//!    carrying two different claims and only the weaker of the two was being enforced.
//! 2. **Source grep.** The pure crates must not name a runtime or a socket, even
//!    transitively through a dependency they could add later. A dependency check alone
//!    would pass a crate that spawned threads and opened sockets by hand.
//! 3. **Rule A.** The CLI may not reach past the facade. See `RULE_A_EXEMPT_FILES` below.
//!
//! Until 0.13 this file claimed rules A and B in its first line and checked only B. Rule A
//! was the older claim of the two — `src/lib.rs` states it, and the manual restates it as a
//! fact already verified — and it was the one nothing tested. It was also false when the
//! check was finally written, which is the argument for writing it.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Crates a pure crate must not link **under any feature combination**.
///
/// Rule B is "the library stays synchronous and offline", and a claim of that shape is not
/// true at default features and false behind a flag: an offline library is offline however it
/// is configured. So this set is checked at `--all-features` as well, which is what the single
/// list below did not do — a pure crate could have put `tokio` behind a non-default feature and
/// the gate would have passed it. `clap`, `ratatui` and `crossterm` are here for the adjacent
/// claim that the library is not a front end; a library that grew an argument parser behind a
/// feature would have the same problem.
const NEVER: &[&str] = &[
    "tokio",
    "ureq",
    "clap",
    "ratatui",
    "crossterm",
    "reqwest",
    "hyper",
    "async-std",
    "smol",
    "rustls",
];

/// Crates that must not be in a pure crate's **default** tree, but may be reached through a
/// named non-default feature — with the reason, and the feature that is allowed to pull them.
///
/// `serde_json` sat in the single list beside `tokio` for releases, and the two are not the
/// same claim. It links no runtime, opens no socket, reads no clock and is deterministic; its
/// `rust-version` is 1.71, below this workspace's base. What keeping it out buys is a pure core
/// with no serde stack in it, which is worth having and is not rule B.
///
/// SMYSL-2.4 OQ-37 is what forced the distinction. The alternative was a strict-JSON mode of
/// `smysl-core`'s HJSON parser, so that `json/1` and `telegram/1` could stay inside the gate;
/// measured against the inputs a JSON reader meets, that is new code rather than a narrowing,
/// and it is new code in the place where untrusted bytes arrive. The answer is `serde_json`
/// behind `reader-json`, and this list is where that answer is written down.
/// The three that arrived with TX-P1 step 3 are the readers' parsers, and each was measured
/// before it was adopted rather than after: `quick-xml` 0.41.0 is MIT and declares 1.79,
/// `pulldown-cmark` 0.13.4 is MIT and declares 1.71.1, `serde` and `serde_json` declare 1.71 —
/// all below this workspace's 1.85 base, so none of them raises a floor. (0.42 of `quick-xml`
/// declares 1.86 and is therefore **not** the pinned version: an XML parser is not a reason to
/// move the pure tier.) All four are pinned with `=` in the workspace manifest, because a
/// reader's output is a corpus's identity and a parser that changed its mind between patch
/// releases would change every tid taken with it.
const NOT_IN_THE_CORE: &[(&str, &str)] = &[
    (
        "serde_json",
        "only through a `reader-*` feature of `smysl-text` (SMYSL-2.4 OQ-37)",
    ),
    (
        "serde",
        "only through `reader-json` of `smysl-text`: `serde_json`'s own seam",
    ),
    (
        "quick-xml",
        "only through `reader-osis` and `reader-zefania` of `smysl-text`",
    ),
    ("pulldown-cmark", "only through `reader-md` of `smysl-text`"),
    // OTLP's protobuf encoding (RFC SMYSL-3 §20.1, TL-P3 step 3). `prost` 0.14.4 declares
    // rustc 1.85, the base, and brings `bytes` and its derive; with the messages declared in
    // `smysl-tel` there is no `opentelemetry-proto`, which would have linked an SDK.
    ("prost", "only through `reader-otlp` of `smysl-tel`"),
    // A Slack export is an archive, and TX-P2 step 2 is where that stopped being a plan. Both
    // are here for the reason the parsers are: a reader's dependency is recorded against the
    // reader, and a later edit that made `reader-slack` a default feature would put a zip
    // parser and an inflater in the pure core's default tree — which is a decision about every
    // pure crate, and this is where it would have to be argued.
    //
    // Measured before adoption, like the others: `zip` 4.3.0 (not 9.0.0, which declares rustc
    // 1.88 against this tier's 1.85), eleven crates, no `cc`, and the highest floor in the tree
    // is `hashbrown` 0.17's 1.85 — exactly the base.
    ("zip", "only through `reader-slack` of `smysl-text`"),
    (
        "flate2",
        "only through `reader-slack` of `smysl-text`: the deflate backend `zip` does not name",
    ),
    // The four that `lingua` brings, each naming a different thing a pure crate's default
    // tree should not contain. None of them is on `NEVER`: threads and randomness are not a
    // runtime or a socket, and rule B is about the network. What they are is a claim — "the
    // library layer is a function of its arguments" — and a crate that linked them in every
    // build would have stopped making it. Permitted through `detect`, which exists for this.
    (
        "rayon",
        "only through `detect` of `smysl-text`: `lingua`'s parallel path",
    ),
    (
        "getrandom",
        "only through `detect` of `smysl-text` (under `lingua`) and the facade's own `text` \
         feature, which mints a pseudonym key — the library layer cannot invent a secret",
    ),
    (
        "wasm-bindgen",
        "only through `detect` of `smysl-text`: `lingua`'s browser target",
    ),
    (
        "futures-util",
        "only through `detect` of `smysl-text`, transitively under `lingua`",
    ),
    // The substrate index's backing store (SMYSL-2.4 §3.8). Here rather than on `NEVER`
    // because an embedded key-value file is neither a runtime nor a network: redb is
    // synchronous, offline, and its only normal dependency on Linux and macOS is `libc`. What
    // it is, is a *database* in a tier whose claim is that every operation is a function of its
    // arguments — so it is permitted where the index needs it and nowhere by default, and a
    // later edit that made `substrate-redb` a default feature would have to be argued here.
    //
    // Measured before adoption, like the others: redb 2.6.4 (not 4.3.0, which declares rustc
    // 1.90, nor 3.0/4.0 at 1.89) declares **1.85** — exactly this tier's base — and brings one
    // crate. The workspace manifest's pin records why the version is the one it is.
    (
        "redb",
        "only through `substrate-redb` of `smysl-text` (SMYSL-2.4 §3.8) and `store-redb` of \
         `smysl-graph` (SMYSL-2.8 §3.5)",
    ),
];

/// The pure crates. Every operation they expose is a bit-reproducible function of its
/// inputs (rule D), so none of them may reach the network or link a runtime.
const PURE_CRATES: &[&str] = &[
    "smysl-core",
    "smysl-graph",
    "smysl-check",
    "smysl-pack",
    "smysl-thread",
    "smysl-render",
    // Retrieval is pure because its default engine is: BM25 with `default-features = false`
    // brings in one transitive crate and no runtime. That is a claim worth enforcing rather
    // than asserting — a semantic backend added later would break it the moment it landed,
    // which is exactly when someone should have to think about it.
    "smysl-retrieve",
    // The library layer (SMYSL-2.4 §4.5, OQ-37). `default = []`, so its default tree has no
    // serde stack, and the readers that need one arrive each behind its own `reader-*`
    // feature — outside the default tree and inside the `--all-features` one, which is why
    // this list is now checked against both. Registered in TX-P1 step 2 rather than step 6,
    // where the plan put it: the readers land in step 3, and a gate that arrives after the
    // code it is meant to constrain is a gate that has to be argued with instead of obeyed.
    "smysl-text",
    // The query language (SMYSL-2.9, TX-P6 step 1). `default = []`, and at step 1 one
    // dependency — `smysl-core`, for spans and diagnostics — on the reasoning that a grammar
    // which reads a store would not be a grammar. Registered with the crate rather than at the
    // end of the phase, because the list is cheapest to obey before anything has been added
    // that breaks it.
    //
    // **Step 2 added `smysl-graph`**, and the sentence above is why that is worth a line rather
    // than a silent edit: the crate is no longer only a grammar. SMYSL-2.5 §4.1 always had it
    // holding `plan.rs` and `ports.rs` too, and phase 3 of the planner resolves `from` against
    // a store. `smysl-graph` is itself on this list, so the pure tree gains no runtime — what
    // changed is the crate's job, not its purity.
    "smysl-query",
    // Measures (SMYSL-2.6, TX-P8 M1). A measure's result is a unit whose uid is computed from
    // floats, so this crate's purity is a stronger claim than the others': not only no runtime
    // and no socket, but nothing that could make two runs of one recipe differ — no clock, no
    // environment, no unseeded randomness (§4.5). Its three external dependencies, `libm`,
    // `rand_chacha` and `rand_core` with default features off, bring none of `NEVER`, and
    // `CRATE_SYMBOLS` below adds the crate's own list to the source scan. M3 adds `brotli`
    // without `std`, which brings `alloc-no-stdlib` and `brotli-decompressor` and neither a
    // runtime nor `cc`, and `unicode-normalization`, already here through `smysl-text`.
    "smysl-measure",
    // Import and export (SMYSL-2.7 §4.5, TX-P11 step 2). An export is a function of a store
    // and its options, byte for byte, which is P3. Registered with the crate, as the others
    // were: at step 2 it holds the exporter and depends on `smysl-core`, `smysl-graph` and
    // `blake3`, all already pure. Step 4's import adds `smysl-check` and `smysl-text`, pure as
    // well, and step 8's `--scope` adds `smysl-query`, already below `smysl-text`. The
    // `std::fs` that `write_collection` and `import` use is the store's own precedent, not a
    // runtime.
    "smysl-lib",
    // Telemetry (RFC SMYSL-3 §18, TL-P2 step 1). Pure from its first commit, with
    // `smysl-core` and `unicode-normalization` for dependencies: a canonical leaf value is a
    // function of JSON text and a profile. The readers that need more arrive behind features,
    // as `smysl-text`'s do. `CRATE_SYMBOLS` adds the RFC's PRNG ban (H-7) for it now rather
    // than at TL-P0, because a list obeyed from the start is a list nobody has to argue with.
    // SMYSL-5 TI-P0 adds `libm` with default features off, the workspace's pin and
    // `smysl-measure`'s, which brings none of `NEVER`.
    "smysl-tel",
    // The series substrate (RFC SMYSL-3 §19, TL-P3 step 1). Pure, with redb behind
    // `store-redb` as `smysl-graph`'s store is: a window's digest is a function of its
    // samples, so the same ban as `smysl-tel`'s.
    "smysl-series",
    // Detached attestation signatures (RFC SMYSL-7 §2, G2). Pure in every configuration: a key
    // is made from bytes the caller drew and a key file is parsed from its text, so the CLI does
    // the I/O and the randomness. `ed25519-dalek` is pure Rust, with no `cc` and no `ring`.
    // `CRATE_SYMBOLS` bans a generator, a clock and the environment, because a signature that
    // drew from any of them would not be the deterministic one RFC 8032 specifies.
    "smysl-sign",
    // Benchmark workloads and their runner (RFC SMYSL-11 §2, G2 and G7). Pure: a workload is
    // generated from a seed, and the runner times it with the clock its caller passes in, so
    // the CLI reads the clock and the machine. `CRATE_SYMBOLS` bans a clock, the environment,
    // files and a generator, which is A2's "clocks and randomness are passed in" made a check.
    "smysl-bench",
];

/// Symbols forbidden in one pure crate's source beyond [`FORBIDDEN_SYMBOLS`], each list with
/// the reason it is that crate's.
///
/// `smysl-measure`: SMYSL-2.6 §4.5. A measure is a pure function of its store, scope and
/// recipe, and a result's identity is its value, so a clock, the environment or an unseeded
/// generator anywhere in the crate would let one recipe write two units. `rand_core` without
/// `os_rng` already cannot draw an unseeded number; the scan is for whoever adds the feature.
///
/// `smysl-tel` and `smysl-series`: RFC SMYSL-3 §17's PRNG ban (H-7) and the same clock and
/// environment as `smysl-measure`'s. A change, window or anomaly unit's uid is a function of
/// its inputs, and a window's digest of its samples, so nothing on a record path may draw from an unseeded generator, read a clock, or iterate a
/// `HashMap` or `HashSet` in the order a random hasher gives it — `BTreeMap` replaces both.
const CRATE_SYMBOLS: &[(&str, &[&str])] = &[
    (
        "smysl-measure",
        &[
            "thread_rng",
            "OsRng",
            "from_entropy",
            "SystemTime",
            "Instant",
            "std::env",
        ],
    ),
    (
        "smysl-tel",
        &[
            "thread_rng",
            "rand::random",
            "StdRng",
            "SmallRng",
            "OsRng",
            "from_entropy",
            "HashMap",
            "HashSet",
            "SystemTime",
            "Instant",
            "std::env",
        ],
    ),
    (
        "smysl-series",
        &[
            "thread_rng",
            "rand::random",
            "StdRng",
            "SmallRng",
            "OsRng",
            "from_entropy",
            "HashMap",
            "HashSet",
            "SystemTime",
            "Instant",
            "std::env",
        ],
    ),
    (
        "smysl-sign",
        &[
            "thread_rng",
            "rand::random",
            "OsRng",
            "getrandom",
            "from_entropy",
            "SigningKey::generate",
            "SystemTime",
            "Instant",
            "std::env",
            "std::fs",
        ],
    ),
    (
        "smysl-bench",
        &[
            "Instant",
            "SystemTime",
            "std::env",
            "std::fs",
            "thread_rng",
            "getrandom",
        ],
    ),
];

/// Rule A, as `src/lib.rs` states it: *"no CLI capability may be unreachable from here, and
/// no code path may be CLI-only."*
///
/// The mechanical form: nothing under `src/` except the facade itself may name a sibling
/// crate. `smysl::` is the facade and is always fine; `smysl_core::`, `smysl_ingest::` and
/// the rest are the CLI helping itself to something a library consumer cannot reach.
///
/// This is stricter than the rule needs to be — a sibling path is evidence of a bypass, not
/// proof of one, since the facade might re-export the same item under another name. Strictness
/// is the point: the cheap fix is to route through the facade, and the check is worth more
/// than the handful of paths it will ever reject.
const RULE_A_EXEMPT_FILES: &[&str] = &[
    // The facade. Naming sibling crates is its entire job.
    "lib.rs",
];

/// Deliberate exceptions, each with the reason it is allowed.
///
/// Empty, and it should be argued over before it is not. An exception here is a CLI
/// capability that a consumer of the library cannot reach, which is the thing rule A exists
/// to prevent — so the bar is not "this was inconvenient to re-export".
const RULE_A_ALLOWED: &[(&str, &str)] = &[];

/// Pure modules inside a crate that is not pure, each with what it may not name beyond
/// [`FORBIDDEN_SYMBOLS`].
///
/// `smysl-lsp` (RFC SMYSL-6 §3.2) reads stdin and writes stdout, so it cannot be on
/// [`PURE_CRATES`], and its `analysis` module is the pure half the RFC promises: text in,
/// values out. Checked per directory, because the per-crate list cannot say "this half".
const PURE_MODULES: &[(&str, &[&str])] = &[(
    "crates/smysl-lsp/src/analysis",
    &[
        "std::io",
        "std::fs",
        "std::thread",
        "std::time",
        "std::env",
        "std::process",
        "std::sync",
        "serde",
        "SystemTime",
        "Instant",
    ],
)];

/// Symbols that betray a runtime or a socket in source.
const FORBIDDEN_SYMBOLS: &[&str] = &[
    "reqwest",
    "tokio",
    "ureq",
    "std::net",
    "TcpStream",
    "UdpSocket",
    "async fn",
];

pub fn run(root: &Path) -> Result<(), String> {
    let mut failures = Vec::new();

    // --- 1. dependency graph -----------------------------------------------
    // The facade with nothing enabled is the library a consumer gets by default, so both
    // claims apply to it.
    let tree = cargo_tree(
        root,
        &["-p", "smysl", "--no-default-features", "-e", "normal"],
    )?;
    for dep in NEVER {
        if tree.iter().any(|c| c == dep) {
            failures.push(format!(
                "rule B: `{dep}` is in the --no-default-features dependency tree of `smysl`"
            ));
        }
    }
    for (dep, allowance) in NOT_IN_THE_CORE {
        if tree.iter().any(|c| c == dep) {
            failures.push(format!(
                "`{dep}` is in the --no-default-features dependency tree of `smysl`; it is \
                 permitted {allowance}, which is not a default"
            ));
        }
    }
    println!(
        "  dependency tree (--no-default-features): {} crates, none forbidden",
        tree.len()
    );

    // Each pure crate must also be clean on its own, so a future edit cannot hide a
    // runtime behind a facade feature.
    //
    // Twice over, because the two lists are checked against different trees. The default tree
    // is the pure core, and `NOT_IN_THE_CORE` is a statement about it. `NEVER` is a statement
    // about the crate, so it is checked at `--all-features` too: this is the hole the single
    // list left, and TX-P1 is about to widen it — `smysl-text` joins this list with
    // `default = []` and a feature per reader, so "clean at default features" would stop being
    // much of a claim about it.
    for krate in PURE_CRATES {
        let default_tree = cargo_tree(root, &["-p", krate, "-e", "normal"])?;
        for (dep, allowance) in NOT_IN_THE_CORE {
            if default_tree.iter().any(|c| c == dep) {
                failures.push(format!(
                    "`{dep}` is in the default dependency tree of `{krate}`; it is permitted \
                     {allowance}, which is not a default"
                ));
            }
        }
        let all_tree = cargo_tree(root, &["-p", krate, "-e", "normal", "--all-features"])?;
        for dep in NEVER {
            // Reported against whichever tree holds it, so the message says where to look.
            let where_ = if default_tree.iter().any(|c| c == dep) {
                "dependency tree"
            } else if all_tree.iter().any(|c| c == dep) {
                "--all-features dependency tree"
            } else {
                continue;
            };
            failures.push(format!("rule B: `{dep}` is in the {where_} of `{krate}`"));
        }
    }
    println!(
        "  pure crates: {} checked, at default features and at --all-features",
        PURE_CRATES.len()
    );

    // --- 2. source grep -----------------------------------------------------
    let mut scanned = 0usize;
    for krate in PURE_CRATES {
        let src = root.join("crates").join(krate).join("src");
        for file in rust_files(&src)? {
            scanned += 1;
            let text =
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            for (n, line) in text.lines().enumerate() {
                // Comments and doc comments may name these symbols; code may not.
                let code = line.split("//").next().unwrap_or("");
                for sym in FORBIDDEN_SYMBOLS {
                    if code.contains(sym) {
                        failures.push(format!("rule B: `{sym}` in {}:{}", file.display(), n + 1));
                    }
                }
                for (c, syms) in CRATE_SYMBOLS {
                    for sym in syms.iter().filter(|_| c == krate) {
                        if code.contains(sym) {
                            failures.push(format!(
                                "{krate}: `{sym}` in {}:{}",
                                file.display(),
                                n + 1
                            ));
                        }
                    }
                }
            }
        }
    }
    println!(
        "  source scan: {scanned} files, {} symbols, and {} more in {}",
        FORBIDDEN_SYMBOLS.len(),
        CRATE_SYMBOLS.iter().map(|(_, s)| s.len()).sum::<usize>(),
        CRATE_SYMBOLS
            .iter()
            .map(|(c, _)| *c)
            .collect::<Vec<_>>()
            .join(", ")
    );

    // --- 2b. pure modules in impure crates ----------------------------------
    let mut modules = 0usize;
    for (dir, syms) in PURE_MODULES {
        for file in rust_files(&root.join(dir))? {
            modules += 1;
            let text =
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            for (n, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                for sym in FORBIDDEN_SYMBOLS.iter().chain(syms.iter()) {
                    if code.contains(sym) {
                        failures.push(format!(
                            "pure module {dir}: `{sym}` in {}:{}",
                            file.display(),
                            n + 1
                        ));
                    }
                }
            }
        }
    }
    println!(
        "  pure modules: {} director{}, {modules} files",
        PURE_MODULES.len(),
        if PURE_MODULES.len() == 1 { "y" } else { "ies" }
    );

    // --- 3. rule A: the CLI goes through the facade -------------------------
    let mut checked = 0usize;
    for file in rust_files(&root.join("src"))? {
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        if RULE_A_EXEMPT_FILES.contains(&name.as_str()) {
            continue;
        }
        checked += 1;
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for path in sibling_paths(code) {
                if RULE_A_ALLOWED.iter().any(|(p, _)| *p == path) {
                    continue;
                }
                failures.push(format!(
                    "rule A: `{path}` in {}:{} — the CLI reached past the facade. Re-export it \
                     from src/lib.rs and use `smysl::`, or add it to RULE_A_ALLOWED with the \
                     reason a library consumer is not meant to have it.",
                    file.display(),
                    n + 1
                ));
            }
        }
    }
    println!("  rule A: {checked} CLI files reach only the facade");

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// Every `smysl_*::` path named in a line of code.
///
/// `smysl::` — the facade — is not one of these: the underscore is what distinguishes a
/// sibling crate from the crate the CLI is supposed to be built on. `smysl_core::Uid` matches;
/// `smysl::Uid` does not.
fn sibling_paths(code: &str) -> Vec<String> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(rel) = code[i..].find("smysl_") {
        let start = i + rel;
        // Not a match if it is the tail of a longer identifier, e.g. `my_smysl_thing`.
        let preceded = start > 0
            && (bytes[start - 1] == b'_' || (bytes[start - 1] as char).is_ascii_alphanumeric());
        let mut end = start;
        while end < bytes.len()
            && ((bytes[end] as char).is_ascii_alphanumeric() || bytes[end] == b'_')
        {
            end += 1;
        }
        // Only a path if `::` follows; a bare mention in a string or an ident is not a use.
        if !preceded && code[end..].starts_with("::") {
            out.push(code[start..end].to_string());
        }
        i = end.max(start + 1);
    }
    out
}

fn cargo_tree(root: &Path, args: &[&str]) -> Result<Vec<String>, String> {
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(root)
        .arg("tree")
        .args(args)
        .args(["--prefix", "none"])
        .output()
        .map_err(|e| format!("cargo tree: {e}"))?;

    if !out.status.success() {
        return Err(format!(
            "cargo tree {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect())
}

fn rust_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    // Deterministic order, so failures are reported the same way every run.
    out.sort();
    Ok(out)
}

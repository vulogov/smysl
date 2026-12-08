//! `smysl bench` (RFC SMYSL-11 §4): the CLI's half of Part A.
//!
//! `smysl::bench` generates and runs the workloads; this file does what a pure crate cannot:
//! it refuses a debug build, reads the clock (`perf::monotonic`), learns what machine it is on,
//! draws the progress bars, and writes the files.

use clap::ArgMatches;

use crate::progress::Bar;
use crate::{progress_style, ExitCode};
use smysl::bench::{self, Options, Results, Size, Workload};

/// The machine and the build, for every result (§4.3). Two results are comparable only when
/// these agree apart from the commit.
fn fingerprint() -> Vec<(String, String)> {
    let mut f: Vec<(String, String)> = Vec::new();
    let mut put = |k: &str, v: String| f.push((k.to_string(), v));
    put("smysl", smysl::VERSION.to_string());
    put("commit", env!("SMYSL_BUILD_COMMIT").to_string());
    put("rustc", env!("SMYSL_BUILD_RUSTC").to_string());
    put(
        "profile",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
        .to_string(),
    );
    put("features", features().join(","));
    put("os", std::env::consts::OS.to_string());
    put("arch", std::env::consts::ARCH.to_string());
    put("cpu", cpu());
    put(
        "cores",
        std::thread::available_parallelism().map_or("unknown".to_string(), |n| n.to_string()),
    );
    put("memory", memory());
    f
}

/// The facade's features this binary was built with.
fn features() -> Vec<&'static str> {
    let mut v = Vec::new();
    macro_rules! on {
        ($($f:literal),*) => { $( if cfg!(feature = $f) { v.push($f); } )* };
    }
    on!(
        "cli",
        "local",
        "remote",
        "render-typst",
        "render-html",
        "lsp",
        "sign",
        "tel",
        "text",
        "bench",
        "stage",
        "ingest",
        "providers",
        "store-redb",
        "substrate-redb",
        "semantic",
        "semantic-candle",
        "lang-detect",
        "tui",
        "bund",
        "exact-pack"
    );
    v
}

fn command(cmd: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(cmd).args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn proc_field(file: &str, key: &str) -> Option<String> {
    std::fs::read_to_string(file).ok()?.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

fn cpu() -> String {
    match std::env::consts::OS {
        "macos" => command("sysctl", &["-n", "machdep.cpu.brand_string"]),
        "linux" => proc_field("/proc/cpuinfo", "model name")
            .or_else(|| proc_field("/proc/cpuinfo", "CPU part")),
        "windows" => std::env::var("PROCESSOR_IDENTIFIER").ok(),
        _ => None,
    }
    .unwrap_or_else(|| "unknown".into())
}

fn memory() -> String {
    let bytes: Option<u64> = match std::env::consts::OS {
        "macos" => command("sysctl", &["-n", "hw.memsize"]).and_then(|s| s.parse().ok()),
        "linux" => proc_field("/proc/meminfo", "MemTotal")
            .and_then(|s| s.trim_end_matches("kB").trim().parse::<u64>().ok())
            .map(|kb| kb * 1024),
        _ => None,
    };
    bytes.map_or("unknown".into(), |b| {
        format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64)
    })
}

pub(crate) fn cmd_bench(m: &ArgMatches, global: &ArgMatches) -> ExitCode {
    // §4.3: a debug build is a different program for timing purposes, and its numbers are not
    // ones anybody should act on. The test suite's binaries are debug builds; it alone sets
    // `SMYSL_BENCH_ALLOW_DEBUG`, and the fingerprint still says `debug`.
    if cfg!(debug_assertions) && std::env::var_os("SMYSL_BENCH_ALLOW_DEBUG").is_none() {
        eprintln!(
            "smysl bench: this is a debug build, and its rates would measure the debug build; \
             build with --release"
        );
        return ExitCode::Usage;
    }
    let size = m
        .get_one::<String>("size")
        .and_then(|s| Size::parse(s))
        .unwrap_or(Size::S);
    let workloads: Vec<Workload> = match m.get_one::<String>("workload").map(String::as_str) {
        None | Some("all") => Workload::ALL.to_vec(),
        Some(w) => match Workload::parse(w) {
            Some(w) => vec![w],
            None => {
                eprintln!("smysl bench: no workload `{w}`");
                return ExitCode::Usage;
            }
        },
    };
    let repeats = *m.get_one::<usize>("repeats").unwrap_or(&5);
    if repeats == 0 {
        eprintln!("smysl bench: --repeats must be at least 1");
        return ExitCode::Usage;
    }
    let seed = *m.get_one::<u64>("seed").unwrap_or(&bench::ws::DEFAULT_SEED);
    let claims = m.get_one::<usize>("claims").copied();
    if claims == Some(0) {
        eprintln!("smysl bench: --claims must be at least 1");
        return ExitCode::Usage;
    }

    // The library workloads keep their libraries here, one directory a pass; removed after,
    // whatever happens. The bench crate reads and writes no file of its own.
    let scratch = std::env::temp_dir().join(format!("smysl-bench-{}", std::process::id()));
    struct Remove(std::path::PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(scratch.clone());

    let style = progress_style(global);
    let mut results = Results {
        fingerprint: fingerprint(),
        reports: Vec::new(),
    };
    for w in workloads {
        let mut o = Options::new(w, size);
        o.repeats = repeats;
        o.seed = seed;
        o.claims = claims;
        o.scratch = Some(scratch.clone());
        let mut bar = Bar::new(style, format!("bench {}", w.name()), repeats + 1);
        let report = bench::run(&o, smysl::perf::monotonic(), &mut |pass, _| {
            if pass > 0 {
                bar.advance(1);
            }
        });
        bar.advance(1);
        bar.finish(&format!("bench {}: done", w.name()));
        match report {
            Ok(r) => results.reports.push(r),
            Err(e) => {
                eprintln!("smysl bench: {}: {e}", w.name());
                return ExitCode::Failure;
            }
        }
        // A pass's libraries are not needed once its workload is done.
        let _ = std::fs::remove_dir_all(&scratch);
    }

    let json = results.to_json();
    if global.get_flag("json") {
        print!("{json}");
    } else {
        print!("{}", results.to_text());
    }
    if let Some(path) = m.get_one::<String>("out") {
        if let Err(e) = std::fs::write(path, &json) {
            eprintln!("smysl bench: {path}: {e}");
            return ExitCode::Failure;
        }
    }
    ExitCode::Success
}

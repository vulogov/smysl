//! What the binary records about how it was built, for `smysl bench`'s fingerprint (RFC SMYSL-11
//! §4.3): the compiler and the commit. Nothing else reads them, and nothing that a store, a check
//! or a pack produces depends on them.
//!
//! The commit is read only when this crate is the checkout's top level, so a build of the
//! facade as someone else's dependency, inside their repository, does not record their commit.
//! From crates.io there is no checkout, and both say `unknown`. `SMYSL_COMMIT` overrides it.

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=SMYSL_COMMIT");
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = Command::new(rustc)
        .arg("-V")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=SMYSL_BUILD_RUSTC={version}");

    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let ours = git(&["rev-parse", "--show-toplevel"]).is_some_and(|top| {
        let (a, b) = (
            Path::new(&top).canonicalize(),
            Path::new(&here).canonicalize(),
        );
        matches!((a, b), (Ok(a), Ok(b)) if a == b)
    });
    let commit = std::env::var("SMYSL_COMMIT").ok().or_else(|| {
        if !ours {
            return None;
        }
        // Rebuild when HEAD moves: HEAD itself, and the branch it points at.
        for p in ["HEAD"]
            .into_iter()
            .map(String::from)
            .chain(git(&["symbolic-ref", "-q", "HEAD"]))
        {
            if let Some(path) = git(&["rev-parse", "--git-path", &p]) {
                println!("cargo:rerun-if-changed={path}");
            }
        }
        git(&["rev-parse", "--short=12", "HEAD"])
    });
    println!(
        "cargo:rustc-env=SMYSL_BUILD_COMMIT={}",
        commit.unwrap_or_else(|| "unknown".into())
    );
}

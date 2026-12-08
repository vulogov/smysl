//! The workloads that need a library on disk (RFC SMYSL-11 §4.2): W-D, W-C, W-L, and W-Q over
//! W-D. In `tests/`, not `src/`, because `smysl-bench`'s source may not touch a file; a
//! library may, in a directory its caller gives it.

use std::path::PathBuf;

use smysl_bench::{wd, wl, wq, ws};

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let d = std::env::temp_dir().join(format!("smysl-bench-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Scratch(d)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn w_d_adds_and_every_query_of_w_q_runs() {
    let dir = Scratch::new("wq");
    let d = wd::generate(100_000, 11);
    assert_eq!(d.digest(), wd::generate(100_000, 11).digest());
    let (lib, added) = wd::add(&d, &dir.0);
    // A USFM book's parts are its chapters; its verses are segments of their readings.
    assert!(
        added.parts >= d.chapters,
        "{} parts, {} chapters",
        added.parts,
        d.chapters
    );
    let s = ws::store(1_000, 11);
    let q = wq::generate(1_000, 11);
    assert_eq!(q.len(), wq::QUERIES);
    let sizes = wq::run_all(&q, &s.store, &lib);
    let empty = sizes.iter().filter(|n| **n == 0).count();
    println!("W-Q answers: {sizes:?}");
    assert!(empty < q.len() / 4, "{empty} empty answers: {sizes:?}");
}

#[test]
fn w_l_imports_every_file() {
    let dir = Scratch::new("wl");
    let l = wl::generate(30);
    assert_eq!(l.files.len(), 30);
    let r = wl::ingest(&l, &dir.0);
    let added: usize = r.files.iter().map(|f| f.added).sum();
    assert_eq!(added, l.records, "{:?}", r.report);
}

#[cfg(feature = "chat")]
#[test]
fn w_c_adds_its_messages() {
    use smysl_bench::wc;
    let dir = Scratch::new("wc");
    let c = wc::generate(2_500, 11);
    assert_eq!(c.exports.len(), 1);
    let (lib, parts) = wc::add(&c, &dir.0);
    // The reader groups a chat's messages into parts, a day each.
    let days = c.exports.len();
    assert!(parts >= days, "{parts} parts");
    let _ = lib;
}

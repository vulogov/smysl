//! W-L, a library (RFC SMYSL-11 §4.2): many small documents with inclusions between them,
//! imported as a library.
//!
//! The documents are W-S's records, cut in order into files of ten claims each, as canonical
//! CBOR. Every claim is grounded on its predecessor and on one seven back, so a file's claims
//! name units in the files before it: those are its inclusions, and the import closes over
//! them. The rebuttals, W-S's last records, fall in the last files and reach back across the
//! whole library. All the files are imported at once, as `smysl lib import DIR` imports a
//! directory: one batch, classified once.

use std::path::Path;

use smysl_core::{to_cbor, Record};
use smysl_lib::import::{import, ImportOptions, ImportReport, Input};
use smysl_text::Library;

/// Claims one file holds.
pub const PER_FILE: usize = 10;

/// W-L: the files, named as a directory would hold them.
pub struct Wl {
    pub files: Vec<(String, Vec<u8>)>,
    pub records: usize,
}

impl Wl {
    pub fn bytes(&self) -> usize {
        self.files.iter().map(|f| f.1.len()).sum()
    }

    pub fn digest(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        for (name, bytes) in &self.files {
            h.update(name.as_bytes());
            h.update(bytes);
        }
        *h.finalize().as_bytes()
    }
}

/// W-L at `files` files. W-S's claims carry no randomness; the seed is not needed.
pub fn generate(files: usize) -> Wl {
    let records: Vec<Record> = crate::ws::claims(files * PER_FILE);
    let files = files.max(1);
    // `files` files exactly, the records spread as evenly as they go.
    let files: Vec<(String, Vec<u8>)> = (0..files)
        .map(|i| {
            let chunk = &records[records.len() * i / files..records.len() * (i + 1) / files];
            (
                format!("doc-{i:05}.cbor"),
                chunk.iter().flat_map(to_cbor).collect(),
            )
        })
        .collect();
    Wl {
        records: records.len(),
        files,
    }
}

/// Import every file into a new library at `root`.
pub fn ingest(w: &Wl, root: &Path) -> ImportReport {
    let mut lib = Library::create(root).expect("W-L's library is created");
    let inputs: Vec<Input> = w
        .files
        .iter()
        .map(|(name, bytes)| Input::Bytes {
            name: name.clone(),
            bytes: bytes.clone(),
        })
        .collect();
    import(
        &mut lib,
        &inputs,
        &ImportOptions::new().name("wl").accept(true),
    )
    .expect("W-L is imported")
}

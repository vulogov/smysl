//! W-Q, queries (RFC SMYSL-11 §4.2): a fixed set of a hundred over W-S and W-D.
//!
//! The set is fixed in its forms and drawn from the seed in its terms. Over W-S, a store: lexical
//! finds of claim numbers, filters, walks over grounds and rebuttals, and packs of what a find
//! returns at three budgets. Over W-D, a library: lexical finds of words at three frequencies
//! (W-D's Zipf ranks 1 to 10, 10 to 100, 100 to 600), and the same with a pack, an order and a
//! limit. sq's `measure` stage dispatches through the facade, so the measures are a workload of
//! their own (`measure`), not queries. The semantic forms need `embed-tiny` and are reported
//! apart (§4.2).

use smysl_graph::Store;
use smysl_query::store_scope::StoreScope;
use smysl_query::{parse, plan, run, Env, PlanOptions, Scope};
use smysl_text::{Library, LibraryScope};

use crate::ws::Rng;

/// One query of W-Q: which set it runs over, and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub over: Over,
    pub text: String,
}

/// What a query runs over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// W-S, a store.
    Store,
    /// W-D, a library.
    Library,
}

/// Queries in the set.
pub const QUERIES: usize = 100;

/// W-Q, drawn from `seed`, for W-S at `claims` claims.
pub fn generate(claims: usize, seed: u64) -> Vec<Query> {
    let mut rng = Rng::new(seed ^ 0x0E41_5EED);
    let words = crate::wd::latin_words();
    let budgets = [500, 2_000, 8_000];
    let mut out = Vec::with_capacity(QUERIES);
    let store = |t: String| Query {
        over: Over::Store,
        text: t,
    };
    let library = |t: String| Query {
        over: Over::Library,
        text: t,
    };
    for i in 0..QUERIES {
        let n = rng.below(claims.max(1) as u64);
        let band = match i % 3 {
            0 => 0..10,
            1 => 10..100,
            _ => 100..words.len(),
        };
        let w = &words[band.start + rng.below((band.end - band.start) as u64) as usize];
        let b = budgets[i % budgets.len()];
        out.push(match i % 10 {
            0 => store(format!("find \"number {n}\"")),
            1 => store("where kind = claim and status >= inferred".to_string()),
            2 => store(format!(
                "find \"claim number {n}\"\nexpand ->grounds depth 2"
            )),
            3 => store(format!("find \"number {n}\"\nexpand ->rebuts depth 1")),
            4 => store(format!("find \"scaling store\"\nlimit 5\npack {b} tokens")),
            5 | 6 => library(format!("find \"{w}\"")),
            7 => library(format!("find \"{w}\"\nlimit 5\npack {b} tokens")),
            8 => library(format!("find \"{w}\"\norder by salience descending")),
            _ => library(format!("find \"{w}\"\nlimit 20")),
        });
    }
    out
}

/// BLAKE3 over the set's texts.
pub fn digest(q: &[Query]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    for x in q {
        h.update(&[x.over as u8]);
        h.update(x.text.as_bytes());
        h.update(b"\n");
    }
    *h.finalize().as_bytes()
}

/// Answer one query: the uids it answers with, or why it did not run.
pub fn answer(text: &str, store: &Store, scope: &dyn Scope) -> Result<usize, String> {
    let env = Env::new(store, scope);
    let opts = PlanOptions::default();
    let q = parse(text).map_err(|d| d.to_string())?.query;
    let p = plan(&q, &env, &opts).map_err(|d| format!("{d:?}"))?;
    let r = run(&p, &env, &opts).map_err(|d| format!("{d:?}"))?;
    Ok(r.answer.uids().len())
}

/// Run every query: over W-S's `store`, and over W-D's `library`. The answers' sizes, in order,
/// or the first query that did not run.
///
/// `smysl bench` calls this once, untimed, before its passes, so a query the workload's size
/// makes fail is an error it reports rather than a panic inside a timed pass. A `pack` over a
/// whole find was one: at `--size m` the claims `find "scaling store"` matches oblige more than
/// 500 tokens, so the packs bound their find with `limit 5` first: twenty already oblige 518.
pub fn check_all(q: &[Query], store: &Store, library: &Library) -> Result<Vec<usize>, String> {
    let s = StoreScope::new("ws", store);
    let l = LibraryScope::new("wd", library);
    q.iter()
        .map(|x| {
            let r = match x.over {
                Over::Store => answer(&x.text, store, &s),
                Over::Library => answer(&x.text, library.store(), &l),
            };
            r.map_err(|e| format!("W-Q's query did not run: {:?}: {e}", x.text))
        })
        .collect()
}

/// [`check_all`], for a set already checked: a timed pass.
pub fn run_all(q: &[Query], store: &Store, library: &Library) -> Vec<usize> {
    check_all(q, store, library).unwrap_or_else(|e| panic!("{e}"))
}

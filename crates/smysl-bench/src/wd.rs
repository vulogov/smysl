//! W-D, a book (RFC SMYSL-11 §4.2): generated text in parts at three levels, book, chapter and
//! verse, as USFM, which `usfm/1` reads.
//!
//! The words are drawn from fixed lists with Zipf frequencies, so the index sees the skew real
//! text has: a few words everywhere, most rarely. The lists are in three scripts, Latin with
//! diacritics, Cyrillic and Greek with accents, and the books take them in turn, each under its
//! language's tag, so normalisation and the analyzer chains do real work. The lists are built
//! from syllables, not from the seed; the seed draws the text.
//!
//! The size is in bytes of USFM, split over as many books as make each at most a megabyte, at
//! least one a script and at most the 66 book codes USFM has.

use std::path::Path;

use smysl_core::types::Carry;
use smysl_text::{AddSpec, Caps, Input, LangTag, Library};

use crate::ws::Rng;

/// USFM's book codes, in canon order.
const BOOKS: [&str; 66] = [
    "GEN", "EXO", "LEV", "NUM", "DEU", "JOS", "JDG", "RUT", "1SA", "2SA", "1KI", "2KI", "1CH",
    "2CH", "EZR", "NEH", "EST", "JOB", "PSA", "PRO", "ECC", "SNG", "ISA", "JER", "LAM", "EZK",
    "DAN", "HOS", "JOL", "AMO", "OBA", "JON", "MIC", "NAM", "HAB", "ZEP", "HAG", "ZEC", "MAL",
    "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH", "PHP", "COL", "1TH",
    "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS", "1PE", "2PE", "1JN", "2JN", "3JN", "JUD",
    "REV",
];

/// A script: its language tag and the syllables its words are made of.
struct Script {
    lang: &'static str,
    syllables: [&'static str; 16],
}

const SCRIPTS: [Script; 3] = [
    Script {
        lang: "en",
        syllables: [
            "ka", "lo", "mi", "ren", "tó", "sa", "ve", "nu", "dré", "pa", "ël", "or", "ti", "ñan",
            "be", "ust",
        ],
    },
    Script {
        lang: "ru",
        syllables: [
            "ка", "ло", "ми", "рен", "то", "са", "ве", "ну", "дре", "па", "ёл", "ор", "ти", "ян",
            "бе", "ст",
        ],
    },
    Script {
        lang: "el",
        syllables: [
            "κα", "λό", "μι", "ρεν", "τό", "σα", "βε", "νυ", "δρέ", "πα", "έλ", "ορ", "τι", "άν",
            "βη", "στ",
        ],
    },
];

/// Words a script's list holds.
const WORDS: usize = 600;

/// A script's words, most frequent first: every two- and three-syllable word, in a fixed order.
fn words(s: &Script) -> Vec<String> {
    let mut out = Vec::with_capacity(WORDS);
    let n = s.syllables.len();
    let mut k = 0usize;
    while out.len() < WORDS {
        let (a, b, c) = (k % n, (k / n) % n, (k / (n * n)) % n);
        let w = if k < n * n {
            format!("{}{}", s.syllables[a], s.syllables[b])
        } else {
            format!("{}{}{}", s.syllables[a], s.syllables[b], s.syllables[c])
        };
        out.push(w);
        k += 7; // a stride coprime to 16, so neighbours differ in their first syllable
    }
    out
}

/// The Latin list, which W-C's messages draw from too.
pub fn latin_words() -> Vec<String> {
    words(&SCRIPTS[0])
}

/// Zipf's law over `n` ranks, as cumulative integer weights: rank r has weight ⌊2³²/(r+1)⌋.
fn zipf(n: usize) -> Vec<u64> {
    let mut acc = 0u64;
    (0..n)
        .map(|r| {
            acc += (1u64 << 32) / (r as u64 + 1);
            acc
        })
        .collect()
}

/// One book of W-D: its code, the language its words are in, and its USFM.
pub struct Book {
    pub code: &'static str,
    pub lang: &'static str,
    pub usfm: String,
}

/// W-D at about `bytes` bytes of USFM, drawn from `seed`.
pub struct Wd {
    pub books: Vec<Book>,
    /// Chapters and verses in all: the parts below a book.
    pub chapters: usize,
    pub verses: usize,
}

impl Wd {
    pub fn bytes(&self) -> usize {
        self.books.iter().map(|b| b.usfm.len()).sum()
    }

    pub fn digest(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        for b in &self.books {
            h.update(b.code.as_bytes());
            h.update(b.lang.as_bytes());
            h.update(b.usfm.as_bytes());
        }
        *h.finalize().as_bytes()
    }
}

/// A megabyte, the most one book holds.
const BOOK_MAX: usize = 1 << 20;

pub fn generate(bytes: usize, seed: u64) -> Wd {
    let mut rng = Rng::new(seed ^ 0xB00C_5EED);
    let lists: Vec<Vec<String>> = SCRIPTS.iter().map(words).collect();
    let cum = zipf(WORDS);
    let total = *cum.last().expect("words");
    // At least one book a script, so every size has all three, and T6 has texts to compare.
    let n_books = bytes.div_ceil(BOOK_MAX).clamp(SCRIPTS.len(), BOOKS.len());
    let per_book = bytes / n_books;
    let (mut chapters, mut verses) = (0, 0);
    let mut books = Vec::with_capacity(n_books);
    for (i, code) in BOOKS.iter().take(n_books).enumerate() {
        let script = i % SCRIPTS.len();
        let list = &lists[script];
        let mut usfm = format!("\\id {code} W-D book {i}\n\\h Book {i}\n\\mt1 Book {i} of W-D\n");
        let mut c = 0;
        while usfm.len() < per_book {
            c += 1;
            chapters += 1;
            usfm.push_str(&format!("\\c {c}\n\\p\n"));
            let n_verses = 20 + rng.below(31);
            for v in 1..=n_verses {
                verses += 1;
                usfm.push_str(&format!("\\v {v}"));
                for _ in 0..8 + rng.below(23) {
                    let x = rng.below(total);
                    let r = cum.partition_point(|&w| w <= x);
                    usfm.push(' ');
                    usfm.push_str(&list[r]);
                }
                usfm.push_str(".\n");
                if usfm.len() >= per_book {
                    break;
                }
            }
        }
        books.push(Book {
            code,
            lang: SCRIPTS[script].lang,
            usfm,
        });
    }
    Wd {
        books,
        chapters,
        verses,
    }
}

/// What adding W-D to a library produced.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Added {
    /// Parts added: a book's chapters.
    pub parts: usize,
    /// Units appended: a verse each.
    pub units: usize,
}

impl Book {
    /// Its verses: chapter, verse, text.
    pub fn verses(&self) -> Vec<(u32, u32, &str)> {
        let mut c = 0;
        let mut out = Vec::new();
        for l in self.usfm.lines() {
            if let Some(n) = l.strip_prefix("\\c ") {
                c = n.trim().parse().unwrap_or(0);
            } else if let Some(v) = l.strip_prefix("\\v ") {
                let (n, text) = v.split_once(' ').unwrap_or((v, ""));
                out.push((c, n.parse().unwrap_or(0), text));
            }
        }
        out
    }

    /// A unit for each verse, as an extraction from the book would give: evidence, the verse
    /// its body, its reference its gist.
    pub fn units(&self) -> Vec<smysl_core::UnitCore> {
        use smysl_core::{KernelType, SourceKind, SourceRef, Status, UnitCoreBuilder};
        let alias = format!("wd-{}", self.code.to_lowercase());
        self.verses()
            .into_iter()
            .map(|(c, v, text)| {
                UnitCoreBuilder::new(
                    KernelType::Evidence,
                    format!("{} {c}:{v}", self.code),
                    Status::Measured,
                )
                .body(text)
                .source(SourceRef::new(SourceKind::Doc, alias.as_str()))
                .build()
                .expect("a verse's unit")
            })
            .collect()
    }
}

/// Add every book to a new library at `root`, append a unit for each verse as `smysl text
/// extract` would, then complete the index, as a first query would. `ingest.text`, `append` and
/// `index` are counted where they are done.
pub fn add(w: &Wd, root: &Path) -> (Library, Added) {
    let mut lib = Library::create(root).expect("W-D's library is created");
    let mut out = Added::default();
    for b in &w.books {
        let spec = AddSpec::new(
            "usfm/1",
            format!("wd-{}", b.code.to_lowercase()),
            "public-domain",
        )
        .with_lang(LangTag::new(b.lang).expect("a tag"))
        .with_carry(Carry::Text);
        let added = lib
            .add(&Input::new(b.usfm.as_bytes()), &spec, &Caps::DEFAULT)
            .expect("W-D's book is added");
        out.parts += added.parts.len();
        let units: Vec<smysl_core::Record> = b
            .units()
            .into_iter()
            .map(smysl_core::Record::Unit)
            .collect();
        out.units += units.len();
        lib.append_records(&units)
            .expect("W-D's verses are appended");
    }
    lib.complete_index();
    (lib, out)
}

/// W-D as the text measures read it: a document per book, a segment per verse.
pub fn corpus(w: &Wd) -> smysl_measure::text::Corpus {
    use smysl_measure::text::{Corpus, Doc};
    Corpus::from_docs(
        w.books
            .iter()
            .map(|b| {
                let verses = b.verses().into_iter().map(|v| v.2.to_string()).collect();
                Doc::new(format!("wd-{}", b.code.to_lowercase()), verses)
            })
            .collect(),
    )
}

/// T6's texts: W-D's first book in each script, three at every size.
///
/// T6 is a matrix over pairs of texts (SMYSL-2.6 §3.7), each pair compressed twice with T2's
/// codec, so over every book it is quadratic in books: at `l`, about 48 books and 1,128 pairs,
/// an hour a run (RFC SMYSL-11 A4-4). Over three it is three pairs at every size, and grows with
/// a book's length alone, as the other measures grow with the corpus's.
pub fn pairwise(w: &Wd) -> smysl_measure::text::Corpus {
    use smysl_measure::text::{Corpus, Doc};
    Corpus::from_docs(
        w.books
            .iter()
            .take(SCRIPTS.len())
            .map(|b| {
                let verses = b.verses().into_iter().map(|v| v.2.to_string()).collect();
                Doc::new(format!("wd-{}", b.code.to_lowercase()), verses)
            })
            .collect(),
    )
}

/// The text measures, T1 to T7: T6 over `pairwise`, the others over `corpus`. What each gave,
/// in [`MEASURES`]' order.
pub fn measure(
    corpus: &smysl_measure::text::Corpus,
    pairwise: &smysl_measure::text::Corpus,
) -> Vec<smysl_measure::MeasureResult> {
    use smysl_measure::scope::Resolved;
    let store = smysl_graph::Store::new();
    let scope = Resolved::of_uids("wd", std::collections::BTreeSet::new());
    let recipe = smysl_measure::Recipe::new("", 0, "wd");
    let all = smysl_measure::Input::new(&store, &scope).with_text(corpus);
    let pairs = smysl_measure::Input::new(&store, &scope).with_text(pairwise);
    let others: Vec<&str> = MEASURES.iter().copied().filter(|m| *m != "T6").collect();
    let mut out = smysl_measure::run(&others, &recipe, &all);
    out.extend(smysl_measure::run(&["T6"], &recipe, &pairs));
    out.sort_by_key(|r| MEASURES.iter().position(|m| *m == r.recipe.id));
    out
}

/// The measures W-D is measured by: the text measures of SMYSL-2.6.
pub const MEASURES: [&str; 7] = ["T1", "T2", "T3", "T4", "T5", "T6", "T7"];

#[cfg(test)]
mod tests {
    use super::*;

    /// At `s`, every text measure but T3 runs; T3 needs 50,000 characters a text, which `s`'s
    /// three books of 33 KB do not have, and declines for size, uncounted. At `m` all seven run.
    #[test]
    fn the_text_measures_run_on_w_d_at_s() {
        let w = generate(100_000, 11);
        let c = corpus(&w);
        let results = measure(&c, &pairwise(&w));
        let ids: Vec<&str> = results.iter().map(|r| r.recipe.id.as_str()).collect();
        assert_eq!(ids, MEASURES);
        for r in results {
            match (&r.outcome, r.recipe.id.as_str()) {
                (smysl_measure::Outcome::Value(_), id) => assert_ne!(id, "T3"),
                (smysl_measure::Outcome::NotRun { code, .. }, "T3") => {
                    assert_eq!(*code, Some(smysl_core::diag::Code::W485))
                }
                (other, id) => panic!("{id}: {other:?}"),
            }
        }
    }
}

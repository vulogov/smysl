//! W-C, a conversation (RFC SMYSL-11 §4.2): chat exports of messages with speakers and replies,
//! as `telegram/1` JSON, which `smysl-text`'s reader takes in.
//!
//! The shape is `fixtures/library/readers/telegram.json`'s: a group's export, a service message
//! creating it, then messages from a handful of speakers, some replying to an earlier one, some
//! with a link among plain text. Messages are drawn from W-D's Latin word list, so the two
//! workloads index the same vocabulary. A large conversation is split into exports of at most
//! 10,000 messages, as a long-running group is exported in pieces.
//!
//! Behind the `chat` feature, which brings the reader's JSON parser: a pure crate's default
//! build keeps `serde_json` out (`xtask check-purity`'s `NOT_IN_THE_CORE`).

use std::path::Path;

use smysl_core::types::Carry;
use smysl_text::{AddSpec, Caps, Input, LangTag, Library};

use crate::ws::Rng;

/// Messages one export holds, at most.
const EXPORT: usize = 10_000;
/// The speakers, and their Telegram ids.
const SPEAKERS: [(&str, &str); 5] = [
    ("Ada", "user111"),
    ("Bruno", "user222"),
    ("Chiara", "user333"),
    ("Dmitri", "user444"),
    ("Eun", "user555"),
];
/// The first message's time: 2024-01-15T09:58:00Z.
const T0: u64 = 1_705_312_680;

/// W-C: the exports, as JSON.
pub struct Wc {
    pub exports: Vec<String>,
    pub messages: usize,
}

impl Wc {
    pub fn bytes(&self) -> usize {
        self.exports.iter().map(String::len).sum()
    }

    pub fn digest(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        for e in &self.exports {
            h.update(e.as_bytes());
        }
        *h.finalize().as_bytes()
    }
}

/// `secs` since the epoch as `YYYY-MM-DDTHH:MM:SS`, UTC: Howard Hinnant's civil-from-days.
fn iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// W-C with `messages` messages, drawn from `seed`.
pub fn generate(messages: usize, seed: u64) -> Wc {
    let mut rng = Rng::new(seed ^ 0xC4A7_5EED);
    let words = crate::wd::latin_words();
    let mut exports = Vec::new();
    let mut t = T0;
    let mut made = 0;
    let mut chat = 0u64;
    while made < messages {
        let n = (messages - made).min(EXPORT);
        let mut ms = Vec::with_capacity(n + 1);
        ms.push(format!(
            r#"{{"id":1,"type":"service","date":"{}","date_unixtime":"{t}","actor":"Ada","actor_id":"user111","action":"create_group","title":"W-C {chat}"}}"#,
            iso(t)
        ));
        for k in 0..n {
            let id = k as u64 + 2;
            t += 5 + rng.below(600);
            let (who, from_id) = SPEAKERS[rng.below(SPEAKERS.len() as u64) as usize];
            let mut text = String::new();
            for i in 0..3 + rng.below(25) {
                if i > 0 {
                    text.push(' ');
                }
                text.push_str(&words[rng.below(words.len() as u64 / 4) as usize]);
            }
            let body = if rng.below(20) == 0 {
                format!(
                    r#"["{text} ",{{"type":"link","text":"https://example.org/{}"}}," see."]"#,
                    rng.below(1000)
                )
            } else {
                format!(r#""{text}.""#)
            };
            let reply = if id > 2 && rng.below(4) == 0 {
                format!(r#","reply_to_message_id":{}"#, 2 + rng.below(id - 2))
            } else {
                String::new()
            };
            ms.push(format!(
                r#"{{"id":{id},"type":"message","date":"{}","date_unixtime":"{t}","from":"{who}","from_id":"{from_id}","text":{body}{reply}}}"#,
                iso(t)
            ));
        }
        exports.push(format!(
            r#"{{"name":"W-C {chat}","type":"private_group","id":{},"messages":[{}]}}"#,
            1_000_000_000 + chat,
            ms.join(",")
        ));
        made += n;
        chat += 1;
    }
    Wc { exports, messages }
}

/// Add every export to a new library at `root`, then complete its index.
pub fn add(w: &Wc, root: &Path) -> (Library, usize) {
    let mut lib = Library::create(root).expect("W-C's library is created");
    let mut parts = 0;
    for (i, e) in w.exports.iter().enumerate() {
        let spec = AddSpec::new("telegram/1", format!("wc-{i}"), "public-domain")
            .with_lang(LangTag::new("en").expect("a tag"))
            .with_carry(Carry::Text);
        parts += lib
            .add(&Input::new(e.as_bytes()), &spec, &Caps::DEFAULT)
            .expect("W-C's export is added")
            .parts
            .len();
    }
    lib.complete_index();
    (lib, parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dates_are_the_fixtures() {
        assert_eq!(iso(1_705_312_680), "2024-01-15T09:58:00");
        assert_eq!(iso(1_705_314_225), "2024-01-15T10:23:45");
        assert_eq!(iso(951_782_400), "2000-02-29T00:00:00");
    }
}

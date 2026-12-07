//! One RCAEval RE2 case, read from its files and anonymised (RFC SMYSL-10 §5).
//!
//! A case directory is `<system>/<service>_<fault>/<rep>`, holding `inject_time.txt`,
//! `simple_metrics.csv`, `logs.csv` and, for Online Boutique and Train Ticket, `traces.csv`.
//! Sock Shop has no traces (R1-3, read at M7-P1). The label is in the path and nowhere else the
//! agent can reach: every name the case's own data uses for a service is replaced by `svc-NN`,
//! with the variants a service is spelt by in its logs and traces (R1-7).
//!
//! An M7-P5 case (`TT-M7`, RFC SMYSL-10 A10) has the same files, its logs as `logs.csv.gz`, and
//! `k8s/`, the namespace's objects every 30 s, which become change units ([`crate::k8s`]). Its
//! length is its own (A10-7), not RE2's 24 minutes.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// One metric column: its samples as (unix seconds, raw text).
pub type Column = Vec<(u64, String)>;

/// A case as read, before anonymisation.
pub struct Raw {
    pub system: String,
    /// `<service>_<fault>/<rep>`, relative to the system directory.
    pub rel: String,
    pub root: String,
    pub fault: String,
    /// Unix seconds of the first metric sample: the case's second 0.
    pub t0: u64,
    /// Unix seconds.
    pub inject: u64,
    /// By column name (`<service>_<metric>`).
    pub metrics: BTreeMap<String, Column>,
    /// (unix ms, container, message), in time order.
    pub logs: Vec<(u64, String, String)>,
    /// (unix ms start, service, operation, duration µs); `None` when the system has no traces.
    pub spans: Option<Vec<(u64, String, String, u64)>>,
    /// The case's length, seconds: [`crate::world::CASE_S`] for RE2, the capture's own for M7-P5.
    pub len_s: u64,
    /// The changes `k8s/` holds, in time order; none for RE2.
    pub changes: Vec<crate::k8s::Change>,
}

pub fn csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
        } else {
            match c {
                '"' => quoted = true,
                ',' => row.push(std::mem::take(&mut field)),
                '\r' => {}
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                _ => field.push(c),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// `f` under `dir`, or `f.gz` decompressed: M7-P5 compresses its logs (RFC SMYSL-10 A18-5).
pub fn read(dir: &Path, f: &str) -> Option<String> {
    if let Ok(t) = std::fs::read_to_string(dir.join(f)) {
        return Some(t);
    }
    gunzip(&dir.join(format!("{f}.gz")))
}

/// A gzip file's text, by the system's `gzip -dc`: the harness is an example, and a
/// decompressor as a dependency would show in the crate's dependency tree.
pub fn gunzip(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let out = std::process::Command::new("gzip")
        .arg("-dc")
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

/// A metric column's service and metric: the last `_` splits them (`ts-order-service_cpu`).
pub fn split_column(col: &str) -> Option<(&str, &str)> {
    col.rsplit_once('_')
}

impl Raw {
    /// Read the case at `system_dir/rel`.
    pub fn load(system_dir: &Path, rel: &str) -> Result<Raw, String> {
        let dir = system_dir.join(rel);
        let system = system_dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let (label, _) = rel
            .split_once('/')
            .ok_or_else(|| format!("{rel}: not <service>_<fault>/<rep>"))?;
        let (root, fault) = label
            .rsplit_once('_')
            .ok_or_else(|| format!("{rel}: not <service>_<fault>"))?;
        let need = |f: &str| read(&dir, f).ok_or_else(|| format!("{}: no {f}", dir.display()));
        let inject: u64 = need("inject_time.txt")?
            .trim()
            .parse()
            .map_err(|e| format!("{}: inject_time.txt: {e}", dir.display()))?;
        let rows = csv(&need("simple_metrics.csv")?);
        let head = rows.first().ok_or("simple_metrics.csv is empty")?;
        let mut metrics: BTreeMap<String, Column> = BTreeMap::new();
        let mut t0 = u64::MAX;
        for r in &rows[1..] {
            let Some(ts) = r.first().and_then(|t| t.parse::<f64>().ok()) else {
                continue;
            };
            let ts = ts as u64;
            t0 = t0.min(ts);
            for (j, name) in head.iter().enumerate().skip(1) {
                if split_column(name).is_none() {
                    continue;
                }
                if let Some(v) = r.get(j).map(|v| v.trim()).filter(|v| !v.is_empty()) {
                    metrics
                        .entry(name.clone())
                        .or_default()
                        .push((ts, v.to_string()));
                }
            }
        }
        if t0 == u64::MAX {
            return Err(format!("{}: no metric samples", dir.display()));
        }
        let logs_rows = csv(&need("logs.csv")?);
        let col = |rows: &[Vec<String>], n: &str| -> Result<usize, String> {
            rows.first()
                .and_then(|h| h.iter().position(|x| x == n))
                .ok_or_else(|| format!("{}: no column {n}", dir.display()))
        };
        let (ts, who, msg) = (
            col(&logs_rows, "timestamp")?,
            col(&logs_rows, "container_name")?,
            col(&logs_rows, "message")?,
        );
        let mut logs: Vec<(u64, String, String)> = logs_rows[1..]
            .iter()
            .filter_map(|r| {
                Some((
                    r.get(ts)?.parse::<u64>().ok()? / 1_000_000,
                    r.get(who)?.clone(),
                    r.get(msg)?.clone(),
                ))
            })
            .collect();
        logs.sort();
        let spans = match read(&dir, "traces.csv") {
            None => None,
            Some(text) => {
                let rows = csv(&text);
                let (st, svc, op, dur) = (
                    col(&rows, "startTimeMillis")?,
                    col(&rows, "serviceName")?,
                    col(&rows, "operationName")?,
                    col(&rows, "duration")?,
                );
                let mut v: Vec<(u64, String, String, u64)> = rows[1..]
                    .iter()
                    .filter_map(|r| {
                        Some((
                            r.get(st)?.parse().ok()?,
                            r.get(svc)?.clone(),
                            r.get(op)?.clone(),
                            r.get(dur)?.parse().ok()?,
                        ))
                    })
                    .collect();
                v.sort();
                Some(v)
            }
        };
        // M7-P5: the length is the metrics' own, to the minute; the changes are `k8s/`'s.
        let k8s = dir.join("k8s");
        let (len_s, changes) = if k8s.is_dir() {
            let last = metrics
                .values()
                .filter_map(|c| c.last().map(|x| x.0))
                .max()
                .unwrap_or(t0);
            (
                (last - t0).div_ceil(60) * 60,
                crate::k8s::load(&k8s).map_err(|e| format!("{}: {e}", k8s.display()))?,
            )
        } else {
            (crate::world::CASE_S, Vec::new())
        };
        Ok(Raw {
            system,
            rel: rel.to_string(),
            root: root.to_string(),
            fault: fault.to_string(),
            t0,
            inject,
            metrics,
            logs,
            spans,
            len_s,
            changes,
        })
    }

    /// The services the case's data names: metric columns' and log containers'. Trace service
    /// names are mapped onto these by their variants.
    pub fn services(&self) -> BTreeSet<String> {
        let mut s: BTreeSet<String> = self
            .metrics
            .keys()
            .filter_map(|c| split_column(c).map(|x| x.0.to_string()))
            .collect();
        s.extend(self.logs.iter().map(|l| l.1.clone()));
        s
    }
}

/// The spellings a service goes by (R1-7): its name; without Train Ticket's `ts-` and a
/// `-service` or `service` suffix; each without hyphens; and the bare name with `service` and
/// `-service` appended, as Online Boutique's traces spell `frontend`.
pub fn variants(name: &str) -> BTreeSet<String> {
    let n = name.to_ascii_lowercase();
    let mut out = BTreeSet::new();
    let a = n.strip_prefix("ts-").unwrap_or(&n).to_string();
    let b = a
        .strip_suffix("-service")
        .or_else(|| a.strip_suffix("service"))
        .unwrap_or(&a)
        .to_string();
    // The data's own forms of the bare name: `cart` for `carts`, `recommendations` for
    // `recommendation`, `catalog` for `catalogue` (the M7-P1 survey of RE2's logs).
    let mut bases = BTreeSet::from([b.clone()]);
    if let Some(x) = b.strip_suffix('s') {
        bases.insert(x.to_string());
    } else {
        bases.insert(format!("{b}s"));
    }
    if let Some(x) = b.strip_suffix("ue") {
        bases.insert(x.to_string());
    }
    let mut forms = vec![n.clone(), a.clone()];
    for x in &bases {
        forms.extend([x.clone(), format!("{x}service"), format!("{x}-service")]);
    }
    for v in forms {
        if v.is_empty() {
            continue;
        }
        out.insert(v.replace('-', ""));
        out.insert(v);
    }
    out.retain(|v| v.len() >= 3);
    out
}

/// splitmix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

pub fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// The renaming of one case's services.
pub struct Anon {
    /// Original service → `svc-NN`.
    pub to: BTreeMap<String, String>,
    /// `svc-NN` → original service.
    pub from: BTreeMap<String, String>,
    /// Lower-case variant → `svc-NN`, longest first when matched.
    variants: Vec<(String, String)>,
    /// Token → its renaming: logs repeat their tokens, and each miss scans every variant.
    memo: RefCell<HashMap<String, String>>,
}

impl Anon {
    /// A seeded permutation of `services`, the seed the case's path, so every arm of a case sees
    /// one renaming.
    pub fn new(services: &BTreeSet<String>, seed: &str) -> Anon {
        let mut order: Vec<&String> = services.iter().collect();
        let mut rng = Rng(fnv(seed));
        for i in (1..order.len()).rev() {
            let j = (rng.next() % (i as u64 + 1)) as usize;
            order.swap(i, j);
        }
        let to: BTreeMap<String, String> = order
            .iter()
            .enumerate()
            .map(|(i, s)| ((*s).clone(), format!("svc-{:02}", i + 1)))
            .collect();
        let from = to.iter().map(|(a, b)| (b.clone(), a.clone())).collect();
        // A variant two services share names neither.
        let mut owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (s, anon) in &to {
            for v in variants(s) {
                owners.entry(v).or_default().insert(anon.clone());
            }
        }
        let mut variants: Vec<(String, String)> = owners
            .into_iter()
            .filter(|(_, o)| o.len() == 1)
            .map(|(v, o)| (v, o.into_iter().next().expect("one")))
            .collect();
        variants.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        Anon {
            to,
            from,
            variants,
            memo: RefCell::default(),
        }
    }

    /// The `svc-NN` a name in the data stands for: the service, or one of its variants.
    pub fn of(&self, name: &str) -> Option<&str> {
        if let Some(a) = self.to.get(name) {
            return Some(a);
        }
        let l = name.to_ascii_lowercase();
        self.variants
            .iter()
            .find(|(v, _)| *v == l)
            .map(|(_, a)| a.as_str())
    }

    /// `text` with every service spelling replaced: a whole token (letters, digits, `-`, `_`),
    /// a token that starts with a spelling and a `-` (a pod name), and, for spellings of six
    /// characters or more, any occurrence inside a token, case ignored (`OrderServiceImpl`).
    pub fn text(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut tok = String::new();
        let flush = |tok: &mut String, out: &mut String| {
            if !tok.is_empty() {
                let mut memo = self.memo.borrow_mut();
                match memo.get(tok.as_str()) {
                    Some(t) => out.push_str(t),
                    None => {
                        let t = self.token(tok);
                        out.push_str(&t);
                        memo.insert(std::mem::take(tok), t);
                    }
                }
                tok.clear();
            }
        };
        for c in text.chars() {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                tok.push(c);
            } else {
                flush(&mut tok, &mut out);
                out.push(c);
            }
        }
        flush(&mut tok, &mut out);
        out
    }

    /// A change's text (RFC SMYSL-10 A10-2): [`Anon::text`], then, in each token, any run of
    /// `-`/`_`-separated segments that is a spelling, case ignored. Kubernetes builds names from
    /// service names (`ts-food-mysql`, `FOOD_MYSQL_PORT`), and object names, labels,
    /// environment values and image names are anonymised as service names are. Logs keep
    /// [`Anon::text`]'s rule: there `order_id` is ordinary text.
    pub fn k8s_text(&self, text: &str) -> String {
        let t = self.text(text);
        let mut out = String::with_capacity(t.len());
        let mut tok = String::new();
        for c in t.chars().chain(std::iter::once('\0')) {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                tok.push(c);
                continue;
            }
            out.push_str(&self.segments(&tok));
            tok.clear();
            if c != '\0' {
                out.push(c);
            }
        }
        out
    }

    /// `tok` with each longest run of its segments that is a spelling replaced.
    fn segments(&self, tok: &str) -> String {
        let segs = split_segments(tok);
        let mut out = String::with_capacity(tok.len());
        let mut i = 0;
        'outer: while i < segs.len() {
            for j in (i + 1..=segs.len()).rev() {
                let run = segs[i..j]
                    .iter()
                    .map(|s| s.1.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join("-");
                if let Some((_, a)) = self.variants.iter().find(|(v, _)| *v == run) {
                    out.push_str(segs[i].0);
                    out.push_str(a);
                    i = j;
                    continue 'outer;
                }
            }
            out.push_str(segs[i].0);
            out.push_str(segs[i].1);
            i += 1;
        }
        out
    }

    fn token(&self, tok: &str) -> String {
        let l = tok.to_ascii_lowercase();
        for (v, a) in &self.variants {
            if l == *v {
                return a.clone();
            }
            if l.starts_with(v.as_str()) && l.as_bytes().get(v.len()) == Some(&b'-') {
                return format!("{a}{}", &tok[v.len()..]);
            }
        }
        // Inside a token: long spellings only, so `user` does not eat `username`.
        let mut s = tok.to_string();
        for (v, a) in self.variants.iter().filter(|(v, _)| v.len() >= 6) {
            loop {
                let low = s.to_ascii_lowercase();
                match low.find(v.as_str()) {
                    Some(i) => s.replace_range(i..i + v.len(), a),
                    None => break,
                }
            }
        }
        // CamelCase: a segment that is a spelling, so `CartsController` and `setCurrency` lose
        // the name while `username` keeps it (the segment rule needs a case boundary).
        let segs = camel(&s);
        if segs.len() > 1 {
            let mut out = String::with_capacity(s.len());
            for seg in segs {
                let l = seg.to_ascii_lowercase();
                match self.variants.iter().find(|(v, _)| *v == l) {
                    Some((_, a)) => out.push_str(a),
                    None => out.push_str(seg),
                }
            }
            s = out;
        }
        s
    }

    /// The spellings of `service`, for the leakage check.
    pub fn spellings(&self, service: &str) -> Vec<String> {
        let a = self.to.get(service);
        self.variants
            .iter()
            .filter(|(_, x)| Some(x) == a)
            .map(|(v, _)| v.clone())
            .collect()
    }
}

/// A token's CamelCase segments: a boundary before an upper-case letter that follows a
/// lower-case letter or a digit.
pub fn camel(tok: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev: Option<char> = None;
    for (i, c) in tok.char_indices() {
        if c.is_ascii_uppercase()
            && prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit())
        {
            out.push(&tok[start..i]);
            start = i;
        }
        prev = Some(c);
    }
    out.push(&tok[start..]);
    out
}

fn tok_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// The byte length of `text` cut to at most `max` bytes at a token boundary (RFC SMYSL-10
/// A21-1). A cut inside a token makes a new one, `order0_` cut to `order`, after the renaming
/// ran; so the token the cut would split is dropped whole. A text that fits is not cut.
pub fn cut_whole(text: &str, max: usize) -> usize {
    if text.len() <= max {
        return text.len();
    }
    let mut cut = max;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let splits = |i: usize| {
        text[..i].chars().next_back().is_some_and(tok_char)
            && text[i..].chars().next().is_some_and(tok_char)
    };
    while cut > 0 && splits(cut) {
        cut -= text[..cut].chars().next_back().map_or(1, char::len_utf8);
    }
    cut
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .filter(|t| !t.is_empty())
}

/// Where a leak of `root`'s name is in `text`, if anywhere: a whole token or a CamelCase segment
/// equal to a spelling, or a spelling of six characters or more inside a token.
pub fn leak(text: &str, spellings: &[String]) -> Option<String> {
    for tok in tokens(text) {
        let low = tok.to_ascii_lowercase();
        for v in spellings {
            if low == *v
                || (v.len() >= 6 && low.contains(v.as_str()))
                || camel(tok).iter().any(|s| s.eq_ignore_ascii_case(v))
            {
                return Some(tok.to_string());
            }
        }
    }
    None
}

/// A token's segments, each with the separator before it (`""` for the first).
fn split_segments(tok: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut sep = "";
    let mut start = 0;
    for (i, c) in tok.char_indices() {
        if c == '-' || c == '_' {
            out.push((sep, &tok[start..i]));
            sep = &tok[i..=i];
            start = i + 1;
        }
    }
    out.push((sep, &tok[start..]));
    out
}

/// [`leak`], plus a run of a token's `-`/`_`-separated segments that is a spelling: the rule
/// [`Anon::k8s_text`] renames by, for the `changes` tool's results.
pub fn leak_k8s(text: &str, spellings: &[String]) -> Option<String> {
    if let Some(v) = leak(text, spellings) {
        return Some(v);
    }
    for tok in tokens(text) {
        let segs: Vec<String> = split_segments(tok)
            .iter()
            .map(|s| s.1.to_ascii_lowercase())
            .collect();
        for i in 0..segs.len() {
            for j in i + 1..=segs.len() {
                if spellings.contains(&segs[i..j].join("-")) {
                    return Some(tok.to_string());
                }
            }
        }
    }
    None
}

/// The tokens of `text` that hold `stem` anywhere, ignoring case: what the renaming leaves of a
/// root's name, reported apart from [`leak`] so the check does not rest on the renaming's rules.
pub fn residue<'a>(text: &'a str, stem: &str) -> Vec<&'a str> {
    tokens(text)
        .filter(|t| t.to_ascii_lowercase().contains(stem))
        .collect()
}

/// A service's bare stem: no `ts-`, no `service`, no plural `s`, no `ue`.
pub fn stem(service: &str) -> String {
    let n = service.to_ascii_lowercase();
    let a = n.strip_prefix("ts-").unwrap_or(&n);
    let b = a
        .strip_suffix("-service")
        .or_else(|| a.strip_suffix("service"))
        .unwrap_or(a);
    let b = b.strip_suffix('s').unwrap_or(b);
    b.strip_suffix("ue").unwrap_or(b).to_string()
}

/// The case directories under `system_dir`, as `<service>_<fault>/<rep>`, sorted.
pub fn list(system_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(system_dir) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    dirs.sort();
    for d in dirs {
        let name = d
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !d.is_dir() || name.rsplit_once('_').is_none() {
            continue;
        }
        let mut reps: Vec<String> = std::fs::read_dir(&d)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .filter(|e| e.path().is_dir())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
                    .collect()
            })
            .unwrap_or_default();
        reps.sort();
        out.extend(reps.into_iter().map(|r| format!("{name}/{r}")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_never_makes_a_token() {
        // A21-1: M7-P5c's check found `order0_.id` cut to `order`, ts-order-service's name.
        let t = "select order0_.id as <*> order0_.account_id";
        let c = cut_whole(t, 30);
        assert_eq!(&t[..c], "select order0_.id as <*> ");
        let spell = vec!["order".to_string()];
        for max in 0..=t.len() {
            assert_eq!(leak(&t[..cut_whole(t, max)], &spell), None, "cut at {max}");
        }
        assert_eq!(cut_whole(t, t.len()), t.len());
        assert_eq!(cut_whole("abc de", 5), 4);
        assert_eq!(cut_whole("aé", 2), 1);
        assert_eq!(cut_whole("abcdef", 3), 0);
    }

    #[test]
    fn variants_cover_the_spellings_the_data_uses() {
        let v = variants("ts-order-service");
        for s in ["ts-order-service", "order-service", "orderservice", "order"] {
            assert!(v.contains(s), "{s}");
        }
        assert!(variants("frontend").contains("frontendservice"));
        assert!(variants("front-end").contains("frontend"));
    }

    #[test]
    fn renaming_catches_the_forms_sock_shop_and_online_boutique_use() {
        let s: BTreeSet<String> = [
            "carts",
            "carts-db",
            "catalogue",
            "recommendationservice",
            "user",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let a = Anon::new(&s, "y");
        let (c, cd, k, r, u) = (
            &a.to["carts"],
            &a.to["carts-db"],
            &a.to["catalogue"],
            &a.to["recommendationservice"],
            &a.to["user"],
        );
        let t = a.text("cart Carts CartResource CartsController carts-db catalog ListRecommendations username GetUsers");
        assert_eq!(
            t,
            format!("{c} {c} {c}Resource {c}Controller {cd} {k} List{r} username Get{u}")
        );
        assert_eq!(leak(&t, &a.spellings("carts")), None);
        assert_eq!(
            leak("a CartResource", &a.spellings("carts")),
            Some("CartResource".into())
        );
        assert_eq!(residue(&t, &stem("user")), vec!["username"]);
    }

    #[test]
    fn renaming_replaces_tokens_pods_and_class_names() {
        let s: BTreeSet<String> = ["ts-order-service", "ts-order-other-service", "carts"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let a = Anon::new(&s, "x");
        let o = a.to["ts-order-service"].clone();
        let oo = a.to["ts-order-other-service"].clone();
        let t = a.text(
            "GET /api/v1/orderservice/order from ts-order-service-7d9f-abc, \
             OrderServiceImpl; ts-order-other-service ok",
        );
        assert_eq!(
            t,
            format!("GET /api/v1/{o}/{o} from {o}-7d9f-abc, {o}Impl; {oo} ok")
        );
        assert_eq!(leak(&t, &a.spellings("ts-order-service")), None);
        assert!(leak("hello orderservice", &a.spellings("ts-order-service")).is_some());
    }

    /// A change's text loses a service's name inside Kubernetes names too (RFC SMYSL-10 A10-2):
    /// an env key, a secret name, an image; and the segment rule finds what is left.
    #[test]
    fn a_change_loses_the_name_inside_kubernetes_names() {
        let s: BTreeSet<String> = ["ts-food-service", "ts-station-food-service"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let a = Anon::new(&s, "x");
        let f = a.to["ts-food-service"].clone();
        let t = a.k8s_text(
            "deployment/ts-food-service replace /spec/template/spec/containers/ts-food-service\
             /env/FOOD_MYSQL_PORT/value 3306 -> 3307; secret ts-food-mysql; \
             image codewisdom/ts-food-service:1.0",
        );
        assert_eq!(
            t,
            format!(
                "deployment/{f} replace /spec/template/spec/containers/{f}\
                 /env/{f}_MYSQL_PORT/value 3306 -> 3307; secret ts-{f}-mysql; \
                 image codewisdom/{f}:1.0"
            )
        );
        let sp = a.spellings("ts-food-service");
        assert_eq!(leak_k8s(&t, &sp), None);
        assert_eq!(leak("FOOD_MYSQL_PORT", &sp), None, "the log rule misses it");
        assert_eq!(
            leak_k8s("FOOD_MYSQL_PORT", &sp),
            Some("FOOD_MYSQL_PORT".into())
        );
    }
}

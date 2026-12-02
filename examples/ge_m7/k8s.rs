//! An M7-P5 case's `k8s/` as change units (RFC SMYSL-10 A10-2).
//!
//! `k8s/` holds the namespace's objects every 30 s, one `kubectl get -o json` list per file,
//! named by its unix second, plain or gzipped (A18-5). Each snapshot is read by `k8s/1` under
//! the built-in profiles for the kinds that have one (Deployment, Service, Pod), and recorded
//! after the same object's previous snapshot by [`smysl::tel::snapshot::record`]: SMYSL-3 §8's
//! diff, with its noise filters, gives the `x.tel/change` and `x.tel/recreate` units. ReplicaSets
//! and ConfigMaps have no built-in profile and give none. The first snapshot of an object is its
//! baseline, so a change is what moved after the capture began. `Secret`s are never captured.

use std::collections::BTreeMap;
use std::path::Path;

use smysl::surface::hjson::HValue;
use smysl::tel::json::Json;
use smysl::tel::profile::{builtin, Profile};
use smysl::tel::readers::k8s;
use smysl::tel::snapshot::{reader_field, record, Prev};
use smysl::{Mid, UnitCore};

/// The profiles a snapshot is read under.
const PROFILES: &[&str] = &["k8s-deployments/1", "k8s-services/1", "k8s-pods/1"];

/// One change, as the `changes` tool shows it before anonymisation.
#[derive(Debug, Clone)]
pub struct Change {
    /// The snapshot that showed it, unix ms.
    pub at_ms: u64,
    /// `deployment/ts-food-service`.
    pub object: String,
    /// `add`, `remove`, `replace`, or `recreate`.
    pub op: String,
    pub pointer: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub unit: UnitCore,
}

/// A text field of a change unit's payload.
fn field(unit: &UnitCore, key: &str) -> Option<String> {
    let o = smysl::surface::payload_to_object(unit.payload.as_deref()?).ok()?;
    match o.get(key).map(|v| &v.value) {
        Some(HValue::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// `k8s/<group>/<version>/<kind>/<ns>/<name>` → `<kind>/<name>`.
fn object_of(alias: &str) -> String {
    let parts: Vec<&str> = alias.split('/').collect();
    match parts.as_slice() {
        [.., kind, _ns, name] => format!("{kind}/{name}"),
        _ => alias.to_string(),
    }
}

/// The snapshot files of `dir`, by their unix second.
fn files(dir: &Path) -> Result<Vec<(u64, std::path::PathBuf)>, String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let p = e.map_err(|e| e.to_string())?.path();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let stem = name
            .strip_suffix(".json.gz")
            .or_else(|| name.strip_suffix(".json"));
        if let Some(t) = stem.and_then(|s| s.parse::<u64>().ok()) {
            out.push((t, p));
        }
    }
    out.sort();
    Ok(out)
}

/// One snapshot's text.
pub fn text(path: &Path) -> Result<String, String> {
    if path.extension().is_some_and(|x| x == "gz") {
        crate::case::gunzip(path).ok_or_else(|| format!("{}: not gzip text", path.display()))
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// The changes in `dir`'s snapshots, in time order, then pointer order.
pub fn load(dir: &Path) -> Result<Vec<Change>, String> {
    let profiles: Vec<Profile> = PROFILES
        .iter()
        .map(|n| builtin(n).ok_or_else(|| format!("no built-in profile {n}")))
        .collect::<Result<_, _>>()?;
    let readers: Vec<String> = profiles
        .iter()
        .map(|p| reader_field(k8s::ID, p, &[]))
        .collect();
    // By alias: the previous snapshot's object and manifest.
    let mut prev: BTreeMap<String, (Json, Mid)> = BTreeMap::new();
    let mut out = Vec::new();
    for (t, path) in files(dir)? {
        let input = text(&path)?;
        let at_ms = t * 1000;
        for (profile, reader) in profiles.iter().zip(&readers) {
            let read =
                k8s::read(&input, profile).map_err(|e| format!("{}: {e}", path.display()))?;
            for obj in read.objects {
                let p = prev.get(&obj.alias).map(|(doc, mid)| Prev {
                    doc,
                    mid: *mid,
                    reader,
                });
                let rec = record(&obj, p, profile, reader, "unknown", None, at_ms)
                    .map_err(|e| format!("{}: {}: {e}", path.display(), obj.alias))?;
                if let Some(d) = rec.diff {
                    for unit in d.units {
                        let recreate = matches!(&unit.schema,
                            smysl::SchemaId::Extension(s) if s == smysl::schemas::tel::RECREATE);
                        out.push(Change {
                            at_ms,
                            object: object_of(&obj.alias),
                            op: if recreate {
                                "recreate".into()
                            } else {
                                field(&unit, "tel:op").unwrap_or_default()
                            },
                            pointer: field(&unit, "tel:pointer").unwrap_or_default(),
                            from: field(&unit, "tel:from"),
                            to: field(&unit, "tel:to"),
                            unit,
                        });
                    }
                }
                if let Some(m) = rec.manifest {
                    prev.insert(obj.alias.clone(), (obj.doc, m.mid()));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deployment(env: &str) -> String {
        format!(
            r#"{{"kind":"List","items":[{{"apiVersion":"apps/v1","kind":"Deployment",
            "metadata":{{"name":"ts-food-service","namespace":"tt","uid":"u1",
            "resourceVersion":"{env}"}},
            "spec":{{"replicas":1,"template":{{"spec":{{"containers":[{{"name":"ts-food-service",
            "image":"codewisdom/ts-food-service:1.0","env":[{{"name":"FOOD_MYSQL_PORT","value":"{env}"}}]}}]}}}}}},
            "status":{{"readyReplicas":1}}}}]}}"#
        )
    }

    /// Two snapshots that differ in one env value give one change at that pointer; the
    /// resourceVersion that moved with it is noise.
    #[test]
    fn an_env_change_is_one_change() {
        let dir = std::env::temp_dir().join(format!("ge_m7_k8s_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("100.json"), deployment("3306")).unwrap();
        std::fs::write(dir.join("130.json"), deployment("3306")).unwrap();
        std::fs::write(dir.join("160.json"), deployment("3307")).unwrap();
        let c = load(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].at_ms, 160_000);
        assert_eq!(c[0].object, "deployment/ts-food-service");
        assert_eq!(c[0].op, "replace");
        assert!(
            c[0].pointer.ends_with("/env/FOOD_MYSQL_PORT/value"),
            "{}",
            c[0].pointer
        );
        assert_eq!(c[0].from.as_deref(), Some("3306"));
        assert_eq!(c[0].to.as_deref(), Some("3307"));
    }
}

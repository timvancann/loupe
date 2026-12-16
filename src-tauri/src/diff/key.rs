//! Key inference (D4), first match wins:
//! 1. a `primary_key` constraint, model-level or on a column;
//! 2. `unique_key` in the config, when it is a string or a list of plain column names;
//! 3. a column that has both a `unique` and a `not_null` test.
//!
//! A snapshot keeps every version of a row, so its `unique_key` repeats; its key is dbt's own row
//! id `dbt_scd_id` instead. With no key, the compare falls back to counts, schema, nulls and
//! distinct values.

use super::manifest::{Constraint, DiffManifest, Node};
use crate::types::KeySource;

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// As the manifest names them; matched to the warehouse's names case-insensitively.
    pub columns: Vec<String>,
    pub source: KeySource,
}

/// A bare identifier: what a key column must be before it goes into SQL (quoted).
pub fn plain(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn is_pk(c: &Constraint) -> bool {
    c.kind.as_deref() == Some("primary_key")
}

pub fn infer(m: &DiffManifest, unique_id: &str) -> Option<Key> {
    let node = m.nodes.get(unique_id)?;
    if node.resource_type == "snapshot" {
        return Some(Key {
            columns: vec!["dbt_scd_id".into()],
            source: KeySource::SnapshotId,
        });
    }
    primary_key(node)
        .map(|columns| Key {
            columns,
            source: KeySource::PrimaryKey,
        })
        .or_else(|| {
            unique_key(node).map(|columns| Key {
                columns,
                source: KeySource::UniqueKey,
            })
        })
        .or_else(|| {
            tested_key(m, node).map(|c| Key {
                columns: vec![c],
                source: KeySource::Tests,
            })
        })
}

fn primary_key(node: &Node) -> Option<Vec<String>> {
    let model_level = node
        .constraints
        .iter()
        .flatten()
        .filter(|c| is_pk(c))
        .find_map(|c| c.columns.clone().filter(|cols| !cols.is_empty()));
    let cols = model_level.or_else(|| {
        let on_columns: Vec<String> = node
            .columns
            .iter()
            .flat_map(|m| m.0.iter())
            .filter(|(_, c)| c.constraints.iter().flatten().any(is_pk))
            .map(|(k, c)| c.name.clone().unwrap_or_else(|| k.clone()))
            .collect();
        (!on_columns.is_empty()).then_some(on_columns)
    })?;
    cols.iter().all(|c| plain(c)).then_some(cols)
}

fn unique_key(node: &Node) -> Option<Vec<String>> {
    let v = node.config.as_ref()?.unique_key.as_ref()?;
    let cols: Vec<String> = match v {
        serde_json::Value::String(s) => vec![s.trim().to_string()],
        serde_json::Value::Array(a) => a
            .iter()
            .map(|x| x.as_str().map(|s| s.trim().to_string()))
            .collect::<Option<_>>()?,
        _ => return None,
    };
    (!cols.is_empty() && cols.iter().all(|c| plain(c))).then_some(cols)
}

/// The first column (in the model's column order, then by name) with both tests.
fn tested_key(m: &DiffManifest, node: &Node) -> Option<String> {
    let tests = |name: &str| -> Vec<String> {
        let mut v: Vec<String> = m
            .nodes
            .values()
            .filter(|t| t.resource_type == "test" && t.test_name() == Some(name))
            .filter(|t| t.tested_node() == Some(node.unique_id.as_str()))
            .filter_map(|t| t.column_name.clone())
            .filter(|c| plain(c))
            .collect();
        v.sort();
        v
    };
    let not_null = tests("not_null");
    let both: Vec<String> = tests("unique")
        .into_iter()
        .filter(|u| not_null.iter().any(|n| n.eq_ignore_ascii_case(u)))
        .collect();
    let order: Vec<String> = node
        .columns
        .iter()
        .flat_map(|m| m.0.iter())
        .map(|(k, c)| c.name.clone().unwrap_or_else(|| k.clone()))
        .collect();
    order
        .iter()
        .find(|c| both.iter().any(|b| b.eq_ignore_ascii_case(c)))
        .cloned()
        .or_else(|| both.first().cloned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest(nodes: serde_json::Value) -> DiffManifest {
        serde_json::from_value(json!({ "nodes": nodes })).unwrap()
    }

    fn test(name: &str, col: &str, on: &str) -> serde_json::Value {
        json!({
            "unique_id": format!("test.p.{name}_{col}"), "resource_type": "test",
            "test_metadata": {"name": name}, "column_name": col, "attached_node": on,
            "depends_on": {"nodes": [on]}
        })
    }

    fn model(extra: serde_json::Value) -> serde_json::Value {
        let mut m = json!({"unique_id": "model.p.m", "resource_type": "model",
            "columns": {"id": {"name": "id"}, "code": {"name": "code"}}});
        m.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        m
    }

    fn key(m: &DiffManifest) -> Option<(Vec<String>, KeySource)> {
        infer(m, "model.p.m").map(|k| (k.columns, k.source))
    }

    #[test]
    fn primary_key_constraint_wins() {
        let m = manifest(json!({
            "model.p.m": model(json!({
                "constraints": [{"type": "not_null", "columns": ["code"]},
                                {"type": "primary_key", "columns": ["id", "code"]}],
                "config": {"unique_key": "code"}
            })),
            "t1": test("unique", "code", "model.p.m"),
            "t2": test("not_null", "code", "model.p.m"),
        }));
        assert_eq!(
            key(&m),
            Some((vec!["id".into(), "code".into()], KeySource::PrimaryKey))
        );
        // on a column
        let m = manifest(json!({"model.p.m": {
            "unique_id": "model.p.m", "resource_type": "model",
            "columns": {"id": {"name": "id"},
                        "code": {"name": "code", "constraints": [{"type": "primary_key"}]}}
        }}));
        assert_eq!(key(&m), Some((vec!["code".into()], KeySource::PrimaryKey)));
    }

    #[test]
    fn unique_key_when_plain() {
        let m = manifest(json!({"model.p.m": model(json!({"config": {"unique_key": "id"}}))}));
        assert_eq!(key(&m), Some((vec!["id".into()], KeySource::UniqueKey)));
        let m = manifest(json!({"model.p.m": model(json!({"config": {"unique_key": ["id", "code"]}}))}));
        assert_eq!(
            key(&m),
            Some((vec!["id".into(), "code".into()], KeySource::UniqueKey))
        );
        // an expression is not a key; falls through to tests, then to none
        for uk in [json!("id || '-' || code"), json!(["id", 3]), json!([]), json!(null)] {
            let m = manifest(json!({"model.p.m": model(json!({"config": {"unique_key": uk}}))}));
            assert_eq!(key(&m), None, "{uk}");
        }
    }

    #[test]
    fn unique_and_not_null_tests() {
        let tests = json!({
            "a": test("unique", "code", "model.p.m"),
            "b": test("not_null", "code", "model.p.m"),
            "c": test("unique", "id", "model.p.m"),
            "d": test("not_null", "id", "model.p.m"),
            // on another model, or only one of the two
            "e": test("not_null", "zzz", "model.p.other"),
            "f": test("unique", "zzz", "model.p.m"),
        });
        // from text: a json! object would sort the columns by name
        let text = format!(
            r#"{{"nodes": {{"model.p.m": {{"unique_id": "model.p.m", "resource_type": "model",
                "columns": {{"id": {{"name": "id"}}, "code": {{"name": "code"}}}}}},
                {}}}}}"#,
            &tests.to_string()[1..tests.to_string().len() - 1]
        );
        let m = DiffManifest::from_slice(text.as_bytes()).unwrap();
        // the model's column order: id before code
        assert_eq!(key(&m), Some((vec!["id".into()], KeySource::Tests)));
        let m = manifest(json!({
            "model.p.m": model(json!({})),
            "a": test("unique", "code", "model.p.m"),
            "f": test("not_null", "id", "model.p.m"),
        }));
        assert_eq!(key(&m), None);
    }

    #[test]
    fn snapshots_use_their_row_id() {
        let m = manifest(json!({"snapshot.p.s": {"unique_id": "snapshot.p.s",
            "resource_type": "snapshot", "config": {"unique_key": "id"}}}));
        let k = infer(&m, "snapshot.p.s").unwrap();
        assert_eq!(k.columns, vec!["dbt_scd_id"]);
        assert_eq!(k.source, KeySource::SnapshotId);
        assert_eq!(infer(&m, "model.p.missing"), None);
    }

    #[test]
    fn plain_names() {
        for ok in ["id", "_x", "Order_ID", "a$1"] {
            assert!(plain(ok), "{ok}");
        }
        for bad in ["", "1a", "a b", "a\"b", "a-b", "lower(id)"] {
            assert!(!plain(bad), "{bad}");
        }
    }
}

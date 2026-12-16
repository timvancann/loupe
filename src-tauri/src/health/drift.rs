//! Schema drift (plan Task 7, changes spec §3.4): raw manifest `columns` against catalog.json,
//! case-insensitive, with type normalisation, into `DriftPayload` rows.
//!
//! The raw manifest is used, not the index (which merges catalog columns in). Only the root
//! project's models, seeds, snapshots and sources are compared: package drift is not the
//! user's to fix.

use crate::artifacts::manifest::{Manifest, Node};
use crate::types::{DriftKind, DriftPayload, DriftRow, HealthStatus};
use crate::util::parse_ts;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub metadata: CatalogMeta,
    pub nodes: HashMap<String, Entry>,
    pub sources: HashMap<String, Entry>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CatalogMeta {
    pub generated_at: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub columns: HashMap<String, Column>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Column {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: Option<String>,
}

impl Catalog {
    pub fn from_slice(b: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(b)
    }
    fn entry(&self, id: &str) -> Option<&Entry> {
        self.nodes.get(id).or_else(|| self.sources.get(id))
    }
}

/// Lower case, drop `(...)`, then map synonyms: `varchar(16777216)` equals `text`,
/// `number(38,0)` equals `int`.
pub fn normalize_type(t: &str) -> String {
    let lower = t.trim().to_lowercase();
    let base = match lower.find('(') {
        Some(i) => {
            let rest = lower[i..]
                .find(')')
                .map(|j| &lower[i + j + 1..])
                .unwrap_or("");
            format!("{}{}", &lower[..i], rest)
        }
        None => lower,
    };
    let base = base.split_whitespace().collect::<Vec<_>>().join(" ");
    match base.as_str() {
        "text" | "string" | "varchar" | "char" | "character varying" | "character" => {
            "varchar".into()
        }
        "number" | "numeric" | "decimal" | "int" | "integer" | "bigint" | "smallint" => {
            "number".into()
        }
        "timestamp_ntz" | "timestamp without time zone" | "datetime" => "timestamp_ntz".into(),
        "float" | "double" | "real" | "float8" | "double precision" => "float".into(),
        "boolean" | "bool" => "boolean".into(),
        _ => base,
    }
}

const COMPARED: [&str; 4] = ["model", "seed", "snapshot", "source"];

fn kind_rank(k: DriftKind) -> u8 {
    match k {
        DriftKind::MissingInWarehouse => 0,
        DriftKind::TypeDiffers => 1,
        DriftKind::NotBuilt => 2,
        DriftKind::Undocumented => 3,
    }
}

fn label(n: &Node) -> String {
    match (n.resource_type.as_str(), &n.source_name) {
        ("source", Some(s)) => format!("{s}.{}", n.name),
        _ => n.name.clone(),
    }
}

/// The drift rows. `built` maps node ids to the newest successful local `completed_at`
/// (`store::successful_nodes`), for the out-of-date rule (changes spec D7).
pub fn compute(
    m: &Manifest,
    catalog: &Catalog,
    built: &HashMap<String, Option<String>>,
) -> DriftPayload {
    let project = m.metadata.project_name.as_deref();
    let mut rows = Vec::new();
    for n in m.nodes.values().chain(m.sources.values()) {
        if !COMPARED.contains(&n.resource_type.as_str()) {
            continue;
        }
        if project.is_some_and(|p| p != n.package_name) {
            continue;
        }
        let row =
            |kind, column: Option<String>, yaml: Option<String>, wh: Option<String>| DriftRow {
                unique_id: n.unique_id.clone(),
                name: label(n),
                path: n.original_file_path.clone(),
                kind,
                column,
                yaml_type: yaml,
                warehouse_type: wh,
            };
        let Some(entry) = catalog.entry(&n.unique_id) else {
            if n.typed_config().materialized.as_deref() != Some("ephemeral") {
                rows.push(row(DriftKind::NotBuilt, None, None, None));
            }
            continue;
        };
        let wh: HashMap<String, &Column> = entry
            .columns
            .iter()
            .map(|(k, c)| {
                let name = if c.name.is_empty() { k } else { &c.name };
                (name.to_lowercase(), c)
            })
            .collect();
        let mut documented = std::collections::HashSet::new();
        for (key, c) in &n.columns.0 {
            let name = if c.name.is_empty() { key } else { &c.name };
            let lower = name.to_lowercase();
            documented.insert(lower.clone());
            match wh.get(&lower) {
                None => rows.push(row(
                    DriftKind::MissingInWarehouse,
                    Some(name.clone()),
                    c.data_type.clone(),
                    None,
                )),
                Some(w) => {
                    if let (Some(y), Some(t)) = (c.data_type.as_deref(), w.data_type.as_deref()) {
                        if normalize_type(y) != normalize_type(t) {
                            rows.push(row(
                                DriftKind::TypeDiffers,
                                Some(name.clone()),
                                Some(y.to_string()),
                                Some(t.to_string()),
                            ));
                        }
                    }
                }
            }
        }
        let mut undoc: Vec<(&String, &&Column)> = wh
            .iter()
            .filter(|(k, _)| !documented.contains(*k))
            .collect();
        undoc.sort_by(|a, b| a.0.cmp(b.0));
        for (k, c) in undoc {
            let name = if c.name.is_empty() {
                k.clone()
            } else {
                c.name.clone()
            };
            rows.push(row(
                DriftKind::Undocumented,
                Some(name),
                None,
                c.data_type.clone(),
            ));
        }
    }
    rows.sort_by(|a, b| {
        (kind_rank(a.kind), &a.name, &a.column).cmp(&(kind_rank(b.kind), &b.name, &b.column))
    });
    let catalog_at = catalog.metadata.generated_at.clone();
    let stale = catalog_at.as_deref().and_then(parse_ts).is_some_and(|cat| {
        rows.iter().any(|r| {
            built
                .get(&r.unique_id)
                .and_then(|t| t.as_deref())
                .and_then(parse_ts)
                .is_some_and(|t| t > cat)
        })
    });
    DriftPayload {
        catalog_at,
        stale,
        rows,
    }
}

/// Status and summary: warn for missing columns or type differences (real breakage), else ok.
pub fn status(p: &DriftPayload) -> (HealthStatus, String) {
    let count = |k: DriftKind| p.rows.iter().filter(|r| r.kind == k).count();
    let (missing, types, not_built) = (
        count(DriftKind::MissingInWarehouse),
        count(DriftKind::TypeDiffers),
        count(DriftKind::NotBuilt),
    );
    let mut parts = Vec::new();
    if missing > 0 {
        parts.push(format!(
            "{missing} documented column{} missing in warehouse",
            if missing == 1 { "" } else { "s" }
        ));
    }
    if types > 0 {
        parts.push(format!(
            "{types} type{} differ{}",
            if types == 1 { "" } else { "s" },
            if types == 1 { "s" } else { "" }
        ));
    }
    if not_built > 0 {
        parts.push(format!("{not_built} not built yet"));
    }
    let s = if missing + types > 0 {
        HealthStatus::Warn
    } else {
        HealthStatus::Success
    };
    if parts.is_empty() {
        parts.push("no drift".into());
    }
    (s, parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalisation_table() {
        let same = [
            ("VARCHAR(16777216)", "text"),
            ("varchar", "string"),
            ("character varying(20)", "char"),
            ("NUMBER(38,0)", "int"),
            ("numeric(10, 2)", "bigint"),
            ("decimal", "smallint"),
            ("TIMESTAMP_NTZ(9)", "timestamp without time zone"),
            ("datetime", "timestamp_ntz"),
            ("FLOAT", "double"),
            ("real", "float8"),
            ("BOOLEAN", "bool"),
            ("DATE", "date"),
        ];
        for (a, b) in same {
            assert_eq!(normalize_type(a), normalize_type(b), "{a} vs {b}");
        }
        assert_ne!(normalize_type("varchar"), normalize_type("number"));
        assert_ne!(
            normalize_type("timestamp_tz"),
            normalize_type("timestamp_ntz")
        );
    }

    fn fixture() -> (Manifest, Catalog) {
        let m: Manifest = serde_json::from_value(json!({
            "metadata": {"project_name": "p"},
            "nodes": {
                "model.p.orders": {"unique_id": "model.p.orders", "resource_type": "model",
                    "name": "orders", "package_name": "p",
                    "original_file_path": "models/marts/orders.sql",
                    "config": {"materialized": "table"},
                    "columns": {
                        "ORDER_ID": {"name": "ORDER_ID", "data_type": "int"},
                        "amount": {"name": "amount", "data_type": "varchar"},
                        "gone": {"name": "gone"}
                    }},
                "model.p.eph": {"unique_id": "model.p.eph", "resource_type": "model",
                    "name": "eph", "package_name": "p", "config": {"materialized": "ephemeral"}},
                "model.p.unbuilt": {"unique_id": "model.p.unbuilt", "resource_type": "model",
                    "name": "unbuilt", "package_name": "p", "config": {"materialized": "view"}},
                "model.pkg.other": {"unique_id": "model.pkg.other", "resource_type": "model",
                    "name": "other", "package_name": "pkg"},
                "test.p.t": {"unique_id": "test.p.t", "resource_type": "test",
                    "name": "t", "package_name": "p"}
            },
            "sources": {
                "source.p.raw.pay": {"unique_id": "source.p.raw.pay", "resource_type": "source",
                    "name": "pay", "source_name": "raw", "package_name": "p",
                    "columns": {"id": {"name": "id", "data_type": "number(38,0)"}}}
            }
        }))
        .unwrap();
        let c: Catalog = serde_json::from_value(json!({
            "metadata": {"generated_at": "2026-12-10T10:00:00Z"},
            "nodes": {"model.p.orders": {"columns": {
                "ORDER_ID": {"name": "ORDER_ID", "type": "NUMBER(38,0)"},
                "AMOUNT": {"name": "AMOUNT", "type": "FLOAT"},
                "EXTRA": {"name": "EXTRA", "type": "TEXT"}
            }}},
            "sources": {"source.p.raw.pay": {"columns": {"ID": {"name": "ID", "type": "BIGINT"}}}}
        }))
        .unwrap();
        (m, c)
    }

    #[test]
    fn each_kind_and_ephemeral_exclusion() {
        let (m, c) = fixture();
        let p = compute(&m, &c, &HashMap::new());
        let got: Vec<(DriftKind, &str, Option<&str>)> = p
            .rows
            .iter()
            .map(|r| (r.kind, r.name.as_str(), r.column.as_deref()))
            .collect();
        assert_eq!(
            got,
            vec![
                (DriftKind::MissingInWarehouse, "orders", Some("gone")),
                (DriftKind::TypeDiffers, "orders", Some("amount")),
                (DriftKind::NotBuilt, "unbuilt", None),
                (DriftKind::Undocumented, "orders", Some("EXTRA")),
            ]
        );
        let td = &p.rows[1];
        assert_eq!(td.yaml_type.as_deref(), Some("varchar"));
        assert_eq!(td.warehouse_type.as_deref(), Some("FLOAT"));
        assert_eq!(p.rows[0].path.as_deref(), Some("models/marts/orders.sql"));
        assert_eq!(p.catalog_at.as_deref(), Some("2026-12-10T10:00:00Z"));
        assert!(!p.stale);
        assert_eq!(
            status(&p),
            (
                HealthStatus::Warn,
                "1 documented column missing in warehouse, 1 type differs, 1 not built yet"
                    .to_string()
            )
        );
    }

    #[test]
    fn out_of_date_when_a_reported_node_was_built_after_the_catalog() {
        let (m, c) = fixture();
        let before = HashMap::from([(
            "model.p.orders".to_string(),
            Some("2026-12-10T09:00:00Z".to_string()),
        )]);
        assert!(!compute(&m, &c, &before).stale);
        let after = HashMap::from([(
            "model.p.orders".to_string(),
            Some("2026-12-10T11:00:00Z".to_string()),
        )]);
        assert!(compute(&m, &c, &after).stale);
        // a node without drift rows does not count
        let other = HashMap::from([(
            "source.p.raw.pay".to_string(),
            Some("2026-12-11T00:00:00Z".to_string()),
        )]);
        assert!(!compute(&m, &c, &other).stale);
    }
}

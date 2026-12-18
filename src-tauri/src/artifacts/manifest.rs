//! Slim typed view of `manifest.json` (v12). Only the fields loupe uses are declared; serde
//! skips the rest (docs, semantic layer).

use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Manifest {
    pub metadata: Metadata,
    pub nodes: HashMap<String, Node>,
    pub sources: HashMap<String, Node>,
    pub exposures: HashMap<String, Node>,
    pub unit_tests: HashMap<String, Node>,
    // Counted only (project home tiles).
    pub semantic_models: KeySet,
    pub metrics: KeySet,
    pub saved_queries: KeySet,
    pub macros: HashMap<String, Macro>,
    pub groups: HashMap<String, Group>,
}

/// A group: its name is what nodes' `group` refers to.
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Group {
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    pub owner: Option<Owner>,
}

/// A model or column constraint as dbt writes it.
#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Constraint {
    #[serde(rename = "type", deserialize_with = "null_default")]
    pub kind: String,
    pub expression: Option<String>,
    pub to: Option<String>,
    #[serde(deserialize_with = "null_default")]
    pub to_columns: Vec<String>,
    pub name: Option<String>,
    /// Model-level constraints: the columns they cover.
    #[serde(deserialize_with = "null_default")]
    pub columns: Vec<String>,
}

/// Source freshness limits, as `{count, period}`.
#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct FreshnessLimit {
    pub count: Option<f64>,
    pub period: Option<String>,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Freshness {
    pub warn_after: Option<FreshnessLimit>,
    pub error_after: Option<FreshnessLimit>,
}

/// A macro: the project's, an installed package's or dbt's own.
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Macro {
    pub unique_id: String,
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub package_name: String,
    pub original_file_path: Option<String>,
    #[serde(deserialize_with = "null_default")]
    pub description: String,
    #[serde(deserialize_with = "null_default")]
    pub macro_sql: String,
    #[serde(deserialize_with = "null_default")]
    pub arguments: Vec<MacroArgument>,
    pub depends_on: Option<DependsOn>,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct MacroArgument {
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: Option<String>,
    #[serde(deserialize_with = "null_default")]
    pub description: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Metadata {
    pub generated_at: Option<String>,
    pub adapter_type: Option<String>,
    pub project_name: Option<String>,
    pub dbt_version: Option<String>,
}

/// Models, seeds, snapshots, tests, analyses, sources, exposures and unit tests share this shape.
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Node {
    pub unique_id: String,
    pub resource_type: String,
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub package_name: String,
    pub original_file_path: Option<String>,
    pub path: Option<String>,
    /// Where dbt wrote the compiled SQL, relative to the project folder (only after a compile).
    pub compiled_path: Option<String>,
    #[serde(deserialize_with = "null_default")]
    pub description: String,
    #[serde(deserialize_with = "string_or_list")]
    pub tags: Vec<String>,
    /// Kept as raw JSON: parsed into [`Config`] for every node, and shown key by key for
    /// snapshots (see `Index::build`).
    pub config: Option<Box<RawValue>>,
    /// Only the keys: which config the user set (rendered `config` also holds defaults).
    pub unrendered_config: Option<KeySet>,
    pub database: Option<String>,
    pub schema: Option<String>,
    pub alias: Option<String>,
    /// Sources: the table name in the warehouse.
    pub identifier: Option<String>,
    pub source_name: Option<String>,
    pub raw_code: Option<String>,
    pub columns: OrderedMap<Column>,
    pub depends_on: Option<DependsOn>,
    pub test_metadata: Option<TestMetadata>,
    pub column_name: Option<String>,
    pub attached_node: Option<String>,
    /// Unit tests: the node under test.
    pub tested_node_unique_id: Option<String>,
    // Exposures
    pub label: Option<String>,
    #[serde(rename = "type")]
    pub exposure_type: Option<String>,
    pub maturity: Option<String>,
    pub owner: Option<Owner>,
    pub url: Option<String>,
    /// Top-level meta; dbt v2 also (or only) writes it under `config.meta`.
    #[serde(deserialize_with = "lenient_meta")]
    pub meta: Option<Meta>,
    /// Sources: the meta of the source the table belongs to.
    #[serde(deserialize_with = "lenient_meta")]
    pub source_meta: Option<Meta>,
    // Models: governance (ruling 11).
    pub access: Option<String>,
    #[serde(deserialize_with = "version_string")]
    pub version: Option<String>,
    #[serde(deserialize_with = "version_string")]
    pub latest_version: Option<String>,
    pub group: Option<String>,
    pub contract: Option<Contract>,
    #[serde(deserialize_with = "null_default")]
    pub constraints: Vec<Constraint>,
    // Sources
    pub freshness: Option<Freshness>,
    pub loaded_at_field: Option<String>,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Contract {
    pub enforced: Option<bool>,
}

/// A model version: dbt writes a number or a string; None when unversioned.
fn version_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

pub type Meta = serde_json::Map<String, serde_json::Value>;

impl Node {
    /// The typed slice of `config` loupe uses everywhere.
    pub fn typed_config(&self) -> Config {
        self.config
            .as_ref()
            .and_then(|c| serde_json::from_str(c.get()).ok())
            .unwrap_or_default()
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub materialized: Option<String>,
    pub enabled: Option<bool>,
    #[serde(deserialize_with = "lenient_meta")]
    pub meta: Option<Meta>,
    pub access: Option<String>,
    pub group: Option<String>,
    pub contract: Option<Contract>,
    pub freshness: Option<Freshness>,
    pub loaded_at_field: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Owner {
    pub name: Option<String>,
    pub email: Option<String>,
}

/// The keys of a JSON object, values skipped.
#[derive(Debug, Default)]
pub struct KeySet(pub Vec<String>);

impl<'de> Deserialize<'de> for KeySet {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = KeySet;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a map")
            }
            fn visit_unit<E>(self) -> Result<KeySet, E> {
                Ok(KeySet::default())
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<KeySet, A::Error> {
                let mut out = Vec::new();
                while let Some((k, _)) = m.next_entry::<String, serde::de::IgnoredAny>()? {
                    out.push(k);
                }
                Ok(KeySet(out))
            }
        }
        d.deserialize_any(V)
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Column {
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub description: String,
    pub data_type: Option<String>,
    #[serde(deserialize_with = "lenient_meta")]
    pub meta: Option<Meta>,
    pub config: Option<ColumnConfig>,
    #[serde(deserialize_with = "null_default")]
    pub constraints: Vec<Constraint>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct ColumnConfig {
    #[serde(deserialize_with = "lenient_meta")]
    pub meta: Option<Meta>,
}

/// A meta object; anything that is not an object (it should not happen) is dropped instead of
/// failing the whole manifest.
fn lenient_meta<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Meta>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Object(m) if !m.is_empty() => Some(m),
        _ => None,
    })
}

/// Meta merged in order, later keys winning: e.g. top-level `meta`, then `config.meta`.
pub fn merge_meta(parts: impl IntoIterator<Item = Option<Meta>>) -> Meta {
    let mut out = Meta::new();
    for m in parts.into_iter().flatten() {
        out.extend(m);
    }
    out
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct DependsOn {
    #[serde(deserialize_with = "null_default")]
    pub nodes: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub macros: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct TestMetadata {
    pub name: Option<String>,
    /// The generic test's arguments (column_name, values, to, field, ...), as written.
    pub kwargs: Option<serde_json::Value>,
}

impl Manifest {
    pub fn from_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

fn null_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

fn string_or_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Tags {
        One(String),
        Many(Vec<String>),
        Null(()),
    }
    Ok(match Tags::deserialize(d)? {
        Tags::One(s) => vec![s],
        Tags::Many(v) => v,
        Tags::Null(()) => vec![],
    })
}

/// A JSON object kept in file order (manifest columns follow the YAML order).
#[derive(Debug)]
pub struct OrderedMap<T>(pub Vec<(String, T)>);

impl<T> Default for OrderedMap<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for OrderedMap<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for V<T> {
            type Value = OrderedMap<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a map")
            }
            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(OrderedMap::default())
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut m: A,
            ) -> Result<Self::Value, A::Error> {
                let mut out = Vec::with_capacity(m.size_hint().unwrap_or(0));
                while let Some((k, v)) = m.next_entry::<String, T>()? {
                    out.push((k, v));
                }
                Ok(OrderedMap(out))
            }
        }
        d.deserialize_any(V(PhantomData))
    }
}

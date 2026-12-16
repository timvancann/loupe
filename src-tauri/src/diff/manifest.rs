//! A slim typed view of `manifest.json` for Compare: only what the guards, key inference and the
//! SQL need. The current target's manifest gives the dev side, the defer folder's the prod side
//! (D2). Fields dbt may write as null are optional, so one odd node never fails the file.

use crate::artifacts::manifest::OrderedMap;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DiffManifest {
    pub metadata: Metadata,
    pub nodes: HashMap<String, Node>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Metadata {
    pub generated_at: Option<String>,
    pub adapter_type: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Node {
    pub unique_id: String,
    pub resource_type: String,
    pub name: Option<String>,
    /// The relation as dbt renders it for the adapter, e.g. `"db"."schema"."orders"`.
    pub relation_name: Option<String>,
    pub original_file_path: Option<String>,
    pub config: Option<Config>,
    pub constraints: Option<Vec<Constraint>>,
    pub columns: Option<OrderedMap<Column>>,
    // tests
    pub test_metadata: Option<TestMetadata>,
    pub column_name: Option<String>,
    pub attached_node: Option<String>,
    pub depends_on: Option<DependsOn>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub materialized: Option<String>,
    /// A string or a list of strings; anything else is ignored.
    pub unique_key: Option<serde_json::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Constraint {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Model-level constraints: the columns they cover.
    pub columns: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Column {
    pub name: Option<String>,
    pub constraints: Option<Vec<Constraint>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct TestMetadata {
    pub name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DependsOn {
    pub nodes: Option<Vec<String>>,
}

impl DiffManifest {
    pub fn from_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

impl Node {
    pub fn materialized(&self) -> Option<&str> {
        self.config.as_ref()?.materialized.as_deref()
    }

    /// The test's name without its package (`dbt_utils.unique` is not `unique`).
    pub fn test_name(&self) -> Option<&str> {
        self.test_metadata.as_ref()?.name.as_deref()
    }

    /// The node a test checks: its attached node, else its only parent.
    pub fn tested_node(&self) -> Option<&str> {
        if let Some(a) = self.attached_node.as_deref() {
            return Some(a);
        }
        match self.depends_on.as_ref()?.nodes.as_deref()? {
            [only] => Some(only),
            _ => None,
        }
    }
}

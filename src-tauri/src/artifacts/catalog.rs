//! `catalog.json` (v1): column types from the warehouse.

use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Catalog {
    pub nodes: HashMap<String, Entry>,
    pub sources: HashMap<String, Entry>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Entry {
    pub columns: HashMap<String, Column>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Column {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: Option<String>,
    pub index: Option<i64>,
}

impl Catalog {
    pub fn from_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }

    pub fn entry(&self, unique_id: &str) -> Option<&Entry> {
        self.nodes
            .get(unique_id)
            .or_else(|| self.sources.get(unique_id))
    }
}

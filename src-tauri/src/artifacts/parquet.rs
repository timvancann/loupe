//! Reading dbt's info_schema parquet tables with the row API (spec §4.1, §6.3).

use crate::types::ColumnEdge;
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;
use std::fs::File;
use std::path::Path;

/// Calls `f` with each row as (column name, string value) pairs; non-string values are None.
fn for_each_row(path: &Path, mut f: impl FnMut(&[(&str, Option<&str>)])) -> Result<(), String> {
    let file = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let reader = SerializedFileReader::new(file)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let rows = reader
        .get_row_iter(None)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    for row in rows {
        let row = row.map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let mut buf: Vec<(&str, Option<&str>)> = Vec::new();
        for (name, field) in row.get_column_iter() {
            let v = match field {
                Field::Str(s) => Some(s.as_str()),
                _ => None,
            };
            buf.push((name.as_str(), v));
        }
        f(&buf);
    }
    Ok(())
}

fn get<'a>(row: &[(&str, Option<&'a str>)], col: &str) -> Option<&'a str> {
    row.iter().find(|(n, _)| *n == col).and_then(|(_, v)| *v)
}

/// `dbt.column_lineage.parquet`. Missing file gives an empty list.
pub fn read_column_lineage(path: &Path) -> Result<Vec<ColumnEdge>, String> {
    if !path.is_file() {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    for_each_row(path, |row| {
        let (Some(pn), Some(pc), Some(cn), Some(cc)) = (
            get(row, "parent_node_unique_id"),
            get(row, "parent_column_name"),
            get(row, "child_node_unique_id"),
            get(row, "child_column_name"),
        ) else {
            return;
        };
        out.push(ColumnEdge {
            parent_node: pn.to_string(),
            parent_column: pc.to_string(),
            child_node: cn.to_string(),
            child_column: cc.to_string(),
            evolution: get(row, "evolution").unwrap_or("").to_lowercase(),
        });
    })?;
    Ok(out)
}

pub struct NodeColumn {
    pub node: String,
    pub column: String,
    pub index: Option<i64>,
    pub data_type: Option<String>,
}

/// `dbt.node_columns.parquet`: one row per (node, column) with the best known type.
pub fn read_node_columns(path: &Path) -> Result<Vec<NodeColumn>, String> {
    if !path.is_file() {
        return Ok(vec![]);
    }
    let file = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let reader = SerializedFileReader::new(file)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let rows = reader
        .get_row_iter(None)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let mut out = Vec::new();
    for row in rows {
        let row = row.map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let mut nc = NodeColumn {
            node: String::new(),
            column: String::new(),
            index: None,
            data_type: None,
        };
        let mut actual = None;
        for (name, field) in row.get_column_iter() {
            match (name.as_str(), field) {
                ("node_unique_id", Field::Str(s)) => nc.node = s.clone(),
                ("column_name", Field::Str(s)) => nc.column = s.clone(),
                ("column_index", Field::Long(i)) => nc.index = Some(*i),
                ("column_index", Field::Int(i)) => nc.index = Some(*i as i64),
                ("data_type", Field::Str(s)) => nc.data_type = Some(s.clone()),
                ("data_type_actual", Field::Str(s)) => actual = Some(s.clone()),
                _ => {}
            }
        }
        if nc.data_type.is_none() {
            nc.data_type = actual;
        }
        if !nc.node.is_empty() && !nc.column.is_empty() {
            out.push(nc);
        }
    }
    Ok(out)
}

/// Writes a column lineage parquet file; used by tests (dbt-oss writes none).
#[cfg(test)]
pub fn write_column_lineage(path: &Path, edges: &[(&str, &str, &str, &str, &str)]) {
    use parquet::data_type::{ByteArray, ByteArrayType};
    use parquet::file::properties::WriterProperties;
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;
    use std::sync::Arc;

    let schema = parse_message_type(
        "message schema {
            REQUIRED BYTE_ARRAY parent_node_unique_id (UTF8);
            REQUIRED BYTE_ARRAY parent_column_name (UTF8);
            REQUIRED BYTE_ARRAY child_node_unique_id (UTF8);
            REQUIRED BYTE_ARRAY child_column_name (UTF8);
            REQUIRED BYTE_ARRAY evolution (UTF8);
        }",
    )
    .unwrap();
    let file = File::create(path).unwrap();
    let mut w = SerializedFileWriter::new(
        file,
        Arc::new(schema),
        Arc::new(WriterProperties::builder().build()),
    )
    .unwrap();
    let mut rg = w.next_row_group().unwrap();
    let mut i = 0;
    while let Some(mut col) = rg.next_column().unwrap() {
        let vals: Vec<ByteArray> = edges
            .iter()
            .map(|e| ByteArray::from([e.0, e.1, e.2, e.3, e.4][i]))
            .collect();
        col.typed::<ByteArrayType>()
            .write_batch(&vals, None, None)
            .unwrap();
        col.close().unwrap();
        i += 1;
    }
    rg.close().unwrap();
    w.close().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_lineage_roundtrip() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("dbt.column_lineage.parquet");
        write_column_lineage(&p, &[("model.a", "id", "model.b", "id", "Passthrough")]);
        let edges = read_column_lineage(&p).unwrap();
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].evolution, "passthrough");
        assert!(read_column_lineage(&t.path().join("missing.parquet"))
            .unwrap()
            .is_empty());
    }
}

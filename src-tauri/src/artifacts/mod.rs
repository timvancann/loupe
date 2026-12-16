//! dbt's artifacts: manifest, run_results, catalog, info_schema parquet (spec §4.1).

pub mod catalog;
pub mod manifest;
pub mod parquet;
pub mod run_results;

use std::path::{Path, PathBuf};

pub const NO_MANIFEST: &str = "No manifest yet. Run `dbt parse` from the command bar.";

pub struct Artifacts {
    pub manifest: manifest::Manifest,
    pub catalog: Option<catalog::Catalog>,
    pub node_columns: Vec<parquet::NodeColumn>,
    pub column_lineage: Vec<crate::types::ColumnEdge>,
    /// Whether dbt.column_lineage.parquet exists at all.
    pub column_lineage_file: bool,
}

pub fn info_schema_dir(target: &Path) -> PathBuf {
    target.join("info_schema").join("v1")
}

/// Reads every artifact under `target`. The manifest is required; the others are optional and
/// a broken optional file is skipped rather than failing the whole load.
pub fn load(target: &Path) -> Result<Artifacts, String> {
    let mpath = target.join("manifest.json");
    let bytes = match std::fs::read(&mpath) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(NO_MANIFEST.into()),
        Err(e) => return Err(format!("Could not read {}: {e}", mpath.display())),
    };
    let manifest = manifest::Manifest::from_slice(&bytes).map_err(|e| {
        format!(
            "Could not read {}: {e}. Run `dbt parse` to write a fresh one.",
            mpath.display()
        )
    })?;
    drop(bytes);
    let catalog = std::fs::read(target.join("catalog.json"))
        .ok()
        .and_then(|b| catalog::Catalog::from_slice(&b).ok());
    let info = info_schema_dir(target);
    let node_columns =
        parquet::read_node_columns(&info.join("dbt.node_columns.parquet")).unwrap_or_default();
    let cl_path = info.join("dbt.column_lineage.parquet");
    let column_lineage = parquet::read_column_lineage(&cl_path).unwrap_or_default();
    Ok(Artifacts {
        manifest,
        catalog,
        node_columns,
        column_lineage,
        column_lineage_file: cl_path.is_file(),
    })
}

/// None when the file is missing (normal: not every command writes it) or unreadable; the
/// latter is logged, since the run then falls back to what its events said.
pub fn load_run_results(target: &Path) -> Option<run_results::RunResults> {
    let path = target.join("run_results.json");
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!("loupe: could not read {}: {e}", path.display());
            return None;
        }
    };
    match run_results::RunResults::from_slice(&bytes) {
        Ok(rr) => Some(rr),
        Err(e) => {
            eprintln!("loupe: could not parse {}: {e}", path.display());
            None
        }
    }
}

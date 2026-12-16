//! Artifact locations (locations spec): runs imported from folders dbt wrote with
//! `--metadata-dir`. Pure logic; the async glue is in `core/locations.rs`.

/// Walking a location and reading its parquet files (plan Task 8).
pub mod scan;
/// Production target folders: freshness, logs and query ids (ruling 14).
pub mod target;

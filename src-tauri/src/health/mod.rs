//! Health (changes spec §3): parsers for the three checks. Pure logic, tested without dbt; the
//! async glue is in `core/health.rs`.

/// `target/sources.json`, with the log-event fallback (plan Task 7).
pub mod freshness;

/// Manifest columns against catalog.json (plan Task 7).
pub mod drift;

/// `dbt debug --connection` output (plan Task 7).
pub mod connection;

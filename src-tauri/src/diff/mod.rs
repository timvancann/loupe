//! Compare with prod (compare spec D1 to D8): the dev relation of a changed model against its
//! prod relation. Pure logic, tested without dbt; the async glue is in `core/diff.rs`.
//!
//! loupe writes the SQL and dbt runs it (`dbt show --inline`), so profiles, targets and env
//! overrides behave as in the SQL workbench. Every query is a read-only SELECT.

/// The slice of `manifest.json` a compare reads: relations, materialization, keys, tests.
pub mod manifest;

/// Key inference (D4).
pub mod key;

/// The guards checked before any query (D3).
pub mod guard;

/// The SQL generator behind a `Dialect` (Snowflake, DuckDB): schema, diff and drill-down.
pub mod sql;

/// `dbt show` rows into a `DiffResult`.
pub mod parse;

/// At or above this many prod rows, a keyed compare samples 10% of keys and a keyless one counts
/// distinct values approximately (D5).
pub const SAMPLE_ABOVE: u64 = 10_000_000;

/// The share of keys a sampled compare reads, in percent.
pub const SAMPLE_PCT: u32 = 10;

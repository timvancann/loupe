//! Changes (changes spec §1): what changed against a base, and what it affects. Pure logic,
//! tested without dbt; the async glue is in `core/changes.rs`.

/// Git helpers via the `git` process (plan Task 3).
pub mod git;

/// The base manifest cache from `git archive` (plan Task 4).
pub mod base;

/// Roots from `dbt ls`, classification, impact, selectors (plan Task 5).
pub mod compute;

/// The My dev base's manifest snapshot (spec D9).
pub mod my_dev;
pub mod plan;

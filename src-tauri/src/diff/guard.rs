//! The guards checked before any query (D3), and when a stored result goes stale (D7). Pure
//! functions over the manifests, the run history and the file's modification time.
//!
//! A compare is only meaningful when the dev table holds what the current code builds: a table
//! (views and ephemerals recompute upstream), built in loupe after the file was last saved, not
//! with `--empty`, and not the very table prod reads.

use super::manifest::Node;
use super::sql;
use crate::dbt::runner;
use crate::types::RunId;
use crate::util::parse_ts;

/// A successful local result of the node, with its run (`store::node_builds`).
#[derive(Debug, Clone, PartialEq)]
pub struct Build {
    pub run_id: RunId,
    pub completed_at: Option<String>,
    /// The run's command as typed, e.g. "build -s orders --empty".
    pub command: String,
    /// The target it ran on (typed, or the configured one at the time).
    pub target: Option<String>,
    /// When the run started: dbt read the files then, so an edit after this is not in the table.
    pub started_at: Option<String>,
}

/// Why Compare can't run: a short reason for the row and the longer explanation.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocked {
    pub reason: String,
    pub detail: String,
}

fn blocked(reason: &str, detail: impl Into<String>) -> Blocked {
    Blocked {
        reason: reason.into(),
        detail: detail.into(),
    }
}

pub struct Input<'a> {
    /// `metadata.adapter_type` of the current manifest.
    pub adapter: Option<&'a str>,
    /// The node in the current target's manifest.
    pub dev: Option<&'a Node>,
    /// The node in the production manifest; None for a model that is not in prod yet.
    pub prod: Option<&'a Node>,
    /// Successful local results of the node, newest first.
    pub builds: &'a [Build],
    /// The project's configured target (or the profile's default).
    pub target: Option<&'a str>,
    /// The model file's modification time (RFC 3339).
    pub file_mtime: Option<&'a str>,
}

const MATERIALIZED: [&str; 3] = ["table", "incremental", "snapshot"];
const BUILD_VERBS: [&str; 4] = ["build", "run", "snapshot", "retry"];

/// True for `--empty` and `--empty=<anything>`, as the My dev snapshot decides.
fn empty_run(command: &str) -> bool {
    shell_words::split(command)
        .unwrap_or_else(|_| command.split_whitespace().map(String::from).collect())
        .iter()
        .any(|a| a == "--empty" || a.starts_with("--empty="))
}

/// The newest build that put the node in dev: a build, run, snapshot or retry on the project's
/// target. A compile or docs run also reports "success" for models, but writes no table. A build
/// whose target is unknown, or a project whose target is unknown, proves nothing about dev.
pub fn last_build<'a>(builds: &'a [Build], target: Option<&str>) -> Option<&'a Build> {
    let target = target?;
    builds.iter().find(|b| {
        let args = shell_words::split(&b.command).unwrap_or_default();
        let verb = runner::subcommand(&args).unwrap_or("");
        BUILD_VERBS.contains(&verb) && b.target.as_deref() == Some(target)
    })
}

/// `a` is later than `b`, comparing instants when both parse.
fn later(a: &str, b: &str) -> bool {
    match (parse_ts(a), parse_ts(b)) {
        (Some(a), Some(b)) => a > b,
        _ => a > b,
    }
}

/// Ok with the build the dev side comes from, or why Compare can't run.
pub fn check<'a>(i: &Input<'a>) -> Result<&'a Build, Blocked> {
    let Some(dev) = i.dev else {
        return Err(blocked(
            "Not in the manifest",
            "The current manifest has no such node. Parse the project and try again.",
        ));
    };
    let adapter = i.adapter.unwrap_or("unknown");
    if sql::dialect(adapter).is_none() {
        return Err(blocked(
            "Snowflake and DuckDB only",
            format!("Compare writes SQL for Snowflake and DuckDB; this project uses {adapter}."),
        ));
    }
    let mat = dev.materialized().unwrap_or("");
    if !MATERIALIZED.contains(&mat) {
        let what = match mat {
            "view" => "A view",
            "ephemeral" => "Ephemeral",
            "" => "No materialization",
            other => return Err(blocked(
                &format!("Materialized as {other}"),
                "Compare reads tables, incrementals and snapshots, whose rows are stored.",
            )),
        };
        return Err(blocked(
            &format!("{what}, nothing stored"),
            "Views and ephemerals recompute from upstream, so comparing them says nothing about \
             this change. Compare reads tables, incrementals and snapshots.",
        ));
    }
    let Some(dev_rel) = dev.relation_name.as_deref() else {
        return Err(blocked(
            "No relation in the manifest",
            "The manifest names no table for this node.",
        ));
    };
    if let Some(prod_rel) = i.prod.and_then(|p| p.relation_name.as_deref()) {
        if prod_rel.eq_ignore_ascii_case(dev_rel) {
            return Err(blocked(
                "Dev and prod are the same table",
                format!(
                    "Both manifests name {dev_rel}. Check the target, or the production manifest \
                     picked with defer."
                ),
            ));
        }
    }
    let Some(build) = last_build(i.builds, i.target) else {
        return Err(blocked(
            "Not built in loupe yet",
            "Build it from loupe first. Without a local build, defer may resolve the dev table \
             to prod, and the compare would read prod twice.",
        ));
    };
    if empty_run(&build.command) {
        return Err(blocked(
            "Last build used --empty",
            format!(
                "Run #{} built it with --empty, so the dev table has no rows. Build it again \
                 without --empty.",
                build.run_id
            ),
        ));
    }
    // dbt read the file when the run started, so an edit during the run is not in the table
    let (Some(started), Some(mtime)) = (build.started_at.as_deref(), i.file_mtime) else {
        return Err(blocked(
            "Build time unknown",
            format!(
                "loupe can't tell whether the file changed after run #{} built it ({} unknown). \
                 Build it again from loupe.",
                build.run_id,
                if build.started_at.is_none() { "the run's start is" } else { "the file's time is" }
            ),
        ));
    };
    if later(mtime, started) {
        return Err(blocked(
            "Edited since the last build",
            format!(
                "The file changed after run #{} started building it. Build it again so the dev \
                 table matches the code.",
                build.run_id
            ),
        ));
    }
    Ok(build)
}

/// `stale`'s reason when a newer build exists.
pub const REBUILT: &str = "Rebuilt since this compare";

/// D7: a stored result is stale when a newer build of the node exists, or the file changed after
/// the compare ran.
pub fn stale(
    dev_run_id: Option<RunId>,
    ran_at: &str,
    newest: Option<&Build>,
    file_mtime: Option<&str>,
) -> Option<String> {
    if let Some(b) = newest {
        if dev_run_id.is_none_or(|d| b.run_id > d) {
            return Some(REBUILT.into());
        }
    }
    if file_mtime.is_some_and(|m| later(m, ran_at)) {
        return Some("Edited since this compare".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(mat: &str, rel: &str) -> Node {
        serde_json::from_value(json!({
            "unique_id": "model.p.m", "resource_type": "model",
            "relation_name": rel, "config": {"materialized": mat}
        }))
        .unwrap()
    }

    /// A build that started at `at` and finished a minute later.
    fn build(run_id: RunId, at: &str, command: &str) -> Build {
        let done = parse_ts(at).map(|t| (t + chrono::Duration::minutes(1)).to_rfc3339());
        Build {
            run_id,
            completed_at: done,
            command: command.into(),
            target: Some("dev".into()),
            started_at: Some(at.into()),
        }
    }

    fn reason(i: &Input) -> String {
        check(i).map(|b| format!("ok #{}", b.run_id)).unwrap_or_else(|b| b.reason)
    }

    #[test]
    fn each_guard_in_order() {
        let dev = node("table", "\"db\".\"dev\".\"m\"");
        let prod = node("table", "\"db\".\"prod\".\"m\"");
        let builds = [build(7, "2026-12-13T10:00:00Z", "build -s m")];
        let ok = Input {
            adapter: Some("duckdb"),
            dev: Some(&dev),
            prod: Some(&prod),
            builds: &builds,
            target: Some("dev"),
            file_mtime: Some("2026-12-13T09:00:00Z"),
        };
        assert_eq!(reason(&ok), "ok #7");
        // a new model: no prod node is fine
        assert_eq!(reason(&Input { prod: None, ..ok }), "ok #7");

        assert_eq!(reason(&Input { dev: None, ..ok }), "Not in the manifest");
        assert_eq!(
            reason(&Input { adapter: Some("bigquery"), ..ok }),
            "Snowflake and DuckDB only"
        );
        assert!(check(&Input { adapter: Some("bigquery"), ..ok })
            .unwrap_err()
            .detail
            .ends_with("uses bigquery."));
        let view = node("view", "\"db\".\"dev\".\"m\"");
        assert_eq!(reason(&Input { dev: Some(&view), ..ok }), "A view, nothing stored");
        let eph = node("ephemeral", "x");
        assert_eq!(reason(&Input { dev: Some(&eph), ..ok }), "Ephemeral, nothing stored");
        let seed = node("seed", "x");
        assert_eq!(reason(&Input { dev: Some(&seed), ..ok }), "Materialized as seed");
        for m in ["incremental", "snapshot"] {
            let n = node(m, "\"db\".\"dev\".\"m\"");
            assert_eq!(reason(&Input { dev: Some(&n), ..ok }), "ok #7", "{m}");
        }
        let same = node("table", "\"DB\".\"DEV\".\"M\"");
        assert_eq!(
            reason(&Input { prod: Some(&same), ..ok }),
            "Dev and prod are the same table"
        );
        assert_eq!(reason(&Input { builds: &[], ..ok }), "Not built in loupe yet");
        let empty = [build(8, "2026-12-13T11:00:00Z", "build -s m --empty"), builds[0].clone()];
        assert_eq!(reason(&Input { builds: &empty, ..ok }), "Last build used --empty");
        assert_eq!(
            reason(&Input { file_mtime: Some("2026-12-13T10:00:01Z"), ..ok }),
            "Edited since the last build"
        );
        // saved while the run was going: dbt had already read the old file
        assert_eq!(
            reason(&Input { file_mtime: Some("2026-12-13T10:00:30Z"), ..ok }),
            "Edited since the last build"
        );
        // offsets are compared as instants
        assert_eq!(
            reason(&Input { file_mtime: Some("2026-12-13T10:30:00+01:00"), ..ok }),
            "ok #7"
        );
        // an unknown time fails the guard instead of skipping it
        assert_eq!(reason(&Input { file_mtime: None, ..ok }), "Build time unknown");
        let mut no_start = builds[0].clone();
        no_start.started_at = None;
        let no_start = [no_start];
        assert_eq!(reason(&Input { builds: &no_start, ..ok }), "Build time unknown");
    }

    #[test]
    fn only_builds_on_the_project_target_count() {
        let mut other = build(9, "2026-12-13T12:00:00Z", "run -s m --target prod");
        other.target = Some("prod".into());
        let mut unknown = build(8, "2026-12-13T11:00:00Z", "build -s m");
        unknown.target = None;
        let builds = [
            build(10, "2026-12-13T13:00:00Z", "compile -s m"),
            build(11, "2026-12-13T13:00:00Z", "docs generate"),
            other,
            unknown,
            build(5, "2026-12-13T09:00:00Z", "--debug run -s m"),
        ];
        // a build on another target, or on an unknown one, does not prove a dev build
        assert_eq!(last_build(&builds, Some("dev")).map(|b| b.run_id), Some(5));
        // nor does any build when the project's own target is unknown
        assert_eq!(last_build(&builds, None), None);
        assert!(empty_run("build --empty=true"));
        assert!(!empty_run("build --empty-catalog"));
    }

    #[test]
    fn staleness() {
        let b = build(12, "2026-12-13T10:00:00Z", "build");
        let at = "2026-12-13T11:00:00Z";
        assert_eq!(stale(Some(12), at, Some(&b), Some("2026-12-13T09:00:00Z")), None);
        assert_eq!(
            stale(Some(11), at, Some(&b), None).as_deref(),
            Some("Rebuilt since this compare")
        );
        assert_eq!(
            stale(Some(12), at, Some(&b), Some("2026-12-13T11:00:05Z")).as_deref(),
            Some("Edited since this compare")
        );
        assert_eq!(stale(None, at, None, None), None);
    }
}

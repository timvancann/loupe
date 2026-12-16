//! dbt-score end to end with a fake `dbt-score` script, next to a fake `dbt`.

// The fakes are `#!/bin/sh` scripts and the fixtures link dbt into a Unix `.venv/bin`.
#![cfg(unix)]

mod common;

use common::*;
use std::fs;
use std::path::Path;
use std::time::Duration;

const PYPROJECT: &str = "[tool.dbt-score]\nfail_any_item_under = 9\nfail_project_under = 9\n";

/// `score_body` is the shell run as dbt-score.
fn fake_project(root: &Path, pyproject: &str, score_body: &str) {
    let f = fixtures();
    fs::create_dir_all(root.join("target")).unwrap();
    fs::create_dir_all(root.join(".venv/bin")).unwrap();
    fs::write(
        root.join("dbt_project.yml"),
        "name: v2demo\nprofile: v2demo\n",
    )
    .unwrap();
    fs::write(root.join("pyproject.toml"), pyproject).unwrap();
    fs::write(root.join(".env"), "SCORE_SECRET=from_dotenv\n").unwrap();
    fs::copy(
        f.join("manifest_demo.json"),
        root.join("target/manifest.json"),
    )
    .unwrap();
    let dbt = root.join(".venv/bin/dbt");
    fs::write(&dbt, "#!/bin/sh\necho 'dbt-oss 2.0.15'\n").unwrap();
    make_executable(&dbt);
    let score = root.join(".venv/bin/dbt-score");
    fs::write(
        &score,
        format!(
            "#!/bin/sh\necho \"$(pwd -P)|$SCORE_SECRET|$*\" >> score_calls.txt\n{score_body}\n"
        ),
    )
    .unwrap();
    make_executable(&score);
}

/// A report where model b fails (6.0, a WARN and an ERR) and a passes; threshold breach: exit 1.
const FAILING: &str = r#"cat <<'JSON'
{"project": {"score": 8.0, "badge": "x", "pass": false},
 "evaluables": {
  "model.v2demo.a": {"score": 10.0, "badge": "x", "pass": true, "type": "model",
    "results": {"rules.models.has_description": {"result": "OK", "severity": "medium", "message": null}}},
  "model.v2demo.b": {"score": 6.0, "badge": "x", "pass": false, "type": "model",
    "results": {"rules.models.has_description": {"result": "WARN", "severity": "medium", "message": "no description"},
                "rules.models.has_owner": {"result": "ERR", "severity": "high", "message": "KeyError: owner"},
                "rules.models.naming": {"result": "OK", "severity": "low", "message": null}}}}}
JSON
echo "Error: project score too low" >&2
exit 1"#;

async fn open(
    root: &Path,
) -> (
    std::sync::Arc<loupe_lib::core::Core>,
    std::sync::Arc<Collector>,
    i64,
) {
    let (core, sink) = core(Duration::from_millis(300), false);
    let added = core.add_folder(root.display().to_string()).await.unwrap();
    (core, sink, added[0].id)
}

fn calls(root: &Path) -> String {
    fs::read_to_string(root.join("score_calls.txt")).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runs_after_load_and_reports_per_node() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    fake_project(&root, PYPROJECT, FAILING);
    let (core, sink, id) = open(&root).await;

    // Loading the index schedules a run; results land with an index-updated event.
    let p = core.get_project(id).await.unwrap();
    assert!(p.dbt_score.is_some(), "declared");
    assert!(
        wait_until(Duration::from_secs(10), || !sink
            .index
            .lock()
            .unwrap()
            .is_empty())
        .await,
        "no index-updated after dbt-score"
    );
    let c = calls(&root);
    assert_eq!(c.lines().count(), 1, "{c}");
    let manifest = root.join("target/manifest.json");
    assert_eq!(
        c.trim(),
        format!(
            "{}|from_dotenv|lint -f json -m {}",
            root.display(),
            manifest.display()
        )
    );

    let home = core.project_home(id).await.unwrap();
    let s = home.dbt_score.unwrap();
    assert_eq!(s.score, Some(8.0));
    assert_eq!(s.pass, Some(false));
    assert_eq!(s.fail_project_under, Some(9.0));
    assert_eq!((s.items, s.failing_items, s.items_with_findings), (2, 1, 1));
    assert_eq!(s.error, None);
    assert!(s.computed_at.is_some());
    assert_eq!(s.findings.len(), 1);
    assert_eq!(s.findings[0].name, "b");
    assert_eq!(s.findings[0].rules, vec!["has_description", "has_owner"]);

    let b = core.get_node(id, "model.v2demo.b".into()).await.unwrap();
    let ns = b.dbt_score.unwrap();
    assert!(ns.failing && !ns.pass);
    let names: Vec<&str> = ns.rules.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["has_owner", "has_description", "naming"],
        "errors first"
    );
    assert!(ns.rules[0].errored);
    assert_eq!(ns.rules[1].message.as_deref(), Some("no description"));
    assert_eq!(ns.rules[0].id, "rules.models.has_owner");
    assert!(ns.rules[2].ok);
    let c_node = core.get_node(id, "model.v2demo.c".into()).await.unwrap();
    assert_eq!(c_node.dbt_score, None, "not scored");

    let l = core
        .get_lineage(id, "model.v2demo.b".into(), 5, 5)
        .await
        .unwrap();
    let get = |u: &str| {
        l.nodes
            .iter()
            .find(|n| n.unique_id == u)
            .unwrap()
            .score_failing
    };
    assert_eq!(get("model.v2demo.b"), Some(true));
    assert_eq!(get("model.v2demo.a"), Some(false));

    // Same manifest: re-loading doesn't run again; the command does.
    let s = core.run_dbt_score(id).await.unwrap().unwrap();
    assert_eq!(s.score, Some(8.0));
    assert_eq!(calls(&root).lines().count(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_output_is_an_error_and_keeps_nothing_else() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    fake_project(
        &root,
        PYPROJECT,
        "echo 'not json'\necho 'Traceback' >&2\necho 'ModuleNotFoundError: dbt_score_rules' >&2\nexit 1",
    );
    let (core, _sink, id) = open(&root).await;
    let s = core.run_dbt_score(id).await.unwrap().unwrap();
    assert_eq!(s.score, None);
    let e = s.error.unwrap();
    assert!(e.contains("ModuleNotFoundError: dbt_score_rules"), "{e}");
    assert!(!s.running);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn not_declared_never_runs() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    fake_project(&root, "[project]\nname = \"x\"\n", FAILING);
    let (core, _sink, id) = open(&root).await;
    assert_eq!(core.get_project(id).await.unwrap().dbt_score, None);
    assert_eq!(core.run_dbt_score(id).await.unwrap(), None);
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(core.project_home(id).await.unwrap().dbt_score, None);
    assert_eq!(calls(&root), "");
    let n = core.get_node(id, "model.v2demo.b".into()).await.unwrap();
    assert_eq!(n.dbt_score, None);
}

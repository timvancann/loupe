//! The backend end to end with a fake `dbt` (a shell script replaying recorded output), so these
//! run everywhere without dbt installed.

// The fakes are `#!/bin/sh` scripts and the fixtures link dbt into a Unix `.venv/bin`.
#![cfg(unix)]

mod common;

use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn fake_project(root: &Path) {
    let f = fixtures();
    fs::create_dir_all(root.join("models")).unwrap();
    fs::create_dir_all(root.join("target")).unwrap();
    fs::create_dir_all(root.join(".venv/bin")).unwrap();
    fs::write(
        root.join("dbt_project.yml"),
        "name: v2demo\nprofile: v2demo\n",
    )
    .unwrap();
    fs::write(
        root.join("profiles.yml"),
        "v2demo:\n  target: dev\n  outputs:\n    dev: {type: duckdb}\n    prod: {type: duckdb}\n",
    )
    .unwrap();
    fs::write(root.join("pyproject.toml"), "").unwrap();
    fs::write(root.join("models/a.sql"), "select 1 as id\n").unwrap();
    fs::copy(
        f.join("manifest_demo.json"),
        root.join("target/manifest.json"),
    )
    .unwrap();
    let script = format!(
        r#"#!/bin/sh
F="{f}"
echo "$*" >> calls.txt
tp=""; prev=""
for a in "$@"; do [ "$prev" = "--target-path" ] && tp="$a"; prev="$a"; done
case "$1" in
  debug) cat "$F/debug_connection_ok.log" ;;
  source)
    cp "$F/sources_fixture.json" target/sources.json
    exit 1 ;;
  docs) cp "$F/catalog_fixture.json" target/catalog.json ;;
  ls)
    mkdir -p "$tp"
    cp "$F/manifest_demo.json" "$tp/manifest.json"
    cat "$F/ls_state_modified.log" ;;
  --version) echo "dbt-oss 2.0.15" ;;
  build)
    cat "$F/build_skip_json.log"
    cp "$F/run_results_skip.json" target/run_results.json
    # the manifest a real build writes carries the build's invocation id
    sed 's/{demo_inv}/{build_inv}/' "$F/manifest_demo.json" > target/manifest.json
    case "$*" in *good*) exit 0 ;; esac
    exit 1 ;;
  run)
    case "$*" in *stubborn*) trap '' INT ;; esac
    head -9 "$F/build_json.log"
    sleep 30 ;;
  parse)
    if [ -n "$tp" ]; then mkdir -p "$tp"; cp "$F/manifest_demo.json" "$tp/manifest.json"; fi
    echo '{{"data":{{}},"info":{{"name":"Generic","level":"info","msg":"parsed","ts":""}}}}' ;;
  show)
    case "$*" in *slow*) sleep 30 ;; esac
    cat "$F/show_select.log" ;;
  compile)
    case "$*" in *--inline*) cat "$F/compile_inline.log"; exit 0 ;; esac
    echo "panic: panicked at crates/dbt-lineage/src/compute_lineage.rs:601:38:" >&2
    echo "not yet implemented: extension logical plan lineage analysis" >&2
    exit 2 ;;
esac
"#,
        f = f.display(),
        demo_inv = "01a25ff6-9cbc-7065-8ab3-73d5fa43235f",
        build_inv = "01a25ff6-758d-73fd-9034-083b15038ace",
    );
    let dbt = root.join(".venv/bin/dbt");
    fs::write(&dbt, script).unwrap();
    make_executable(&dbt);
}

async fn setup(
    watch: bool,
) -> (
    tempfile::TempDir,
    PathBuf,
    std::sync::Arc<loupe_lib::core::Core>,
    std::sync::Arc<Collector>,
    i64,
) {
    let t = tempfile::tempdir().unwrap();
    fake_project(t.path());
    let (core, sink) = core(Duration::from_millis(300), watch);
    let added = core
        .add_folder(t.path().display().to_string())
        .await
        .unwrap();
    assert_eq!(added.len(), 1);
    let dir = PathBuf::from(&added[0].path);
    (t, dir, core, sink, added[0].id)
}

fn calls(dir: &Path) -> String {
    fs::read_to_string(dir.join("calls.txt")).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn project_detail_and_index() {
    let (_t, _dir, core, _sink, id) = setup(false).await;
    let p = core.get_project(id).await.unwrap();
    assert_eq!(p.project.dbt.version.as_deref(), Some("2.0.15"));
    assert_eq!(p.project.dbt.flavour, "oss");
    assert_eq!(p.targets, vec!["dev", "prod"]);
    assert_eq!(p.default_target.as_deref(), Some("dev"));
    assert_eq!(p.adapter.as_deref(), Some("duckdb"));
    assert_eq!(p.counts["model"], 3);
    assert_eq!(p.index_error, None);
    // second call hits the version cache: --version ran once
    core.list_projects().await.unwrap();
    assert_eq!(calls(&_dir).matches("--version").count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn typed_flags_match_the_process_and_saved_history() {
    let (_t, dir, core, sink, id) = setup(false).await;
    for (flags, deferred) in [
        ("--target=prod --defer --state dummy", true),
        ("-t prod --state dummy", false),
    ] {
        let cmd = format!("build {flags}");
        let run = core.run_command(id, cmd.clone()).await.unwrap();
        wait_finished(&sink, run, Duration::from_secs(10)).await;
        assert!(calls(&dir).contains(&format!("{cmd} --log-format json")));
        let runs = core.list_runs(id).await.unwrap();
        let saved = runs.iter().find(|r| r.id == run).unwrap();
        assert_eq!(saved.target.as_deref(), Some("prod"));
        assert_eq!(saved.deferred, deferred);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn build_streams_batches_and_stores_the_run() {
    let (_t, dir, core, sink, id) = setup(false).await;
    core.set_target(id, Some("prod".into())).await.unwrap();
    let run = core.run_command(id, "dbt build".into()).await.unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(10)).await;
    assert!(calls(&dir).contains("build --log-format json --target prod"));

    // events: increasing seq, statuses merged, a final update
    let ups = sink.for_run(run);
    assert!(ups.windows(2).all(|w| w[0].seq < w[1].seq));
    assert_eq!(ups.first().unwrap().summary.status, "queued");
    assert_eq!(fin.summary.status, "error", "dbt exited 1");
    assert_eq!(fin.summary.target.as_deref(), Some("prod"));
    let mut nodes = std::collections::BTreeMap::new();
    for u in &ups {
        nodes.extend(u.nodes.clone());
    }
    assert_eq!(nodes["model.v2demo.a"], "error");
    assert_eq!(nodes["model.v2demo.b"], "skipped");
    assert_eq!(fin.summary.counts["skipped"], 3);
    assert_eq!(fin.summary.total, Some(7));

    // stored with node results from run_results.json and a critical path
    let detail = core.get_run(run).await.unwrap();
    assert_eq!(detail.results.len(), 7);
    assert!(
        detail.results.iter().all(|r| r.thread.is_some()),
        "threads come from run_results"
    );
    let a = detail
        .results
        .iter()
        .find(|r| r.unique_id == "model.v2demo.a")
        .unwrap();
    assert!(a.message.as_deref().unwrap().contains("Database Error"));
    // a's error skipped b and b's two tests
    assert_eq!(detail.skipped_downstream["model.v2demo.a"].len(), 3);
    assert_eq!(detail.skipped_downstream.len(), 1);
    // the run's state is kept for "Rebuild failed and downstream"
    let state = PathBuf::from(detail.state_path.as_deref().expect("a state copy"));
    assert!(state.join("run_results.json").is_file() && state.join("manifest.json").is_file());
    assert!(!state.starts_with(&dir), "never inside the project");
    // log lines know their node, continuation lines included
    assert_eq!(detail.log_nodes.len(), detail.log.len());
    let a_lines: Vec<&String> = detail
        .log
        .iter()
        .zip(&detail.log_nodes)
        .filter(|(_, n)| n.as_deref() == Some("model.v2demo.a"))
        .map(|(l, _)| l)
        .collect();
    assert!(
        a_lines.iter().any(|l| l.contains("Database Error")),
        "{a_lines:?}"
    );
    assert!(!a_lines.iter().any(|l| l.contains("Finished 'build'")));
    let failing = detail
        .results
        .iter()
        .find(|r| r.unique_id == "test.v2demo.unique_c_id.549b5a6e6d")
        .unwrap();
    assert_eq!(failing.failures, Some(1));
    assert!(!detail.critical_path.is_empty());
    assert!(detail.log.iter().any(|l| l.contains("Finished 'build'")));
    assert_eq!(core.list_runs(id).await.unwrap()[0].status, "error");
    assert!(core.active_run(id).await.unwrap().is_none());

    // latest statuses feed the tree, the attention list and node history
    let home = core.project_home(id).await.unwrap();
    assert!(home
        .attention
        .iter()
        .any(|a| a.unique_id == "model.v2demo.a" && a.status == "error" && a.run_id == Some(run)));
    assert_eq!(
        core.list_runs(id).await.unwrap()[0]
            .first_failure
            .as_ref()
            .map(|f| f.unique_id.as_str()),
        Some("model.v2demo.a")
    );

    // the model's status and its tests carry the message, failures and the run
    // where dbt v2 writes generic tests (seen in a real `dbt compile`, see compiled_fixture)
    let compiled = dir.join("target/compiled/v2demo/target/generic_tests");
    fs::create_dir_all(&compiled).unwrap();
    fs::write(
        compiled.join("unique_c_id.sql"),
        "select id from c group by 1 having count(*) > 1",
    )
    .unwrap();
    let a_node = core.get_node(id, "model.v2demo.a".into()).await.unwrap();
    let latest = a_node.latest.unwrap();
    assert!(latest.message.unwrap().contains("Database Error"));
    assert_eq!(latest.run_id, Some(run));
    let c_node = core.get_node(id, "model.v2demo.c".into()).await.unwrap();
    let t = c_node
        .tests
        .iter()
        .find(|t| t.unique_id == "test.v2demo.unique_c_id.549b5a6e6d")
        .unwrap();
    assert_eq!(t.status.as_deref(), Some("fail"));
    assert_eq!(t.failures, Some(1));
    assert_eq!(t.last_run_id, Some(run));
    assert!(t.message.is_some());
    assert_eq!(
        t.compiled_sql.as_deref(),
        Some("select id from c group by 1 having count(*) > 1")
    );
    let passing = c_node
        .tests
        .iter()
        .find(|t| t.unique_id == "test.v2demo.not_null_c_id.2f016e14d2")
        .unwrap();
    assert_eq!(passing.failures, Some(0));
    assert_eq!(passing.compiled_sql, None, "not compiled in target");
    assert!(passing
        .compiled_sql_missing
        .as_deref()
        .unwrap()
        .starts_with("Not compiled yet"));
    // the rows themselves for a unique test
    let rows = t.failing_rows_sql.as_deref().unwrap();
    assert!(
        rows.starts_with("select *\nfrom ") && rows.contains("where id in ("),
        "{rows}"
    );
    let tree = core.resource_tree(id).await.unwrap();
    assert_eq!(
        tree.iter()
            .find(|t| t.name == "c")
            .unwrap()
            .status
            .as_deref(),
        Some("success")
    );
    assert_eq!(
        core.node_history(id, "model.v2demo.a".into())
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn second_command_queues_behind_the_first_and_cancel_works() {
    let (_t, dir, core, sink, id) = setup(false).await;
    let first = core.run_command(id, "run -s a".into()).await.unwrap();
    let second = core.run_command(id, "run -s b".into()).await.unwrap();
    assert!(
        wait_until(Duration::from_secs(5), || sink.for_run(first).iter().any(
            |u| u.nodes.get("model.v2demo.c").map(String::as_str) == Some("running")
        ))
        .await
    );
    let live = core.active_run(id).await.unwrap().unwrap();
    assert_eq!(live.summary.id, first);
    assert_eq!(live.summary.status, "running");
    let runs = core.list_runs(id).await.unwrap();
    assert_eq!(
        runs.iter().find(|r| r.id == second).unwrap().status,
        "queued"
    );

    core.set_target(id, Some("prod".into())).await.unwrap();
    // previews run during the build: show takes no lock (ruling 6)
    let r = core.preview(id, "model.v2demo.a".into(), 10).await.unwrap();
    assert_eq!(r.columns, vec!["id"]);

    assert_eq!(r.target.as_deref(), Some("prod"));
    assert!(!r.ran_at.is_empty());
    assert!(r.defer_path.is_none());
    // cancel the first: SIGINT stops it, then the second starts
    let t0 = Instant::now();
    core.cancel_run(first).await.unwrap();
    let fin = wait_finished(&sink, first, Duration::from_secs(5)).await;
    assert_eq!(fin.summary.status, "cancelled");
    assert!(t0.elapsed() < Duration::from_secs(2));
    assert_eq!(
        fin.nodes.get("model.v2demo.c").map(String::as_str),
        Some("skipped")
    );
    assert!(
        wait_until(Duration::from_secs(5), || sink
            .for_run(second)
            .iter()
            .any(|u| u.summary.status == "running"))
        .await
    );
    assert!(
        wait_until(Duration::from_secs(5), || calls(&dir)
            .contains("run -s b --log-format json --target dev"))
        .await
    );
    assert_eq!(
        sink.for_run(second)
            .last()
            .unwrap()
            .summary
            .target
            .as_deref(),
        Some("dev")
    );
    core.cancel_run(second).await.unwrap();
    let fin2 = wait_finished(&sink, second, Duration::from_secs(5)).await;
    assert_eq!(fin2.summary.status, "cancelled");
    let d1 = core.get_run(first).await.unwrap();
    let d2 = core.get_run(second).await.unwrap();
    assert!(
        d2.summary.started_at.unwrap() >= d1.summary.finished_at.unwrap(),
        "runs never overlap"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_escalates_to_sigkill() {
    let (_t, _dir, core, sink, id) = setup(false).await;
    let run = core
        .run_command(id, "run --vars stubborn".into())
        .await
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(5), || sink
            .for_run(run)
            .iter()
            .any(|u| !u.nodes.is_empty()))
        .await
    );
    let t0 = Instant::now();
    core.cancel_run(run).await.unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(5)).await;
    assert_eq!(fin.summary.status, "cancelled");
    // the script ignores SIGINT, so it took the grace period (300 ms here) and SIGKILL
    assert!(
        t0.elapsed() >= Duration::from_millis(250),
        "{:?}",
        t0.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelling_a_queued_run_never_starts_it() {
    let (_t, dir, core, sink, id) = setup(false).await;
    let first = core.run_command(id, "run -s a".into()).await.unwrap();
    let second = core.run_command(id, "build".into()).await.unwrap();
    core.cancel_run(second).await.unwrap();
    let fin = wait_finished(&sink, second, Duration::from_secs(5)).await;
    assert_eq!(fin.summary.status, "cancelled");
    core.cancel_run(first).await.unwrap();
    wait_finished(&sink, first, Duration::from_secs(5)).await;
    assert!(!calls(&dir).contains("build"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rejected_commands_and_preview() {
    let (_t, _dir, core, _sink, id) = setup(false).await;
    assert!(core
        .run_command(id, "build --log-format text".into())
        .await
        .is_err());
    let r = core.preview(id, "model.v2demo.b".into(), 5).await.unwrap();
    assert_eq!(r.columns, vec!["id"]);
    assert_eq!(r.rows.len(), 1);
    let r = core
        .run_sql(id, "select 1 as id limit 3".into(), 100)
        .await
        .unwrap();
    assert_eq!(r.rows.len(), 1);
    assert!(calls(&_dir)
        .contains("show --inline select 1 as id --limit 3 --output json --log-format json"));
    let h = core.query_history(id).await.unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].sql, "select 1 as id limit 3");
    assert_eq!(h[0].rows, Some(1));
    assert!(!h[0].truncated, "1 row under a limit of 3");
    assert!(h[0].elapsed_ms.is_some());
    // one row with limit 1 filled the limit: the history says "1+ rows"
    core.run_sql(id, "select 1 as id".into(), 1).await.unwrap();
    let h = core.query_history(id).await.unwrap();
    assert_eq!((h[0].rows, h[0].truncated), (Some(1), true));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn show_runs_outside_the_lock_in_the_cache_and_cancel_kills_it() {
    use loupe_lib::types::ShowEditor;
    let (_t, dir, core, sink, id) = setup(false).await;
    let run = core.run_command(id, "run -s a".into()).await.unwrap();
    assert!(
        wait_until(Duration::from_secs(5), || sink
            .for_run(run)
            .iter()
            .any(|u| u.summary.status == "running"))
        .await
    );

    // while the run holds the lock, a query runs, with its own target and log folders
    let r = core.run_sql(id, "select 1 as id".into(), 10).await.unwrap();
    assert_eq!(r.rows.len(), 1);
    let show_target = core
        .cache_dir()
        .join("projects")
        .join(id.to_string())
        .join("show-target")
        .join("sql");
    let line = calls(&dir)
        .lines()
        .find(|l| l.starts_with("show --inline select 1"))
        .unwrap()
        .to_string();
    assert!(
        line.contains(&format!("--target-path {}", show_target.display())),
        "{line}"
    );
    assert!(line.contains("--log-path"), "{line}");

    // with defer on, the Compiled view defers like the query does (ruling 23)
    let prod = _t.path().join("prod");
    fs::create_dir_all(&prod).unwrap();
    fs::copy(
        fixtures().join("manifest_demo.json"),
        prod.join("manifest.json"),
    )
    .unwrap();
    core.set_defer(id, Some(prod.display().to_string()), true)
        .await
        .unwrap();
    let sql = core
        .compile_sql(id, "select * from {{ ref('a') }};".into())
        .await
        .unwrap();
    assert!(sql.starts_with("select * from"), "{sql}");
    let line = calls(&dir)
        .lines()
        .find(|l| l.starts_with("compile --inline"))
        .unwrap()
        .to_string();
    assert!(
        line.contains(&format!("--defer --state {}", prod.display())),
        "{line}"
    );
    core.run_sql(id, "select 3 as id".into(), 10).await.unwrap();
    let line = calls(&dir)
        .lines()
        .find(|l| l.starts_with("show --inline select 3"))
        .unwrap()
        .to_string();
    assert!(line.contains("--defer --state"), "{line}");

    // Cancel stops a slow query at once (SIGINT to its group), and it is not in the history
    let slow = {
        let core = core.clone();
        tokio::spawn(async move { core.run_sql(id, "select 'slow'".into(), 10).await })
    };
    assert!(wait_until(Duration::from_secs(5), || calls(&dir).contains("slow")).await);
    let t0 = Instant::now();
    core.cancel_show(id, ShowEditor::Sql).await.unwrap();
    let err = slow.await.unwrap().unwrap_err();
    assert_eq!(err, "Query cancelled.");
    assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
    assert!(core
        .query_history(id)
        .await
        .unwrap()
        .iter()
        .all(|q| !q.sql.contains("slow")));

    // a new query in the same editor cancels the running one; other editors are left alone
    let slow = {
        let core = core.clone();
        tokio::spawn(async move { core.run_sql(id, "select 'slow' as x".into(), 10).await })
    };
    assert!(
        wait_until(Duration::from_secs(5), || calls(&dir)
            .contains("'slow' as x"))
        .await
    );
    let r = core.preview(id, "model.v2demo.a".into(), 10).await.unwrap();
    assert_eq!(r.rows.len(), 1);
    assert!(
        !slow.is_finished(),
        "a preview doesn't cancel the SQL page's query"
    );
    core.run_sql(id, "select 2 as id".into(), 10).await.unwrap();
    let err = tokio::time::timeout(Duration::from_secs(2), slow)
        .await
        .expect("the replaced query stops")
        .unwrap()
        .unwrap_err();
    assert_eq!(err, "Query cancelled.");

    core.cancel_run(run).await.unwrap();
    wait_finished(&sink, run, Duration::from_secs(5)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failed_lineage_refresh_is_reported_on_column_lineage() {
    let (_t, _dir, core, sink, id) = setup(false).await;
    let before = core
        .column_lineage(id, "model.v2demo.b".into(), "id".into())
        .await
        .unwrap();
    assert!(!before.available);
    assert_eq!(before.failed_run, None);

    let run = core.refresh_lineage(id).await.unwrap();
    let done = wait_finished(&sink, run, Duration::from_secs(10)).await;
    assert_eq!(done.summary.status, "error");
    let cl = core
        .column_lineage(id, "model.v2demo.b".into(), "id".into())
        .await
        .unwrap();
    assert!(!cl.available);
    assert_eq!(cl.failed_run, Some(run));
    assert!(cl.reason.unwrap().starts_with("Refresh lineage failed"));
    assert_eq!(
        cl.error.as_deref(),
        Some(
            "not yet implemented: extension logical plan lineage analysis \
             (dbt panicked at crates/dbt-lineage/src/compute_lineage.rs:601:38)"
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn watcher_parses_after_edits_and_reloads_on_artifacts() {
    let (_t, dir, core, sink, id) = setup(true).await;
    core.get_project(id).await.unwrap(); // opens the project and starts watching
    tokio::time::sleep(Duration::from_millis(300)).await;

    // a .sql save schedules one parse
    fs::write(dir.join("models/a.sql"), "select 2 as id\n").unwrap();
    assert!(
        wait_until(Duration::from_secs(10), || calls(&dir).contains("parse")).await,
        "parse never ran"
    );
    assert!(
        wait_until(Duration::from_secs(5), || !sink
            .index
            .lock()
            .unwrap()
            .is_empty())
        .await
    );
    let home = core.project_home(id).await.unwrap();
    let edit = &home.recent_edits[0];
    assert_eq!(edit.path, "models/a.sql");
    assert_eq!(edit.unique_id.as_deref(), Some("model.v2demo.a"));
    assert!(
        wait_until(Duration::from_secs(5), || core_home_state(&core, id)
            == "parsed")
        .await
    );

    // an artifact change reloads the index and emits index-updated
    let before = sink.index.lock().unwrap().len();
    let mut m = fs::read_to_string(dir.join("target/manifest.json")).unwrap();
    m = m.replace("\"generated_at\":\"", "\"generated_at\":\"X");
    fs::write(dir.join("target/manifest.json"), m).unwrap();
    assert!(
        wait_until(Duration::from_secs(10), || sink.index.lock().unwrap().len()
            > before)
        .await
    );
    let p = core.get_project(id).await.unwrap();
    assert!(p.manifest_parsed_at.unwrap().starts_with('X'));

    // ignored folders don't trigger anything
    let n = calls(&dir).matches("parse").count();
    fs::create_dir_all(dir.join("logs")).unwrap();
    fs::write(dir.join("logs/query_log.sql"), "select 1").unwrap();
    fs::write(dir.join("target/compiled.sql"), "select 1").unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(calls(&dir).matches("parse").count(), n);
}

fn core_home_state(core: &std::sync::Arc<loupe_lib::core::Core>, id: i64) -> String {
    let rt = tokio::runtime::Handle::current();
    let core = core.clone();
    std::thread::spawn(move || {
        rt.block_on(core.project_home(id)).unwrap().recent_edits[0]
            .parse_state
            .clone()
    })
    .join()
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn completions_cover_nodes_folders_targets_and_selectors() {
    let (_t, dir, core, _sink, id) = setup(false).await;
    fs::write(
        dir.join("selectors.yml"),
        "selectors:\n  - name: nightly\n    definition: 'tag:nightly'\n",
    )
    .unwrap();
    let c = core.completions(id).await.unwrap();
    let names: Vec<&str> = c.nodes.iter().map(|n| n.selector.as_str()).collect();
    assert_eq!(
        names,
        vec!["a", "b", "c"],
        "tests and the inline node left out"
    );
    assert_eq!(c.nodes[0].path.as_deref(), Some("models/a.sql"));
    assert_eq!(c.folders, vec!["models"]);
    assert_eq!(c.packages, vec!["v2demo"]);
    assert_eq!(c.materializations, vec!["view"]);
    assert_eq!(c.targets, vec!["dev", "prod"]);
    assert_eq!(c.selectors, vec!["nightly"]);
}

// ---- Changes (plan Task 6, ruling 14) ----

/// Waits for a final changes-updated state (ready or error) and returns it.
async fn changes_settled(sink: &Collector) -> loupe_lib::types::ChangesState {
    use loupe_lib::types::ChangesPhase;
    let settled = || {
        sink.changes
            .lock()
            .unwrap()
            .last()
            .map(|u| u.state.clone())
            .filter(|s| matches!(s.state, ChangesPhase::Ready | ChangesPhase::Error))
    };
    assert!(
        wait_until(Duration::from_secs(20), || settled().is_some()).await,
        "change set never settled"
    );
    settled().unwrap()
}

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn build_changes_refuses_without_a_ready_set() {
    let (_t, _dir, core, _sink, id) = setup(false).await;
    let e = core
        .build_changes(id, loupe_lib::types::BuildWhich::Changed, None)
        .await
        .unwrap_err();
    assert!(e.contains("not ready"), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn production_base_with_defer_builds_with_favor_state() {
    use loupe_lib::types::*;
    let (t, dir, core, sink, id) = setup(false).await;
    let prod = t.path().join("prod");
    fs::create_dir_all(&prod).unwrap();
    fs::copy(
        fixtures().join("manifest_demo.json"),
        prod.join("manifest.json"),
    )
    .unwrap();
    core.set_defer(id, Some(prod.display().to_string()), true)
        .await
        .unwrap();
    core.set_change_base(id, ChangeBaseKind::Production)
        .await
        .unwrap();
    let st = changes_settled(&sink).await;
    assert_eq!(st.state, ChangesPhase::Ready, "{:?}", st.error);
    assert!(
        !st.available_kinds.contains(&ChangeBaseKind::Branch),
        "no git repo"
    );
    let set = st.set.unwrap();
    assert_eq!(set.base.kind, ChangeBaseKind::Production);
    assert!(set.base.includes_merged_note);
    assert_eq!(
        set.command.defer.as_deref(),
        Some(format!("--defer --favor-state --state {}", prod.display()).as_str())
    );
    assert!(!set.command.impacted.contains("--defer"));
    assert_eq!(
        set.command.state_selector,
        format!("state:modified+ --state {}", prod.display())
    );
    let names: Vec<&str> = set.roots.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["new_model", "stg_orders"]);
    let c = calls(&dir);
    assert!(c.contains("ls --select state:modified --resource-type model seed source exposure"));
    assert!(c.contains("ls --select state:modified.body --resource-type snapshot"));
    assert!(c.contains(&format!("--state {}", prod.display())));
    assert!(!dir.join("logs").exists(), "ls logs go to the cache");

    // Two simultaneous clicks must start only one Changes build.
    let (a, b) = tokio::join!(
        core.build_changes(id, BuildWhich::Impacted, Some(true)),
        core.build_changes(id, BuildWhich::Impacted, Some(true))
    );
    let run = match (a, b) {
        (Ok(run), Err(e)) | (Err(e), Ok(run)) if e.contains("already") => run,
        other => panic!("expected exactly one Changes run: {other:?}"),
    };
    let fin = wait_finished(&sink, run, Duration::from_secs(10)).await;
    assert!(fin.summary.deferred);
    let build = calls(&dir)
        .lines()
        .find(|l| l.starts_with("build"))
        .unwrap()
        .to_string();
    assert!(
        build.starts_with("build -s new_model+ stg_orders+"),
        "{build}"
    );
    assert!(build.contains("--defer --favor-state --state"), "{build}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn git_base_defers_unless_the_toggle_is_off() {
    use loupe_lib::types::*;
    if loupe_lib::util::find_executable("git").is_none() {
        return;
    }
    let (t, dir, core, sink, id) = setup(false).await;
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "one"]);
    fs::write(dir.join("models/a.sql"), "select 2 as id\n").unwrap();
    let prod = t.path().join("prod");
    fs::create_dir_all(&prod).unwrap();
    fs::copy(
        fixtures().join("manifest_demo.json"),
        prod.join("manifest.json"),
    )
    .unwrap();
    core.set_defer(id, Some(prod.display().to_string()), true)
        .await
        .unwrap();
    let before = fs::read_dir(dir.join(".git")).unwrap().count();

    core.set_change_base(id, ChangeBaseKind::Uncommitted)
        .await
        .unwrap();
    let st = changes_settled(&sink).await;
    assert_eq!(
        st.state,
        ChangesPhase::Ready,
        "{:?} {:?}",
        st.error,
        st.dbt_output
    );
    assert_eq!(
        st.available_kinds,
        vec![
            ChangeBaseKind::Uncommitted,
            ChangeBaseKind::Branch,
            ChangeBaseKind::Production,
            ChangeBaseKind::MyDev
        ]
    );
    let set = st.set.unwrap();
    // a git base defers to the configured production manifest too (review: builds from
    // Changes defer by default), with the flags kept apart for the page's toggle
    assert!(set.command.defer.is_some());
    assert!(
        set.command.defer_default,
        "defer toggle on and a prod manifest"
    );
    assert!(!set.command.impacted.contains("--defer"));
    assert!(set
        .command
        .state_selector
        .starts_with("state:modified+ --state "));
    assert!(set.files.iter().any(|f| f.path == "models/a.sql"));
    assert!(set.base.label.starts_with("vs HEAD at "));
    // the base was parsed in the cache, not the project
    let c = calls(&dir);
    assert!(!c.contains("parse --packages-install-path"), "{c}");
    let bases = core.cache_dir().join("bases").join(id.to_string());
    assert_eq!(fs::read_dir(&bases).unwrap().count(), 1);
    assert_eq!(fs::read_dir(dir.join(".git")).unwrap().count(), before);

    // a second request with nothing changed reuses the set (no new ls)
    let ls_before = calls(&dir).matches("ls --select").count();
    sink.changes.lock().unwrap().clear();
    core.get_changes(id, false).await.unwrap();
    let st = changes_settled(&sink).await;
    assert_eq!(st.state, ChangesPhase::Ready);
    assert_eq!(calls(&dir).matches("ls --select").count(), ls_before);

    // no toggle given (the palette): defers
    let run = core
        .build_changes(id, BuildWhich::Changed, None)
        .await
        .unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(10)).await;
    assert!(fin.summary.deferred);
    let build = calls(&dir)
        .lines()
        .find(|l| l.starts_with("build"))
        .unwrap()
        .to_string();
    assert!(build.contains("--defer --favor-state --state"), "{build}");

    // the project's defer toggle off: defer is still offered, but off by default (ruling 23)
    let recompute = || async {
        // after a build the set goes stale; compute it again
        wait_until(Duration::from_secs(5), || {
            sink.changes
                .lock()
                .unwrap()
                .last()
                .is_some_and(|u| u.state.stale)
        })
        .await;
        sink.changes.lock().unwrap().clear();
        core.get_changes(id, true).await.unwrap();
        let st = changes_settled(&sink).await;
        assert_eq!(st.state, ChangesPhase::Ready);
        st.set.unwrap()
    };
    core.set_defer(id, Some(prod.display().to_string()), false)
        .await
        .unwrap();
    let set = recompute().await;
    assert!(set.command.defer.is_some());
    assert!(!set.command.defer_default);
    let run = core
        .build_changes(id, BuildWhich::Changed, None)
        .await
        .unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(10)).await;
    assert!(!fin.summary.deferred);
    let builds = |n: usize| {
        calls(&dir)
            .lines()
            .filter(|l| l.starts_with("build"))
            .nth(n)
            .unwrap()
            .to_string()
    };
    let build = builds(1);
    assert!(!build.contains("--defer"), "{build}");

    // the page's checkbox overrides the default per build
    recompute().await;
    let run = core
        .build_changes(id, BuildWhich::Changed, Some(true))
        .await
        .unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(10)).await;
    assert!(fin.summary.deferred);
    let build = builds(2);
    assert!(build.contains("--defer --favor-state --state"), "{build}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn changes_errors_are_written_for_the_user() {
    use loupe_lib::types::*;
    let (_t, _dir, core, sink, id) = setup(false).await;
    // not a git repo: Branch fails with notGit, Production has no folder
    let st = core.get_changes(id, false).await.unwrap();
    assert_eq!(st.kind, ChangeBaseKind::Branch);
    // My dev is always offered, empty until a build (spec D9)
    assert_eq!(st.available_kinds, vec![ChangeBaseKind::MyDev]);
    let st = changes_settled(&sink).await;
    assert_eq!(st.error_kind, Some(ChangesErrorKind::NotGit));
    sink.changes.lock().unwrap().clear();
    core.set_change_base(id, ChangeBaseKind::Production)
        .await
        .unwrap();
    let st = changes_settled(&sink).await;
    assert_eq!(st.error_kind, Some(ChangesErrorKind::NoProdManifest));
    assert!(st.set.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn my_dev_base_merges_what_local_builds_put_in_dev() {
    use loupe_lib::types::*;
    let (t, dir, core, sink, id) = setup(false).await;
    let snap = core
        .cache_dir()
        .join("projects")
        .join(id.to_string())
        .join("my-dev");

    // before any build: offered, but empty, saying how to get a snapshot
    core.set_change_base(id, ChangeBaseKind::MyDev)
        .await
        .unwrap();
    let st = changes_settled(&sink).await;
    assert!(st.available_kinds.contains(&ChangeBaseKind::MyDev));
    assert_eq!(st.error_kind, Some(ChangesErrorKind::NoMyDevSnapshot));
    assert!(st
        .error
        .as_deref()
        .unwrap()
        .starts_with("Build something first"));
    assert!(st.set.is_none());

    let run = |cmd: &'static str| {
        let (core, sink) = (core.clone(), sink.clone());
        async move {
            let run = core.run_command(id, cmd.into()).await.unwrap();
            wait_finished(&sink, run, Duration::from_secs(10)).await;
            run
        }
    };
    // an --empty build, a test run and a build on another target leave no snapshot
    for cmd in [
        "build -s good --empty",
        "test",
        "build -s good --target prod",
        "build -s good --target=prod",
        "build -s good -t=prod",
    ] {
        run(cmd).await;
    }
    assert!(!snap.exists(), "no snapshot yet");

    // a build that failed still puts what succeeded into dev: c (a errored, b was skipped)
    let failed = run("build").await;
    let m: serde_json::Value =
        serde_json::from_slice(&fs::read(snap.join("manifest.json")).unwrap()).unwrap();
    let nodes = m["nodes"].as_object().unwrap();
    assert!(nodes.contains_key("model.v2demo.c"));
    assert!(!nodes.contains_key("model.v2demo.a"), "errored");
    assert!(!nodes.contains_key("model.v2demo.b"), "skipped");
    // tests and the rest come from the newest manifest
    assert!(nodes.contains_key("test.v2demo.unique_b_id.fd91545187"));
    assert!(m["metadata"].is_object() && m["macros"].is_object());
    assert!(!snap.starts_with(&dir), "never inside the project");

    // the project's own target typed out counts; the base resolves to the newest update
    // (the fake dbt reads its verb from the first word; the parser is tested in runner.rs)
    let good = run("build -s good --target dev").await;
    assert_ne!(good, failed);
    sink.changes.lock().unwrap().clear();
    core.get_changes(id, true).await.unwrap();
    let st = changes_settled(&sink).await;
    assert_eq!(st.state, ChangesPhase::Ready, "{:?}", st.error);
    let set = st.set.unwrap();
    assert_eq!(set.base.kind, ChangeBaseKind::MyDev);
    assert_eq!(set.base.snapshot_run_id, Some(good));
    assert_eq!(
        set.base.snapshot_run_command.as_deref(),
        Some("build -s good --target dev")
    );
    assert!(set.base.snapshot_at.is_some());
    assert_eq!(set.base.manifest_age, None, "no production age warning");
    assert!(calls(&dir).contains(&format!("--state {}", snap.display())));
    assert_eq!(
        set.command.state_selector,
        format!("state:modified+ --state {}", snap.display())
    );
    // no production manifest: builds from this base never defer, least of all to itself
    assert_eq!(set.command.defer, None);

    // with a production manifest, builds from My dev defer to production as usual
    let prod = t.path().join("prod");
    fs::create_dir_all(&prod).unwrap();
    fs::copy(
        fixtures().join("manifest_demo.json"),
        prod.join("manifest.json"),
    )
    .unwrap();
    core.set_defer(id, Some(prod.display().to_string()), true)
        .await
        .unwrap();
    sink.changes.lock().unwrap().clear();
    core.get_changes(id, true).await.unwrap();
    let set = changes_settled(&sink).await.set.unwrap();
    assert_eq!(set.base.kind, ChangeBaseKind::MyDev);
    assert_eq!(
        set.command.defer.as_deref(),
        Some(format!("--defer --favor-state --state {}", prod.display()).as_str())
    );
    // what dbt was started with: selection against the snapshot (ls), the build defers to prod
    let ls: Vec<String> = calls(&dir)
        .lines()
        .filter(|l| l.starts_with("ls "))
        .map(String::from)
        .collect();
    assert!(ls
        .iter()
        .rev()
        .take(2)
        .all(|l| l.contains(&format!("--state {}", snap.display()))));
    let builds_before = calls(&dir)
        .lines()
        .filter(|l| l.starts_with("build"))
        .count();
    let b = core
        .build_changes(id, BuildWhich::Changed, Some(true))
        .await
        .unwrap();
    wait_finished(&sink, b, Duration::from_secs(10)).await;
    let build = calls(&dir)
        .lines()
        .filter(|l| l.starts_with("build"))
        .nth(builds_before)
        .unwrap()
        .to_string();
    assert!(
        build.contains(&format!("--defer --favor-state --state {}", prod.display())),
        "{build}"
    );
    assert!(!build.contains(&snap.display().to_string()), "{build}");

    // removing the project removes its cache, My dev included (ids can be reused)
    let project_cache = snap.parent().unwrap().to_path_buf();
    assert!(project_cache.exists());
    core.remove_project(id).await.unwrap();
    assert!(!project_cache.exists());
}

// ---- Health (plan Task 7, ruling 10) ----

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn health_checks_run_as_runs_and_store_results() {
    use loupe_lib::types::*;
    let (_t, dir, core, sink, id) = setup(false).await;
    let h = core.get_health(id).await.unwrap();
    assert!(h.connection.is_none() && h.running.is_none());
    assert_eq!(h.source_count, 0);

    // drift without a catalog: stored at once, no run
    assert_eq!(
        core.run_health_check(id, HealthCheckKind::Drift)
            .await
            .unwrap(),
        None
    );
    let d = core.get_health(id).await.unwrap().drift.unwrap();
    assert_eq!(d.status, HealthStatus::None);

    let run = core
        .run_health_check(id, HealthCheckKind::Connection)
        .await
        .unwrap()
        .unwrap();
    wait_finished(&sink, run, Duration::from_secs(10)).await;
    assert!(calls(&dir).contains("debug --connection --log-format json"));
    let c = core.get_health(id).await.unwrap().connection.unwrap();
    assert_eq!(c.status, HealthStatus::Success);
    assert_eq!(c.summary, "ok, duckdb dev");
    assert_eq!(c.payload.message, "All checks passed!");
    let runs = core.list_runs(id).await.unwrap();
    assert!(runs.iter().any(|r| r.command == "debug --connection"));

    // freshness exits 1 on a stale source but its sources.json still counts
    let run = core
        .run_health_check(id, HealthCheckKind::Freshness)
        .await
        .unwrap()
        .unwrap();
    wait_finished(&sink, run, Duration::from_secs(10)).await;
    let f = core.get_health(id).await.unwrap().freshness.unwrap();
    assert_eq!(f.status, HealthStatus::Error);
    assert_eq!(f.payload.rows.len(), 2);
    assert_eq!(f.payload.rows[0].status, "error");

    // catalog refresh recomputes drift
    let run = core
        .run_health_check(id, HealthCheckKind::Catalog)
        .await
        .unwrap()
        .unwrap();
    wait_finished(&sink, run, Duration::from_secs(10)).await;
    let d = core.get_health(id).await.unwrap().drift.unwrap();
    assert_ne!(d.status, HealthStatus::None);
    assert!(d.payload.catalog_at.is_some());
    assert!(d
        .payload
        .rows
        .iter()
        .any(|r| r.kind == DriftKind::NotBuilt && r.name == "a"));
}

//! End to end against real dbt-oss. Ignored by default; run with
//!   LOUPE_TEST_DBT=/path/to/.venv/bin/dbt cargo test --test real_dbt -- --ignored fixture
//! (copies tests/fixture_project to a temp folder and links that dbt into its .venv), or
//!   LOUPE_TEST_PROJECT=/path/to/a/duckdb/dbt/project cargo test --test real_dbt -- --ignored existing
//! (runs build in that project, which must have its own uv .venv).

// Links dbt into a Unix `.venv/bin` with a Unix symlink.
#![cfg(unix)]

mod common;

use common::*;
use loupe_lib::types::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if matches!(n.as_ref(), "target" | "logs" | ".venv") || n.ends_with(".duckdb") {
            continue;
        }
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(&name));
        } else {
            std::fs::copy(e.path(), to.join(&name)).unwrap();
        }
    }
}

fn merged_nodes(sink: &Collector, run: RunId) -> std::collections::BTreeMap<String, String> {
    let mut m = std::collections::BTreeMap::new();
    for u in sink.for_run(run) {
        m.extend(u.nodes);
    }
    m
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn fixture_project_end_to_end() {
    let dbt = PathBuf::from(
        std::env::var("LOUPE_TEST_DBT").expect("set LOUPE_TEST_DBT to a dbt-oss 2 binary"),
    );
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("fixture");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture_project"),
        &root,
    );
    std::fs::write(root.join("pyproject.toml"), "").unwrap();
    std::fs::create_dir_all(root.join(".venv/bin")).unwrap();
    std::os::unix::fs::symlink(&dbt, root.join(".venv/bin/dbt")).unwrap();

    let (core, sink) = core(Duration::from_secs(5), true);
    let added = core
        .add_folder(t.path().display().to_string())
        .await
        .unwrap();
    let id = added[0].id;
    assert_eq!(added[0].dbt.flavour, "oss");
    assert!(added[0].dbt.version.as_deref().unwrap().starts_with("2."));

    let p = core.get_project(id).await.unwrap();
    assert!(p.index_error.unwrap().starts_with("No manifest yet"));
    assert_eq!(p.targets, vec!["dev", "ci"]);

    // parse from the command bar; the watcher reloads the index
    let run = core.run_command(id, "parse".into()).await.unwrap();
    assert_eq!(
        wait_finished(&sink, run, Duration::from_secs(60))
            .await
            .summary
            .status,
        "success"
    );
    assert!(
        wait_until(Duration::from_secs(10), || !sink
            .index
            .lock()
            .unwrap()
            .is_empty())
        .await
    );
    let p = core.get_project(id).await.unwrap();
    assert_eq!(p.index_error, None);
    assert_eq!(p.counts["model"], 3);

    let tree = core.resource_tree(id).await.unwrap();
    assert!(tree
        .iter()
        .any(|t| t.name == "orders" && t.folder == "marts"));
    assert_eq!(
        core.search(id, "orders".into()).await.unwrap()[0].name,
        "orders"
    );
    let lin = core
        .get_lineage(id, "model.loupe_fixture.orders".into(), 2, 2)
        .await
        .unwrap();
    assert_eq!(lin.nodes.len(), 5);

    // build streams batches and stores node results and the critical path
    let run = core.run_command(id, "build".into()).await.unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(120)).await;
    let detail = core.get_run(run).await.unwrap();
    assert_eq!(fin.summary.status, "success", "{:?}", detail.log);
    assert!(sink.for_run(run).len() >= 3);
    let nodes = merged_nodes(&sink, run);
    assert_eq!(nodes["model.loupe_fixture.orders"], "success");
    assert_eq!(detail.results.len(), 10);
    assert!(detail
        .results
        .iter()
        .all(|r| r.thread.is_some() && r.completed_at.is_some()));
    assert!(!detail.critical_path.is_empty());
    assert!(detail
        .critical_path
        .contains(&"model.loupe_fixture.orders".to_string()));

    let node = core
        .get_node(id, "model.loupe_fixture.orders".into())
        .await
        .unwrap();
    assert!(node.compiled_code.is_some());
    assert!(!node.compiled_stale);
    assert_eq!(node.latest.unwrap().status, "success");
    assert_eq!(node.tests.len(), 3);

    let rows = core
        .preview(id, "model.loupe_fixture.orders".into(), 100)
        .await
        .unwrap();
    assert_eq!(
        rows.columns,
        vec!["order_id", "customer", "status", "revenue"]
    );
    assert_eq!(rows.rows.len(), 3);
    let rows = core
        .run_sql(
            id,
            "select count(*) as n from {{ ref('orders') }} limit 5".into(),
            100,
        )
        .await
        .unwrap();
    assert_eq!(rows.rows, vec![vec![serde_json::json!(3)]]);
    let loop_sql = r#"{% set models = ['orders', 'stg_payments'] %}
        {% for model in models %}
            select '{{ model }}' as model_name, count(*) as n from {{ ref(model) }}
            {% if not loop.last %} union all {% endif %}
        {% endfor %}"#;
    let compiled = core.compile_sql(id, loop_sql.into()).await.unwrap();
    assert!(compiled.to_lowercase().contains("union all"));
    assert!(!compiled.contains("{%"));
    let counts = core.run_sql(id, loop_sql.into(), 100).await.unwrap();
    assert_eq!(counts.rows.len(), 2);
    assert!(counts
        .rows
        .iter()
        .any(|row| row[0] == "orders" && row[1] == 3));
    let err = core
        .run_sql(id, "select nope from nowhere".into(), 10)
        .await
        .unwrap_err();
    assert!(err.contains("nowhere"), "{err}");

    let cl = core
        .column_lineage(id, "model.loupe_fixture.orders".into(), "order_id".into())
        .await
        .unwrap();
    assert!(!cl.available);
    assert!(cl
        .reason
        .unwrap()
        .starts_with("Column lineage needs full dbt"));
    let run = core.refresh_lineage(id).await.unwrap();
    wait_finished(&sink, run, Duration::from_secs(120)).await;
    let detail = core.get_run(run).await.unwrap();
    assert!(detail
        .log
        .iter()
        .any(|l| l.contains("static analysis engine")));
}

/// The newest settled Changes state (ready or error) after `f` asks for one.
async fn settled_changes(sink: &Collector) -> ChangesState {
    let settled = || {
        sink.changes
            .lock()
            .unwrap()
            .last()
            .map(|u| u.state.clone())
            .filter(|s| matches!(s.state, ChangesPhase::Ready | ChangesPhase::Error))
    };
    assert!(wait_until(Duration::from_secs(120), || settled().is_some()).await);
    settled().unwrap()
}

/// Spec D9 against real dbt: the My dev snapshot is merged per built node, stays a manifest dbt
/// accepts as `--state`, and `state:modified` against it shows what is stale in dev.
///   LOUPE_TEST_DBT=/path/to/.venv/bin/dbt cargo test --test real_dbt -- --ignored my_dev
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn fixture_my_dev_merges_partial_builds() {
    let dbt = PathBuf::from(
        std::env::var("LOUPE_TEST_DBT").expect("set LOUPE_TEST_DBT to a dbt-oss 2 binary"),
    );
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("fixture");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture_project"),
        &root,
    );
    std::fs::write(root.join("pyproject.toml"), "").unwrap();
    std::fs::create_dir_all(root.join(".venv/bin")).unwrap();
    std::os::unix::fs::symlink(&dbt, root.join(".venv/bin/dbt")).unwrap();
    // an ephemeral between stg_payments and a table: dbt never lists it as built
    std::fs::write(
        root.join("models/staging/eph_payments.sql"),
        "{{ config(materialized='ephemeral') }}\nselect order_id, amount from {{ ref('stg_payments') }}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("models/marts/payment_totals.sql"),
        "select sum(amount) as total from {{ ref('eph_payments') }}\n",
    )
    .unwrap();
    let (core, sink) = core(Duration::from_secs(5), true);
    let id = core
        .add_folder(t.path().display().to_string())
        .await
        .unwrap()[0]
        .id;

    let build = |cmd: &'static str| {
        let (core, sink) = (core.clone(), sink.clone());
        async move {
            let run = core.run_command(id, cmd.into()).await.unwrap();
            let fin = wait_finished(&sink, run, Duration::from_secs(120)).await;
            let log = core.get_run(run).await.unwrap().log;
            assert_eq!(fin.summary.status, "success", "{cmd}: {log:?}");
        }
    };
    let roots = || {
        let (core, sink) = (core.clone(), sink.clone());
        async move {
            sink.changes.lock().unwrap().clear();
            core.get_changes(id, true).await.unwrap();
            let st = settled_changes(&sink).await;
            assert_eq!(
                st.state,
                ChangesPhase::Ready,
                "{:?} {:?}",
                st.error,
                st.dbt_output
            );
            let set = st.set.unwrap();
            assert_eq!(set.base.kind, ChangeBaseKind::MyDev);
            let mut r: Vec<(String, ChangeKind)> =
                set.roots.into_iter().map(|r| (r.name, r.change)).collect();
            r.sort_by(|a, b| a.0.cmp(&b.0));
            r
        }
    };
    use ChangeKind::*;

    // first snapshot from a partial build: what was not built is not in dev yet
    // (the relationships test reads orders, which is not built yet)
    build("build -s +stg_orders --exclude test_name:relationships").await;
    core.set_change_base(id, ChangeBaseKind::MyDev)
        .await
        .unwrap();
    let r = roots().await;
    println!("after build -s +stg_orders: {r:?}");
    assert_eq!(
        r,
        vec![
            ("eph_payments".into(), Added),
            ("orders".into(), Added),
            ("payment_totals".into(), Added),
            ("stg_payments".into(), Added)
        ]
    );

    // everything built: nothing stale, the ephemeral included
    build("build").await;
    assert_eq!(roots().await, vec![]);

    // a changed ephemeral is stale until a model built from it is rebuilt
    let edit = |p: &str, extra: &str| {
        let f = root.join(p);
        let sql = std::fs::read_to_string(&f).unwrap();
        std::fs::write(&f, format!("{sql}\n-- {extra}\n")).unwrap();
    };
    edit("models/staging/eph_payments.sql", "edited");
    assert_eq!(roots().await, vec![("eph_payments".into(), Modified)]);
    build("build -s payment_totals").await;
    assert_eq!(roots().await, vec![]);

    // two models changed, one of them rebuilt: only the other is stale
    edit("models/staging/stg_orders.sql", "edited");
    edit("models/marts/orders.sql", "edited");
    let r = roots().await;
    println!("after editing two models: {r:?}");
    assert_eq!(
        r,
        vec![("orders".into(), Modified), ("stg_orders".into(), Modified)]
    );
    build("build -s stg_orders").await;
    let r = roots().await;
    println!("after build -s stg_orders: {r:?}");
    assert_eq!(r, vec![("orders".into(), Modified)]);
}

/// Compare with prod (compare spec §5) against real dbt and DuckDB: the fixture built into a
/// `prod` and a `main` (dev) schema of one database, with a seeded change in dev: one row added,
/// one value changed, one column added. The compare must report exactly that.
///   LOUPE_TEST_DBT=/path/to/.venv/bin/dbt cargo test --test real_dbt -- --ignored compare
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn fixture_compare_with_prod() {
    let dbt = PathBuf::from(
        std::env::var("LOUPE_TEST_DBT").expect("set LOUPE_TEST_DBT to a dbt-oss 2 binary"),
    );
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("fixture");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture_project"),
        &root,
    );
    std::fs::write(root.join("pyproject.toml"), "").unwrap();
    std::fs::create_dir_all(root.join(".venv/bin")).unwrap();
    std::os::unix::fs::symlink(&dbt, root.join(".venv/bin/dbt")).unwrap();
    // prod: the same database, its own schema
    std::fs::write(
        root.join("profiles.yml"),
        "loupe_fixture:\n  target: dev\n  outputs:\n    dev:\n      type: duckdb\n      path: fixture.duckdb\n      threads: 2\n    prod:\n      type: duckdb\n      path: fixture.duckdb\n      schema: prod\n      threads: 2\n",
    )
    .unwrap();
    // the key comes from unique_key (D4 rule 2)
    let orders = root.join("models/marts/orders.sql");
    let original = std::fs::read_to_string(&orders).unwrap();
    std::fs::write(&orders, format!("{{{{ config(unique_key='order_id') }}}}\n{original}")).unwrap();
    // ruling 27: NULL keys, a duplicate key, a sampled table with a volatile column. Prod's
    // versions first; dev's are written after the prod build.
    let model = |name: &str, sql: &str| {
        std::fs::write(
            root.join(format!("models/marts/{name}.sql")),
            format!("{{{{ config(materialized='table', unique_key='id') }}}}\n{sql}\n"),
        )
        .unwrap();
    };
    let values = |rows: &str| format!("select * from (values {rows}) t(id, v)");
    // 10.2M rows: above the 10M sampling threshold. loaded_at differs on every build.
    let big = |v: &str| {
        format!("select range as id, {v} as v, current_timestamp as loaded_at from range(10200000)")
    };
    model("cmp_nulls", &values("(1, 'a'), (2, 'b'), (null, 'c')"));
    model("cmp_dups", &values("(1, 'a'), (2, 'b')"));
    model("cmp_big", &big("range % 7"));

    let (core, sink) = core(Duration::from_secs(5), true);
    let id = core
        .add_folder(t.path().display().to_string())
        .await
        .unwrap()[0]
        .id;
    let run = |cmd: &'static str| {
        let (core, sink) = (core.clone(), sink.clone());
        async move {
            let run = core.run_command(id, cmd.into()).await.unwrap();
            let fin = wait_finished(&sink, run, Duration::from_secs(120)).await;
            let log = core.get_run(run).await.unwrap().log;
            assert_eq!(fin.summary.status, "success", "{cmd}: {log:?}");
        }
    };

    run("build --target prod").await;
    let prod_dir = t.path().join("prod-state");
    std::fs::create_dir_all(&prod_dir).unwrap();
    std::fs::copy(
        root.join("target/manifest.json"),
        prod_dir.join("manifest.json"),
    )
    .unwrap();
    core.set_defer(id, Some(prod_dir.display().to_string()), false)
        .await
        .unwrap();

    // the seeded change, built into dev
    std::fs::write(
        &orders,
        "{{ config(unique_key='order_id') }}\nselect\n    o.order_id,\n    o.customer,\n    case when o.order_id = 2 then 'shipped' else o.status end as status,\n    coalesce(sum(p.amount), 0) as revenue,\n    1 as extra\nfrom {{ ref('stg_orders') }} o\nleft join {{ ref('stg_payments') }} p on p.order_id = o.order_id\ngroup by 1, 2, 3\nunion all\nselect 4, 'dave', 'placed', 0, 1\n",
    )
    .unwrap();
    model("cmp_nulls", &values("(1, 'a'), (2, 'b'), (null, 'c'), (null, 'd')"));
    model("cmp_dups", &values("(1, 'a'), (2, 'b'), (2, 'c')"));
    // 10,200 of 10.2M rows change v
    model("cmp_big", &big("case when range % 1000 = 0 then -1 else range % 7 end"));
    // without tests: the seeded row breaks the relationships and unit tests on purpose
    run("build -s +orders cmp_nulls cmp_dups cmp_big --exclude resource_type:test resource_type:unit_test").await;

    core.set_change_base(id, ChangeBaseKind::Production)
        .await
        .unwrap();
    sink.changes.lock().unwrap().clear();
    core.get_changes(id, true).await.unwrap();
    let st = settled_changes(&sink).await;
    assert_eq!(st.state, ChangesPhase::Ready, "{:?} {:?}", st.error, st.dbt_output);
    let mut roots: Vec<String> = st.set.unwrap().roots.into_iter().map(|r| r.name).collect();
    roots.sort();
    assert_eq!(roots, vec!["cmp_big", "cmp_dups", "cmp_nulls", "orders"]);

    let uid = "model.loupe_fixture.orders".to_string();
    let d = core.diff_results(id).await.unwrap();
    assert!(d.prod_configured);
    let node = |d: &DiffResults, uid: &str| d.nodes.iter().find(|n| n.unique_id == uid).cloned().unwrap();
    let n = &node(&d, &uid);
    assert_eq!((n.unique_id.as_str(), n.blocked.as_deref()), (uid.as_str(), None));
    assert_eq!(n.key, vec!["order_id"]);
    assert_eq!(n.key_source, Some(KeySource::UniqueKey));

    let s = core.compare_model(id, uid.clone()).await.unwrap();
    let r = &s.result;
    println!("{}", serde_json::to_string_pretty(r).unwrap());
    assert!(r.in_prod);
    assert_eq!(r.dev_relation, r#""fixture"."main"."orders""#);
    assert_eq!(r.prod_relation.as_deref(), Some(r#""fixture"."prod"."orders""#));
    assert_eq!((r.dev_rows, r.prod_rows), (4, Some(3)));
    assert_eq!(
        (r.added, r.removed, r.changed, r.matched),
        (Some(1), Some(0), Some(1), Some(3))
    );
    let added: Vec<&str> = r.columns_added.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(added, ["extra"]);
    assert!(r.columns_removed.is_empty() && r.columns_retyped.is_empty());
    let mm: Vec<(&str, Option<u64>)> = r
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.mismatches))
        .collect();
    assert_eq!(
        mm,
        vec![("customer", Some(0)), ("status", Some(1)), ("revenue", Some(0))]
    );
    assert_eq!(r.sample_pct, None);

    // stored, current, and the drill-down query runs in the SQL workbench
    let d = core.diff_results(id).await.unwrap();
    let stored = node(&d, &uid).result.unwrap();
    assert_eq!((stored.stale.as_deref(), stored.result.changed), (None, Some(1)));
    let sql = core
        .diff_drill_sql(id, uid.clone(), "column".into(), Some("status".into()))
        .await
        .unwrap();
    let rows = core.run_sql(id, sql, 100).await.unwrap();
    assert_eq!(rows.columns, vec!["order_id", "dev_status", "prod_status"]);
    assert_eq!(
        rows.rows,
        vec![vec![
            serde_json::json!(2),
            serde_json::json!("shipped"),
            serde_json::json!("placed")
        ]]
    );
    let sql = core.diff_drill_sql(id, uid.clone(), "added".into(), None).await.unwrap();
    let rows = core.run_sql(id, sql, 100).await.unwrap();
    assert_eq!(rows.rows.len(), 1);
    assert_eq!(rows.rows[0][0], serde_json::json!(4));

    // NULL keys are counted apart, not as one added and one removed
    let r = core.compare_model(id, "model.loupe_fixture.cmp_nulls".into()).await.unwrap().result;
    println!("cmp_nulls: {}", serde_json::to_string(&r).unwrap());
    assert_eq!((r.dev_null_keys, r.prod_null_keys), (Some(2), Some(1)));
    assert_eq!(
        (r.added, r.removed, r.changed, r.matched),
        (Some(0), Some(0), Some(0), Some(2))
    );

    // a duplicate key withholds the keyed counts and falls back to the profile view
    let r = core.compare_model(id, "model.loupe_fixture.cmp_dups".into()).await.unwrap().result;
    println!("cmp_dups: {}", serde_json::to_string(&r).unwrap());
    assert_eq!((r.dev_duplicate_keys, r.prod_duplicate_keys), (Some(1), Some(0)));
    assert!(r.key.is_empty() && r.added.is_none() && r.changed.is_none());
    assert!(r.key_note.as_deref().unwrap().starts_with("Duplicate keys: 1 in dev and 0 in prod"), "{:?}", r.key_note);
    assert_eq!((r.dev_rows, r.prod_rows), (3, Some(2)));
    assert_eq!(r.columns[0].dev_distinct, Some(2));

    // a sampled table: the volatile loaded_at makes every sampled row "changed"...
    let big_uid = "model.loupe_fixture.cmp_big".to_string();
    let r = core.compare_model(id, big_uid.clone()).await.unwrap().result;
    println!("cmp_big: {}", serde_json::to_string(&r).unwrap());
    assert_eq!(r.sample_pct, Some(10));
    assert_eq!((r.dev_rows, r.prod_rows), (10_200_000, Some(10_200_000)));
    let matched = r.matched.unwrap();
    assert!((900_000..1_140_000).contains(&matched), "{matched}");
    assert_eq!(r.changed, Some(matched));
    // ...until the user ignores it: only the ~10% sample of the 10,200 changed values is left
    core.set_diff_ignored(id, big_uid.clone(), vec!["loaded_at".into()]).await.unwrap();
    assert_eq!(node(&core.diff_results(id).await.unwrap(), &big_uid).ignored, ["loaded_at"]);
    let r = core.compare_model(id, big_uid.clone()).await.unwrap().result;
    println!("cmp_big ignoring loaded_at: {}", serde_json::to_string(&r).unwrap());
    assert_eq!(r.ignored, ["loaded_at"]);
    assert!(r.columns.iter().all(|c| c.name != "loaded_at"));
    let changed = r.changed.unwrap();
    assert!((700..1_400).contains(&changed), "{changed}");
    assert_eq!((r.added, r.removed), (Some(0), Some(0)));

    // an edit after the build blocks a new compare and marks the stored one stale
    tokio::time::sleep(Duration::from_millis(1100)).await;
    std::fs::write(&orders, format!("{}\n-- edited\n", std::fs::read_to_string(&orders).unwrap()))
        .unwrap();
    let d = core.diff_results(id).await.unwrap();
    let n = &node(&d, &uid);
    assert_eq!(n.blocked.as_deref(), Some("Edited since the last build"));
    assert_eq!(
        n.result.as_ref().unwrap().stale.as_deref(),
        Some("Edited since this compare")
    );
    let e = core.compare_model(id, uid.clone()).await.unwrap_err();
    assert!(e.starts_with("Edited since the last build."), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn existing_project_end_to_end() {
    let dir = std::env::var("LOUPE_TEST_PROJECT")
        .expect("set LOUPE_TEST_PROJECT to a DuckDB dbt project folder");
    let (core, sink) = core(Duration::from_secs(5), true);
    let added = core.add_folder(dir.clone()).await.unwrap();
    let id = match added.first() {
        Some(p) => p.id,
        None => core.list_projects().await.unwrap()[0].id,
    };
    let p = core.get_project(id).await.unwrap();
    println!(
        "project: {} dbt {:?} {} counts {:?}",
        p.project.name, p.project.dbt.version, p.project.dbt.flavour, p.counts
    );
    assert_eq!(p.project.dbt.flavour, "oss");
    assert_eq!(p.project.dbt.version.as_deref(), Some("2.0.15"));

    let tree = core.resource_tree(id).await.unwrap();
    assert!(!tree.is_empty());
    let model = tree
        .iter()
        .find(|t| t.resource_type == "model")
        .unwrap()
        .clone();
    let hits = core.search(id, model.name.clone()).await.unwrap();
    assert_eq!(hits[0].unique_id, model.unique_id);
    let node = core.get_node(id, model.unique_id.clone()).await.unwrap();
    println!(
        "node {}: {} columns, {} tests, parents {:?}",
        node.name,
        node.columns.len(),
        node.tests.len(),
        node.parents.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    let lin = core
        .get_lineage(id, model.unique_id.clone(), 2, 2)
        .await
        .unwrap();
    println!(
        "lineage: {} nodes, {} edges",
        lin.nodes.len(),
        lin.edges.len()
    );

    let run = core.run_command(id, "build".into()).await.unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(120)).await;
    let detail = core.get_run(run).await.unwrap();
    println!(
        "build: {} updates, status {}, counts {:?}, {} results, critical path {:?}",
        sink.for_run(run).len(),
        fin.summary.status,
        fin.summary.counts,
        detail.results.len(),
        detail.critical_path
    );
    assert!(!detail.results.is_empty());
    assert!(!detail.critical_path.is_empty());

    let rows = core.preview(id, model.unique_id.clone(), 10).await.unwrap();
    println!("preview {}: {:?} {:?}", model.name, rows.columns, rows.rows);
    assert!(!rows.columns.is_empty());

    let cl = core
        .column_lineage(id, model.unique_id.clone(), "id".into())
        .await
        .unwrap();
    println!(
        "column lineage: available={} reason={:?}",
        cl.available, cl.reason
    );
    assert!(!cl.available);
}

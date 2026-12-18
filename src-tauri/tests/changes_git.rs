//! The Changes page against real dbt-oss and real git (plan Task 13, changes spec §5.2).
//! Ignored by default; run with
//!   LOUPE_TEST_DBT=/path/to/.venv/bin/dbt cargo test --test changes_git -- --ignored
//! Each test copies tests/fixture_project into a temp git repo and links that dbt into its
//! .venv. Skipped when git is not installed.

// The fakes are `#!/bin/sh` scripts and the fixtures link dbt into a Unix `.venv/bin`.
#![cfg(unix)]

mod common;

use common::*;
use loupe_lib::types::*;
use std::collections::BTreeMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn dbt_bin() -> Option<PathBuf> {
    loupe_lib::util::find_executable("git")?;
    Some(PathBuf::from(
        std::env::var("LOUPE_TEST_DBT").expect("set LOUPE_TEST_DBT to a dbt-oss 2 binary"),
    ))
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if matches!(n.as_ref(), "target" | "logs" | ".venv") || n.ends_with(".duckdb") {
            continue;
        }
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(&name));
        } else {
            fs::copy(e.path(), to.join(&name)).unwrap();
        }
    }
}

/// The fixture in `dir`, with its dbt linked in, `profiles.yml` and `dbt_packages/` gitignored.
fn fixture_at(dir: &Path, dbt: &Path) {
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture_project"),
        dir,
    );
    let mut gi = fs::read_to_string(dir.join(".gitignore")).unwrap();
    gi.push_str("profiles.yml\ndbt_packages/\n");
    fs::write(dir.join(".gitignore"), gi).unwrap();
    fs::write(dir.join("pyproject.toml"), "").unwrap();
    fs::create_dir_all(dir.join(".venv/bin")).unwrap();
    std::os::unix::fs::symlink(dbt, dir.join(".venv/bin/dbt")).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        // no detached auto-maintenance: it would change .git while the trees are hashed
        .args(["-c", "commit.gpgsign=false", "-c", "maintenance.auto=false"])
        .args(["-c", "gc.auto=0"])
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

/// `common::core` with its cache dir canonicalized. dbt 2.0.18 links a local package with a
/// relative path computed from the canonical target, so under macOS's `/var -> /private/var`
/// temp dir the link in the base's `dbt_packages` points nowhere.
fn canonical_core() -> (Arc<loupe_lib::core::Core>, Arc<Collector>) {
    let sink = Arc::new(Collector::default());
    let cache = tempfile::tempdir().unwrap().keep().canonicalize().unwrap();
    let core = loupe_lib::core::Core::with_options(
        loupe_lib::store::Store::open_in_memory().unwrap(),
        sink.clone(),
        cache,
        Duration::from_secs(5),
        false,
    );
    (core, sink)
}

/// Every file, folder and link below `root` (`.git` included) with a hash of its bytes.
fn hash_tree(root: &Path) -> BTreeMap<String, u64> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, u64>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(root).unwrap().display().to_string();
            let ft = e.file_type().unwrap();
            let mut h = std::collections::hash_map::DefaultHasher::new();
            if ft.is_symlink() {
                fs::read_link(&p).unwrap().hash(&mut h);
            } else if ft.is_dir() {
                walk(root, &p, out);
            } else {
                fs::read(&p)
                    .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
                    .hash(&mut h);
            }
            out.insert(rel, h.finish());
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn assert_same_tree(before: &BTreeMap<String, u64>, after: &BTreeMap<String, u64>) {
    assert!(before.contains_key(".git/index"));
    assert!(before.keys().any(|k| k.ends_with("target/manifest.json")));
    let changed: Vec<&String> = before
        .keys()
        .chain(after.keys())
        .filter(|k| before.get(*k) != after.get(*k))
        .collect();
    assert!(changed.is_empty(), "computing changes touched {changed:?}");
}

async fn run_ok(core: &Arc<loupe_lib::core::Core>, sink: &Collector, id: ProjectId, cmd: &str) {
    let run = core.run_command(id, cmd.into()).await.unwrap();
    let fin = wait_finished(sink, run, Duration::from_secs(120)).await;
    let detail = core.get_run(run).await.unwrap();
    assert_eq!(fin.summary.status, "success", "{cmd}: {:?}", detail.log);
}

/// Waits for a final changes-updated state (ready or error) and returns it.
async fn changes_settled(sink: &Collector) -> ChangesState {
    let settled = || {
        sink.changes
            .lock()
            .unwrap()
            .last()
            .map(|u| u.state.clone())
            .filter(|s| matches!(s.state, ChangesPhase::Ready | ChangesPhase::Error))
    };
    assert!(
        wait_until(Duration::from_secs(120), || settled().is_some()).await,
        "change set never settled"
    );
    settled().unwrap()
}

fn roots(set: &ChangeSet) -> Vec<(String, ChangeKind)> {
    let mut r: Vec<_> = set
        .roots
        .iter()
        .map(|n| (n.name.clone(), n.change))
        .collect();
    r.sort_by(|a, b| a.0.cmp(&b.0));
    r
}

/// Project at the repo root, Uncommitted base: every change kind, a file dbt doesn't read, a
/// gitignored profiles.yml, nothing written into the project or .git, and Build changed with
/// defer on carries no `--defer`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn uncommitted_finds_every_change_kind_and_writes_nothing() {
    let Some(dbt) = dbt_bin() else { return };
    std::env::set_var("DBT_SEND_ANONYMOUS_USAGE_STATS", "false");
    let t = tempfile::tempdir().unwrap();
    let repo = t.path().join("fixture");
    fixture_at(&repo, &dbt);
    let staging = repo.join("models/staging");
    fs::write(staging.join("lonely.sql"), "select 'lonely' as what\n").unwrap();
    fs::write(
        staging.join("old_name.sql"),
        "select 2 as id, 'kept' as label\n",
    )
    .unwrap();
    fs::write(staging.join("to_disable.sql"), "select 3 as id\n").unwrap();
    fs::write(repo.join("README.md"), "# fixture\n").unwrap();

    let (core, sink) = core(Duration::from_secs(5), false);
    let id = core
        .add_folder(t.path().display().to_string())
        .await
        .unwrap()[0]
        .id;
    // dbt's first run in a project edits .gitignore; let that land in the commit
    run_ok(&core, &sink, id, "parse").await;
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);

    fs::write(
        staging.join("stg_orders.sql"),
        "select\n    id as order_id,\n    customer,\n    status,\n    1 as extra\nfrom {{ ref('raw_orders') }}\n",
    )
    .unwrap();
    fs::write(
        staging.join("brand_new.sql"),
        "select 42 as answer, 'new' as label, current_date as day\n",
    )
    .unwrap();
    fs::remove_file(staging.join("lonely.sql")).unwrap();
    git(
        &repo,
        &[
            "mv",
            "models/staging/old_name.sql",
            "models/staging/new_name.sql",
        ],
    );
    fs::write(
        staging.join("to_disable.sql"),
        "{{ config(enabled=false) }}\nselect 3 as id\n",
    )
    .unwrap();
    fs::write(
        repo.join("README.md"),
        "# fixture\n\nA comment for people.\n",
    )
    .unwrap();

    let prod = t.path().join("prod");
    fs::create_dir_all(&prod).unwrap();
    fs::copy(
        repo.join("target/manifest.json"),
        prod.join("manifest.json"),
    )
    .unwrap();
    core.set_defer(id, Some(prod.display().to_string()), true)
        .await
        .unwrap();

    let before = hash_tree(&repo);
    sink.changes.lock().unwrap().clear();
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
    assert_same_tree(&before, &hash_tree(&repo));

    let set = st.set.unwrap();
    assert_eq!(
        roots(&set),
        vec![
            ("brand_new".to_string(), ChangeKind::Added),
            ("lonely".to_string(), ChangeKind::Deleted),
            ("new_name".to_string(), ChangeKind::Renamed),
            ("stg_orders".to_string(), ChangeKind::Modified),
            ("to_disable".to_string(), ChangeKind::Disabled),
        ]
    );
    let renamed = set.roots.iter().find(|r| r.name == "new_name").unwrap();
    assert_eq!(
        renamed.renamed_from.as_deref(),
        Some("models/staging/old_name.sql")
    );
    let orders = set
        .impact
        .iter()
        .find(|n| n.name == "orders")
        .expect("orders is downstream of stg_orders");
    assert_eq!(orders.depth, 1);
    assert_eq!(orders.via, vec!["stg_orders"]);
    let unmapped: Vec<&str> = set.unmapped_files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(unmapped, vec!["README.md"]);
    assert!(set.base.label.starts_with("vs HEAD at "));
    // the base came from git archive, so the gitignored profiles.yml is not in it
    let bases = core.cache_dir().join("bases").join(id.to_string());
    let keys: Vec<PathBuf> = fs::read_dir(&bases)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(keys.len(), 1);
    assert!(keys[0].join("target/manifest.json").is_file());
    assert!(keys[0].join("src/dbt_project.yml").is_file());
    assert!(!keys[0].join("src/profiles.yml").exists());

    // A git base offers defer to the configured production manifest; with the page's
    // "with defer" toggle off, Build changed runs without it
    assert!(set.command.defer.is_some());
    assert!(!set.command.changed.contains("--defer"));
    let run = core
        .build_changes(id, BuildWhich::Changed, Some(false))
        .await
        .unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(120)).await;
    assert!(!fin.summary.deferred);
    assert!(fin.summary.command.starts_with("build -s "));
    assert!(
        !fin.summary.command.contains("--defer"),
        "{}",
        fin.summary.command
    );
}

/// Project in a repo subfolder, Branch base, with a package-lock difference between the base
/// and HEAD: paths are relative to the project, the base installs its own packages instead of
/// copying HEAD's, and nothing is written into the repo.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn branch_in_a_subfolder_with_a_package_lock_difference() {
    let Some(dbt) = dbt_bin() else { return };
    std::env::set_var("DBT_SEND_ANONYMOUS_USAGE_STATS", "false");
    let t = tempfile::tempdir().unwrap();
    let repo = t.path().join("repo");
    let project = repo.join("analytics");
    fixture_at(&project, &dbt);
    for (dir, name) in [("local_pkg", "helper"), ("local_pkg2", "helper2")] {
        fs::create_dir_all(project.join(dir).join("macros")).unwrap();
        fs::write(
            project.join(dir).join("dbt_project.yml"),
            format!("name: {name}\nversion: \"1.0\"\n"),
        )
        .unwrap();
        fs::write(
            project.join(dir).join("macros/one.sql"),
            format!("{{% macro {name}_one() %}}1{{% endmacro %}}\n"),
        )
        .unwrap();
    }
    fs::write(
        project.join("packages.yml"),
        "packages:\n  - local: local_pkg\n",
    )
    .unwrap();
    fs::write(repo.join("README.md"), "# repo\n").unwrap();

    let (core, sink) = canonical_core();
    let id = core.add_folder(repo.display().to_string()).await.unwrap()[0].id;
    run_ok(&core, &sink, id, "deps").await;
    run_ok(&core, &sink, id, "parse").await;
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);

    git(&repo, &["checkout", "-q", "-b", "feature"]);
    fs::write(
        project.join("models/staging/stg_payments.sql"),
        "select\n    id as payment_id,\n    order_id,\n    amount,\n    amount * 2 as doubled\nfrom {{ source('raw', 'raw_payments') }}\n",
    )
    .unwrap();
    fs::write(
        project.join("packages.yml"),
        "packages:\n  - local: local_pkg\n  - local: local_pkg2\n",
    )
    .unwrap();
    let lock_before = fs::read_to_string(project.join("package-lock.yml")).unwrap();
    run_ok(&core, &sink, id, "deps").await;
    assert_ne!(
        fs::read_to_string(project.join("package-lock.yml")).unwrap(),
        lock_before,
        "the lock changed"
    );
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "feature"]);

    let before = hash_tree(&repo);
    sink.changes.lock().unwrap().clear();
    core.set_change_base(id, ChangeBaseKind::Branch)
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
    assert_same_tree(&before, &hash_tree(&repo));

    let set = st.set.unwrap();
    assert_eq!(
        roots(&set),
        vec![("stg_payments".to_string(), ChangeKind::Modified)]
    );
    assert!(set.impact.iter().any(|n| n.name == "orders"));
    assert_eq!(set.base.default_branch.as_deref(), Some("main"));
    assert_eq!(set.base.commits_ahead, Some(1));
    let files: Vec<&str> = set.files.iter().map(|f| f.path.as_str()).collect();
    assert!(
        files.contains(&"models/staging/stg_payments.sql"),
        "{files:?}"
    );
    assert!(files.contains(&"package-lock.yml"), "{files:?}");
    assert!(
        !files.iter().any(|f| f.starts_with("analytics/")),
        "{files:?}"
    );
    let unmapped: Vec<&str> = set.unmapped_files.iter().map(|f| f.path.as_str()).collect();
    assert!(!unmapped.contains(&"models/staging/stg_payments.sql"));

    // the locks differ, so the base installed its own packages rather than copying HEAD's
    let bases = core.cache_dir().join("bases").join(id.to_string());
    let keys: Vec<PathBuf> = fs::read_dir(&bases)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(keys.len(), 1);
    let key = &keys[0];
    assert!(key.join("src/analytics/dbt_project.yml").is_file());
    assert!(!key.join("src/analytics/profiles.yml").exists());
    assert!(key.join("dbt_packages/helper").exists());
    assert!(!key.join("dbt_packages/helper2").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn outstanding_build_verifies_only_the_current_definition() {
    let Some(dbt) = dbt_bin() else { return };
    let t = tempfile::tempdir().unwrap();
    let repo = t.path().join("fixture");
    fixture_at(&repo, &dbt);
    fs::create_dir_all(repo.join("macros")).unwrap();
    fs::write(
        repo.join("macros/label.sql"),
        "{% macro label(x) %}{{ dbt.cast(x, dbt.type_string()) }}{% endmacro %}",
    )
    .unwrap();
    let (core, sink) = canonical_core();
    let id = core
        .add_folder(t.path().display().to_string())
        .await
        .unwrap()[0]
        .id;
    run_ok(&core, &sink, id, "parse").await;
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    let path = repo.join("models/staging/stg_payments.sql");
    let sql = fs::read_to_string(&path)
        .unwrap()
        .replace("id as payment_id", "{{ label('id') }} as payment_id");
    fs::write(&path, format!("{sql} where amount > 0\n")).unwrap();
    core.set_change_base(id, ChangeBaseKind::Uncommitted)
        .await
        .unwrap();
    let initial = changes_settled(&sink).await.set.unwrap();
    assert_eq!(
        initial.plan.command.as_deref(),
        Some("build -s stg_payments")
    );
    let run = core
        .build_changes(id, BuildWhich::Outstanding, Some(false))
        .await
        .unwrap();
    let fin = wait_finished(&sink, run, Duration::from_secs(120)).await;
    assert_eq!(fin.summary.status, "success");
    for expected in ["verified", "stale"] {
        if expected == "stale" {
            fs::write(&path, format!("{sql} where amount > 1\n")).unwrap();
        }
        // No watcher or manual parse: compare edits made with the app closed.
        let builds = core.build_status(id, None).await.unwrap();
        let (uid, status) = builds
            .iter()
            .find(|(uid, _)| uid.ends_with(".stg_payments"))
            .unwrap();
        assert_eq!(
            status.state,
            if expected == "verified" {
                "current"
            } else {
                "modified"
            }
        );
        let compare = core.build_status(id, Some(uid.clone())).await.unwrap();
        assert!(compare[uid].before.as_ref().unwrap().contains("amount > 0"));
        sink.changes.lock().unwrap().clear();
        core.get_changes(id, true).await.unwrap();
        let set = changes_settled(&sink).await.set.unwrap();
        assert_eq!(set.plan.checks[0].state, expected, "{:?}", set.plan);
        assert_eq!(set.plan.command.is_none(), expected == "verified");
        if expected == "stale" {
            assert_eq!(set.plan.checks[0].causes, vec![uid.clone()]);
            let diff = core.build_diff(id, run, uid.clone()).await.unwrap();
            assert!(diff[0].before.contains("amount > 0"));
            assert!(diff[0].after.contains("amount > 1"));
        }
    }
    // Even after the full snapshot has been pruned, the comparison survives.
    let runs = core
        .cache_dir()
        .join("projects")
        .join(id.to_string())
        .join("runs");
    fs::remove_dir_all(runs.join(run.to_string())).unwrap();
    let statuses = core.build_status(id, None).await.unwrap();
    assert!(statuses
        .values()
        .any(|b| b.run_id == Some(run) && b.state == "modified"));
}

#[tokio::test]
#[ignore = "requires LOUPE_TEST_DBT"]
async fn yaml_only_test_edit_maps_to_its_owner() {
    let Some(dbt) = dbt_bin() else { return };
    let t = tempfile::tempdir().unwrap();
    let repo = t.path().join("fixture");
    fixture_at(&repo, &dbt);
    let (core, sink) = canonical_core();
    let id = core
        .add_folder(t.path().display().to_string())
        .await
        .unwrap()[0]
        .id;
    run_ok(&core, &sink, id, "parse").await;
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    let path = repo.join("models/staging/schema.yml");
    let yaml = fs::read_to_string(&path)
        .unwrap()
        .replace("[unique]", "[unique, not_null]");
    fs::write(path, yaml).unwrap();
    core.set_change_base(id, ChangeBaseKind::Uncommitted)
        .await
        .unwrap();
    let set = changes_settled(&sink).await.set.unwrap();
    assert_eq!(roots(&set).len(), 1, "{:?}", roots(&set));
    assert_eq!(set.roots[0].name, "stg_payments");
    assert_eq!(set.roots[0].yaml_paths, ["models/staging/schema.yml"]);
    assert_eq!(set.plan.command.as_deref(), Some("build -s stg_payments"));
}

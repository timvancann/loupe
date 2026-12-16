//! Artifact locations' async glue (plan Task 8, locations spec). The scan lives in
//! `crate::locations`; this file wires it to the store and the project-open hook.

use super::{blocking, Core, ProjectRt, R};
use crate::health::freshness;
use crate::index::graph::critical_path;
use crate::locations::scan::{self, FileData, FileRef};
use crate::locations::target;
use crate::store;
use crate::types::*;
use crate::util::now;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

fn valid_name(name: &str) -> bool {
    (1..=24).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Core {
    /// The project's locations, with `exists` checked on disk. Plan Task 8.
    pub async fn list_locations(self: &Arc<Self>, id: ProjectId) -> R<Vec<ArtifactLocation>> {
        let rows = self
            .store
            .call(move |c| store::list_locations(c, id))
            .await?;
        blocking(move || {
            rows.into_iter()
                .map(|r| ArtifactLocation {
                    exists: PathBuf::from(&r.path).is_dir(),
                    last_scan: r
                        .last_scan_json
                        .as_deref()
                        .and_then(|j| serde_json::from_str(j).ok()),
                    name: r.name,
                    path: r.path,
                    last_scan_at: r.last_scan_at,
                    last_success_at: r.last_success_at,
                })
                .collect()
        })
        .await
    }

    /// Validates the name (`^[a-z0-9-]{1,24}$`, unique per project) and that the folder exists,
    /// stores it and returns the updated list. Plan Task 8.
    pub async fn add_location(
        self: &Arc<Self>,
        id: ProjectId,
        name: String,
        path: String,
    ) -> R<Vec<ArtifactLocation>> {
        self.rt(id).await?;
        let name = name.trim().to_string();
        if !valid_name(&name) {
            return Err(
                "A location name is 1 to 24 characters: lower-case letters, digits and dashes."
                    .into(),
            );
        }
        if name == store::LOCAL {
            return Err("\"local\" is taken by loupe's own runs. Pick another name.".into());
        }
        let path = path.trim().to_string();
        let p = PathBuf::from(&path);
        if !blocking(move || p.is_dir()).await? {
            return Err(format!("There is no folder at {path}."));
        }
        let n = name.clone();
        let added = self
            .store
            .call(move |c| store::add_location(c, id, &n, &path))
            .await?;
        if !added {
            return Err(format!("This project already has a location named {name}."));
        }
        self.list_locations(id).await
    }

    /// Removes a location (its imported runs stay) and returns the updated list. Plan Task 8.
    pub async fn remove_location(
        self: &Arc<Self>,
        id: ProjectId,
        name: String,
    ) -> R<Vec<ArtifactLocation>> {
        self.store
            .call(move |c| store::remove_location(c, id, &name))
            .await?;
        self.list_locations(id).await
    }

    /// Scans every location in turn (per-project scan mutex) and returns the summed report.
    /// Also called in a spawned task on the first `index()` load. Plan Task 8, ruling 11.
    pub async fn sync_locations(self: &Arc<Self>, id: ProjectId) -> R<ScanReport> {
        let rt = self.rt(id).await?;
        let _g = rt.scan_lock.lock().await;
        let rows = self
            .store
            .call(move |c| store::list_locations(c, id))
            .await?;
        let mut total = ScanReport::default();
        for loc in rows {
            let root = PathBuf::from(&loc.path);
            let r = root.clone();
            let report = if blocking(move || std::fs::read_dir(r).is_ok()).await? {
                let mut report = self.scan_location(&rt, &loc.name, root.clone()).await?;
                // Import runs first so a folder's log finds the run it belongs to.
                let t = self.scan_targets(&rt, &loc.name, root).await?;
                report.skipped_files += t.skipped_files;
                report.first_error = report.first_error.or(t.first_error);
                report
            } else {
                ScanReport {
                    first_error: Some(format!("{} unavailable. Check the folder or mount and sync again.", loc.name)),
                    ..ScanReport::default()
                }
            };
            let complete = report.first_error.is_none() && report.skipped_files == 0;
            total.imported += report.imported;
            total.skipped_files += report.skipped_files;
            if total.first_error.is_none() {
                total.first_error = report.first_error.clone();
            }
            let (name, at, json) = (
                loc.name.clone(),
                now(),
                serde_json::to_string(&report).unwrap_or_default(),
            );
            self.store
                .call(move |c| store::set_location_scan(c, id, &name, &at, &json, complete))
                .await?;
        }
        Ok(total)
    }

    async fn scan_location(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        source: &str,
        root: PathBuf,
    ) -> R<ScanReport> {
        let id = rt.id;
        let files = blocking(move || scan::find_files(&root)).await?;
        // A path may be visible through more than one configured source.
        let file_key = {
            let name = source.to_string();
            move |f: &FileRef| format!("parquet:{name}:{}", f.path.display())
        };
        let lookup = file_key.clone();
        let new: Vec<FileRef> = self
            .store
            .call(move |c| {
                let mut out = Vec::new();
                for f in files {
                    let p = lookup(&f);
                    if !store::seen_file(c, id, &p, f.size, f.mtime)? {
                        out.push(f);
                    }
                }
                Ok(out)
            })
            .await?;
        let mut report = ScanReport::default();
        if new.is_empty() {
            return Ok(report);
        }
        let read = blocking(move || {
            new.into_iter()
                .map(|f| {
                    let d = scan::read_file(&f);
                    (f, d)
                })
                .collect::<Vec<_>>()
        })
        .await?;
        let mut good: Vec<(FileRef, FileData)> = Vec::new();
        for (f, d) in read {
            match d {
                Ok(d) => good.push((f, d)),
                Err(e) => {
                    report.skipped_files += 1;
                    if report.first_error.is_none() {
                        report.first_error = Some(e);
                    }
                }
            }
        }
        // Which invocations this location already imported.
        let ids: Vec<String> = good
            .iter()
            .flat_map(|(_, d)| match d {
                FileData::Invocations(v) => v.iter().map(|i| i.invocation_id.clone()).collect(),
                FileData::Results(v) => v
                    .iter()
                    .map(|r| r.invocation_id.clone())
                    .collect::<Vec<_>>(),
            })
            .collect();
        let src = source.to_string();
        let stored: std::collections::HashSet<String> = self
            .store
            .call(move |c| {
                let mut s = std::collections::HashSet::new();
                for i in ids {
                    if !s.contains(&i) && store::has_external_run(c, id, &src, &i)? {
                        s.insert(i);
                    }
                }
                Ok(s)
            })
            .await?;
        let plan = scan::plan(good, |i| stored.contains(i));

        let index = rt.current_index();
        for (inv, rows) in plan.runs {
            let results = scan::node_results(&rows, |u| {
                index
                    .as_ref()
                    .and_then(|ix| ix.get(u))
                    .map(|n| (n.name.clone(), n.resource_type.clone()))
            });
            let critical = index
                .as_ref()
                .map(|ix| critical_path(&results, |u| ix.parent_ids(u)))
                .unwrap_or_default();
            let mut counts = BTreeMap::new();
            for r in &results {
                *counts.entry(r.status.clone()).or_insert(0u32) += 1;
            }
            let status = scan::run_status(&inv, &results);
            let command = scan::display_command(&inv);
            let started = scan::started_at(&inv);
            let src = source.to_string();
            let inserted = self
                .store
                .call(move |c| {
                    store::insert_external_run(
                        c,
                        &store::ExternalRun {
                            project_id: id,
                            source: &src,
                            external_id: &inv.invocation_id,
                            invocation_failed: !inv.status.eq_ignore_ascii_case("success"),
                            command: &command,
                            target: inv.target_name.as_deref(),
                            status: &status,
                            started_at: started.as_deref(),
                            finished_at: inv.ingested_at.as_deref(),
                            counts: &counts,
                            total: Some(results.len() as u32),
                            git_commit: inv.git_sha.as_deref(),
                            git_branch: inv.git_branch.as_deref(),
                            critical_path: &critical,
                        },
                        &results,
                    )
                })
                .await?;
            if inserted {
                report.imported += 1;
            }
        }
        for (external, rows) in plan.updates {
            let index = index.clone();
            let src = source.to_string();
            let results = scan::node_results(&rows, |u| {
                index
                    .as_ref()?
                    .get(u)
                    .map(|n| (n.name.clone(), n.resource_type.clone()))
            });
            self.store
                .call(move |c| {
                    store::merge_external_results(c, id, &src, &external, results, |all| {
                        index
                            .as_ref()
                            .map(|ix| critical_path(all, |u| ix.parent_ids(u)))
                            .unwrap_or_default()
                    })
                })
                .await?;
        }
        let done = plan.done;
        self.store
            .call(move |c| {
                for f in done {
                    store::mark_file(c, id, &file_key(&f), f.size, f.mtime)?;
                }
                Ok(())
            })
            .await?;
        Ok(report)
    }
}

impl Core {
    /// Production target folders (ruling 14): `sources.json` becomes freshness history with the
    /// location as source; a folder whose invocation has a run gives that run its `dbt.log` and
    /// its query ids, rows and bytes. A file is remembered as read once used, so a build folder
    /// whose run isn't imported yet is looked at again on the next scan.
    async fn scan_targets(
        self: &Arc<Self>,
        rt: &Arc<ProjectRt>,
        source: &str,
        root: PathBuf,
    ) -> R<ScanReport> {
        let id = rt.id;
        let found = blocking(move || target::find_target_dirs(&root)).await?;
        let dirs = found.dirs;
        let seen: HashSet<PathBuf> = {
            let files: Vec<target::TargetFile> =
                dirs.iter().flat_map(|d| d.files().cloned()).collect();
            self.store
                .call(move |c| {
                    let mut s = HashSet::new();
                    for f in files {
                        if store::seen_file(c, id, &f.path.display().to_string(), f.size, f.mtime)?
                        {
                            s.insert(f.path);
                        }
                    }
                    Ok(s)
                })
                .await?
        };
        let unseen = |f: &target::TargetFile| !seen.contains(&f.path);
        let mut report = ScanReport::default();
        let fail = |report: &mut ScanReport, e: String| {
            report.skipped_files += 1;
            if report.first_error.is_none() {
                report.first_error = Some(e);
            }
        };
        // unreadable folders show on the location's sync status
        for e in found.unreadable {
            fail(&mut report, format!("Could not read {e}"));
        }
        for d in &dirs {
            let mut done: Vec<target::TargetFile> = Vec::new();
            if let Some(f) = d.sources.as_ref().filter(|f| unseen(f)) {
                let p = f.path.clone();
                let read = blocking(move || {
                    let b = std::fs::read(&p)
                        .map_err(|e| format!("Could not read {}: {e}", p.display()))?;
                    target::freshness_rows(&b, &freshness::SourcesManifest::default())
                })
                .await?;
                match read {
                    // marked read only once stored, so a failed store is retried next sync
                    Ok((at, _, rows)) => {
                        match self.keep_freshness(id, source.to_string(), at, rows).await {
                            Ok(()) => done.push(f.clone()),
                            Err(e) => {
                                eprintln!("loupe: could not keep {}: {e}", f.path.display());
                                fail(&mut report, e);
                            }
                        }
                    }
                    Err(e) => fail(&mut report, e),
                }
            }
            let run_files = [&d.run_results, &d.log, &d.query_log];
            if run_files.iter().any(|f| f.as_ref().is_some_and(unseen)) {
                match &d.run_results {
                    // no run_results.json (freshness, compile): no run will ever match
                    None => done.extend(run_files.iter().filter_map(|f| (*f).clone())),
                    Some(rr) => {
                        let rp = rr.path.clone();
                        let parsed = blocking(move || {
                            let b = std::fs::read(&rp)
                                .map_err(|e| format!("Could not read {}: {e}", rp.display()))?;
                            target::run_results(&b)
                        })
                        .await?;
                        match parsed {
                            Err(e) => fail(&mut report, e),
                            Ok((None, _)) => fail(
                                &mut report,
                                format!("{} has no invocation_id.", rr.path.display()),
                            ),
                            Ok((Some(inv), costs)) => {
                                if let Some(failed) =
                                    self.attach_target(id, source, d, &inv, costs).await?
                                {
                                    // a file that could not be read stays unread: next sync retries
                                    done.extend(
                                        run_files
                                            .iter()
                                            .filter_map(|f| (*f).clone())
                                            .filter(|f| !failed.iter().any(|(p, _)| *p == f.path)),
                                    );
                                    for (_, e) in failed {
                                        fail(&mut report, e);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !done.is_empty() {
                self.store
                    .call(move |c| {
                        for f in done {
                            store::mark_file(
                                c,
                                id,
                                &f.path.display().to_string(),
                                f.size,
                                f.mtime,
                            )?;
                        }
                        Ok(())
                    })
                    .await?;
            }
        }
        Ok(report)
    }

    /// Gives the run of `inv` the folder's log (unless it has one) and costs. None when no run
    /// of this project has that invocation yet; else the files that could not be read, with
    /// why (they are logged and left unread so the next sync retries them).
    async fn attach_target(
        self: &Arc<Self>,
        id: ProjectId,
        source: &str,
        d: &target::TargetDir,
        inv: &str,
        costs: BTreeMap<String, NodeCost>,
    ) -> R<Option<Vec<(PathBuf, String)>>> {
        let (i, s) = (inv.to_string(), source.to_string());
        let run = self
            .store
            .call(move |c| store::run_for_invocation(c, id, &i, &s))
            .await?;
        let Some(run_id) = run else {
            return Ok(None);
        };
        let (log, qlog) = (
            d.log.as_ref().map(|f| f.path.clone()),
            d.query_log.as_ref().map(|f| f.path.clone()),
        );
        let (lines, costs, failed) = blocking(move || {
            let mut failed = Vec::new();
            let mut note = |p: &PathBuf, e: std::io::Error| {
                let msg = format!("Could not read {}: {e}", p.display());
                eprintln!("loupe: {msg}");
                failed.push((p.clone(), msg));
            };
            let lines = match log {
                Some(p) => match std::fs::File::open(&p)
                    .and_then(|f| crate::dbt::log::read_log(f, store::LOG_CAP))
                {
                    Ok((_, lines)) => lines,
                    Err(e) => {
                        note(&p, e);
                        Vec::new()
                    }
                },
                None => Vec::new(),
            };
            let ids = match qlog {
                Some(p) => match target::read_lossy(&p) {
                    Ok(t) => target::query_ids(&t),
                    Err(e) => {
                        note(&p, e);
                        BTreeMap::new()
                    }
                },
                None => BTreeMap::new(),
            };
            (lines, target::merge_costs(costs, ids), failed)
        })
        .await?;
        self.store
            .call(move |c| {
                if !lines.is_empty() && !store::has_log_lines(c, run_id)? {
                    store::insert_log_lines(c, run_id, id, &lines)?;
                }
                store::set_node_costs(c, run_id, &costs)
            })
            .await?;
        Ok(Some(failed))
    }
}

#[cfg(test)]
mod tests {
    use super::valid_name;
    use crate::core::{Core, EventSink};
    use crate::locations::scan::fixture::{invocations, results, Inv};
    use crate::store::Store;
    use crate::types::*;
    use std::sync::Arc;
    use std::time::Duration;

    struct Null;
    impl EventSink for Null {
        fn run_update(&self, _: &RunUpdate) {}
        fn index_updated(&self, _: &IndexUpdated) {}
        fn changes_updated(&self, _: &ChangesUpdated) {}
    }

    const T: &str = r#"[{"name":"execute","started_at":"2026-12-11T06:33:30.754Z","completed_at":"2026-12-11T06:33:30.768Z"}]"#;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn scan_imports_once_and_holds_results_back() {
        let t = tempfile::tempdir().unwrap();
        let proj = t.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("dbt_project.yml"), "name: p\nprofile: p\n").unwrap();
        let loc = t.path().join("meta");
        let db = t.path().join("history.sqlite");
        // two pods; pod-b's results arrive before its invocation file
        invocations(
            &loc.join("pod-a/run/invocations/v1_0.parquet"),
            &[
                Inv {
                    id: "a1",
                    command: "build",
                    ingested_us: 1_765_434_810_000_000,
                    elapsed: 2.0,
                },
                Inv {
                    id: "a2",
                    command: "parse",
                    ingested_us: 1_765_434_820_000_000,
                    elapsed: 1.0,
                },
            ],
        );
        results(
            &loc.join("pod-a/run/results/v1_0.parquet"),
            &[
                ("a1", "model.p.x", "success", T),
                ("a1", "test.p.t.1", "fail", T),
            ],
        );
        results(
            &loc.join("deep/pod-b/run/results/v1_0.parquet"),
            &[("b1", "model.p.y", "success", T)],
        );
        std::fs::create_dir_all(loc.join("pod-c/run/results")).unwrap();
        std::fs::write(loc.join("pod-c/run/results/bad.parquet"), b"not parquet").unwrap();

        let reopen = || {
            Core::with_options(
                Store::open(&db).unwrap(),
                Arc::new(Null),
                t.path().join("cache"),
                Duration::from_secs(1),
                false,
            )
        };
        let core = reopen();
        let added = core.add_folder(proj.display().to_string()).await.unwrap();
        let id = added[0].id;
        assert!(core
            .add_location(id, "Prod".into(), loc.display().to_string())
            .await
            .is_err());
        assert!(core
            .add_location(
                id,
                "prod".into(),
                t.path().join("nope").display().to_string()
            )
            .await
            .is_err());
        let list = core
            .add_location(id, "prod".into(), loc.display().to_string())
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].exists);
        assert!(core
            .add_location(id, "prod".into(), loc.display().to_string())
            .await
            .is_err());

        let r = core.sync_locations(id).await.unwrap();
        assert_eq!(
            r.imported, 1,
            "a1 only: parse skipped, b1 has no invocation yet"
        );
        assert_eq!(r.skipped_files, 1);
        assert!(r.first_error.is_some());
        let runs = core.list_runs(id).await.unwrap();
        assert_eq!(runs.len(), 1);
        let a1 = &runs[0];
        assert_eq!(a1.source, "prod");
        let local = core.get_insights(id, Some("local".into())).await.unwrap();
        assert_eq!(local.source, "local");
        assert!(local.nodes.is_empty());
        assert_eq!(a1.command, "build --select tag:x");
        assert_eq!(a1.status, "error", "a test failed");
        assert_eq!(a1.git_branch.as_deref(), Some("main"));
        assert_eq!(a1.git_sha.as_deref(), Some("abc123"));
        assert_eq!(a1.counts["fail"], 1);
        let history = core.node_history(id, "model.p.x".into()).await.unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].source, "prod");
        assert_eq!(history[0].execution_time, Some(0.5));
        let detail = core.get_run(a1.id).await.unwrap();
        assert_eq!(detail.results.len(), 2);
        assert!(detail.log.is_empty());
        // imported runs never set local statuses or the run pill
        let scanned = core.list_locations(id).await.unwrap()[0].last_scan_at.clone();
        let p = core.get_project(id).await.unwrap();
        assert!(p.project.latest_run.is_none());
        // get_project's first index load starts its own scan: let it finish, or it may import
        // pod-b's invocation below before the sync this test asserts on
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while core.list_locations(id).await.unwrap()[0].last_scan_at == scanned {
            assert!(std::time::Instant::now() < deadline, "project-open scan never ran");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // pod-b's invocation arrives: imported on the next scan
        invocations(
            &loc.join("deep/pod-b/run/invocations/v1_0.parquet"),
            &[Inv {
                id: "b1",
                command: "run",
                ingested_us: 1_765_434_900_000_000,
                elapsed: 1.0,
            }],
        );
        let r = core.sync_locations(id).await.unwrap();
        assert_eq!(r.imported, 1);
        let r = core.sync_locations(id).await.unwrap();
        assert_eq!(r.imported, 0, "nothing new");
        assert_eq!(
            r.skipped_files, 1,
            "the corrupt file is never marked as seen"
        );
        assert_eq!(core.list_runs(id).await.unwrap().len(), 2);
        let list = core.list_locations(id).await.unwrap();
        assert!(list[0].last_scan_at.is_some());
        assert_eq!(list[0].last_scan.as_ref().unwrap().imported, 0);

        drop(core);
        let core = reopen();
        results(
            &loc.join("deep/pod-b/run/results/late.parquet"),
            &[
                ("b1", "model.p.y", "success", T),
                ("b1", "model.p.z", "error", T),
                ("b1", "model.p.z", "error", T),
            ],
        );
        for _ in 0..2 {
            let report = core.sync_locations(id).await.unwrap();
            assert_eq!(report.imported, 0);
            assert_eq!(report.skipped_files, 1);
            let history = core.node_history(id, "model.p.z".into()).await.unwrap();
            assert_eq!(history.len(), 1);
            let runs = core.list_runs(id).await.unwrap();
            let b = runs.iter().find(|r| r.id != a1.id).unwrap();
            assert_eq!(b.total, Some(2));
            assert_eq!(b.status, "error");
            assert_eq!(b.counts["error"], 1);
        }
        let list = core.remove_location(id, "prod".into()).await.unwrap();
        assert!(list.is_empty());
        assert_eq!(core.list_runs(id).await.unwrap().len(), 2, "runs stay");
        core.add_location(id, "ci".into(), loc.display().to_string())
            .await
            .unwrap();
        assert_eq!(core.sync_locations(id).await.unwrap().imported, 2);
        let history = core.node_history(id, "model.p.z".into()).await.unwrap();
        assert_eq!(history.len(), 2);
        assert_ne!(history[0].source, history[1].source);
    }

    fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
        for e in walkdir::WalkDir::new(from).into_iter().flatten() {
            let dest = to.join(e.path().strip_prefix(from).unwrap());
            if e.file_type().is_dir() {
                std::fs::create_dir_all(&dest).unwrap();
            } else {
                std::fs::copy(e.path(), &dest).unwrap();
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_missing_mount_keeps_its_last_success_until_reconnected() {
        let t = tempfile::tempdir().unwrap();
        let proj = t.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("dbt_project.yml"), "name: p\nprofile: p\n").unwrap();
        let core = Core::with_options(
            Store::open_in_memory().unwrap(),
            Arc::new(Null),
            t.path().join("cache"),
            Duration::from_secs(1),
            false,
        );
        let id = core.add_folder(proj.display().to_string()).await.unwrap()[0].id;
        for name in ["prod", "ci"] {
            let mount = t.path().join(name);
            std::fs::create_dir(&mount).unwrap();
            core.add_location(id, name.into(), mount.display().to_string())
                .await
                .unwrap();
        }
        let prod = t.path().join("prod");
        let parked = t.path().join("offline");
        core.sync_locations(id).await.unwrap();
        let locations = core.list_locations(id).await.unwrap();
        let last = &locations.iter().find(|l| l.name == "prod").unwrap().last_success_at;
        assert!(last.is_some());

        std::fs::rename(&prod, &parked).unwrap();
        let report = core.sync_locations(id).await.unwrap();
        assert!(report.first_error.unwrap().contains("prod"));
        for location in core.list_locations(id).await.unwrap() {
            let failed = location.name == "prod";
            assert_eq!(location.exists, !failed);
            assert_eq!(location.last_scan.unwrap().first_error.is_some(), failed);
            if failed {
                assert_eq!(&location.last_success_at, last);
            }
        }

        std::fs::rename(parked, prod).unwrap();
        assert!(core.sync_locations(id).await.unwrap().first_error.is_none());
        for location in core.list_locations(id).await.unwrap() {
            assert!(location.exists);
            assert_eq!(location.last_success_at, location.last_scan_at);
        }
    }

    /// Two dagster-dbt build folders and a freshness folder, written by dbt-fusion against the
    /// DuckDB fixture project (`tests/fixtures/target_folders`).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn target_folders_give_logs_costs_and_freshness() {
        use crate::locations::target::tests::{fixture_root, BUILD_B};
        let t = tempfile::tempdir().unwrap();
        let proj = t.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("dbt_project.yml"), "name: p\nprofile: p\n").unwrap();
        let loc = t.path().join("dagster");
        // the build-b folder arrives later, without its parquet run first
        copy_dir(&fixture_root(), &loc);
        let b_meta = loc.join(BUILD_B).join("metadata");
        let parked = t.path().join("parked-meta");
        std::fs::rename(&b_meta, &parked).unwrap();

        let core = Core::with_options(
            Store::open_in_memory().unwrap(),
            Arc::new(Null),
            t.path().join("cache"),
            Duration::from_secs(1),
            false,
        );
        let id = core.add_folder(proj.display().to_string()).await.unwrap()[0].id;
        core.add_location(id, "prod".into(), loc.display().to_string())
            .await
            .unwrap();
        let r = core.sync_locations(id).await.unwrap();
        assert_eq!(r.imported, 1, "build-a from its parquet metadata");
        assert_eq!(r.first_error, None);
        let runs = core.list_runs(id).await.unwrap();
        let a = core.get_run(runs[0].id).await.unwrap();
        assert!(!a.log_lines.is_empty(), "build-a's dbt.log is its log");
        assert!(a
            .log_lines
            .iter()
            .any(|l| l.code.as_deref() == Some("Q007") && l.level == "warn"));
        assert_eq!(
            a.costs["seed.loupe_fixture.raw_orders"].rows_affected,
            Some(3),
            "rows from run_results.json"
        );

        // prod freshness from sources.json, though no run matches it
        let h = core.get_freshness_history(id).await.unwrap();
        assert_eq!(h.sources, vec!["prod"]);
        assert_eq!(h.default_source.as_deref(), Some("prod"));
        assert_eq!(
            h.tables[0].unique_id,
            "source.loupe_fixture.raw.raw_payments"
        );
        assert_eq!(h.tables[0].points[0].status, "warn");

        // build-b's run arrives: its log and the database error attach on the next scan
        std::fs::rename(&parked, &b_meta).unwrap();
        let r = core.sync_locations(id).await.unwrap();
        assert_eq!(r.imported, 1);
        let runs = core.list_runs(id).await.unwrap();
        let b = runs
            .iter()
            .find(|x| x.first_failure.is_some())
            .expect("build-b failed");
        let b = core.get_run(b.id).await.unwrap();
        let history = core
            .node_history(id, "seed.loupe_fixture.raw_orders".into())
            .await
            .unwrap();
        assert_eq!(history.len(), 2);
        assert!(history.iter().all(|h| h.source == "prod" && h.execution_time.is_some()));
        let err = b
            .log_lines
            .iter()
            .find(|l| l.code.as_deref() == Some("1308"))
            .unwrap();
        assert_eq!(err.unique_id.as_deref(), Some("model.loupe_fixture.broken"));
        // Diagnostics reads these lines (its window is the last 14 days, so ask from before the
        // fixtures were written)
        let lines = core
            .store
            .call(move |c| crate::store::diag_lines(c, id, "2026-12-01T00:00:00Z"))
            .await
            .unwrap();
        let groups = crate::insights::diagnostics(&lines, |u| u.to_string());
        assert_eq!(groups[0].code, "1308");
        assert_eq!(groups[0].sources, vec!["prod"]);
        assert!(groups.iter().any(|g| g.code == "1097" && g.level == "warn"));

        // nothing new: no file is read twice, nothing doubles
        let r = core.sync_locations(id).await.unwrap();
        assert_eq!((r.imported, r.skipped_files), (0, 0));
        let again = core.get_run(a.summary.id).await.unwrap();
        assert_eq!(again.log_lines.len(), a.log_lines.len());
        let h = core.get_freshness_history(id).await.unwrap();
        assert_eq!(h.tables[0].points.len(), 1);
    }

    #[test]
    fn location_names() {
        for ok in ["prod", "ci-2", "a", "abcdefghijklmnopqrstuvwx"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in [
            "",
            "Prod",
            "pr od",
            "prod_1",
            "abcdefghijklmnopqrstuvwxy",
            "é",
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}

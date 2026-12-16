//! Per-run state copies (ruling 5): after a local run finishes, its `manifest.json` and
//! `run_results.json` are copied below the app cache, so "Rebuild failed and downstream" can pass
//! `--state <copy>` even after later runs overwrote the project's target folder. Only the newest
//! [`KEEP`] runs per project keep a copy.

use crate::types::{ProjectId, RunId};
use std::io;
use std::path::{Path, PathBuf};

pub const KEEP: usize = 20;
const FILES: [&str; 2] = ["manifest.json", "run_results.json"];

pub fn runs_dir(cache: &Path, project: ProjectId) -> PathBuf {
    cache
        .join("projects")
        .join(project.to_string())
        .join("runs")
}

pub fn state_dir(cache: &Path, project: ProjectId, run: RunId) -> PathBuf {
    runs_dir(cache, project).join(run.to_string()).join("state")
}

/// The run's copy, when it has both files.
pub fn existing(cache: &Path, project: ProjectId, run: RunId) -> Option<PathBuf> {
    let dir = state_dir(cache, project, run);
    FILES.iter().all(|f| dir.join(f).is_file()).then_some(dir)
}

/// Copies both files from `target` to `dest`, through a temporary folder so a half-written copy
/// is never picked up. Errors when either file is missing.
pub fn save(target: &Path, dest: &Path) -> io::Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| io::Error::other("no parent folder"))?;
    std::fs::create_dir_all(parent)?;
    let tmp = parent.join(".state.tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    for f in FILES {
        std::fs::copy(target.join(f), tmp.join(f))?;
    }
    let _ = std::fs::remove_dir_all(dest);
    std::fs::rename(&tmp, dest)
}

/// Removes every run folder but the `keep` newest (highest run id). Other entries stay.
pub fn prune(runs: &Path, keep: usize) -> io::Result<()> {
    let mut ids: Vec<(RunId, PathBuf)> = match std::fs::read_dir(runs) {
        Ok(rd) => rd
            .flatten()
            .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    ids.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
    for (_, p) in ids.into_iter().skip(keep) {
        std::fs::remove_dir_all(p)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target_with_files(root: &Path, tag: &str) -> PathBuf {
        let t = root.join("target");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("manifest.json"), format!("{{\"m\":\"{tag}\"}}")).unwrap();
        std::fs::write(t.join("run_results.json"), format!("{{\"r\":\"{tag}\"}}")).unwrap();
        t
    }

    #[test]
    fn save_copies_both_files_and_replaces_an_old_copy() {
        let d = tempfile::tempdir().unwrap();
        let cache = d.path().join("cache");
        assert_eq!(existing(&cache, 1, 7), None);
        let t = target_with_files(d.path(), "one");
        save(&t, &state_dir(&cache, 1, 7)).unwrap();
        let dir = existing(&cache, 1, 7).unwrap();
        assert!(dir.ends_with("projects/1/runs/7/state"));
        assert_eq!(
            std::fs::read_to_string(dir.join("run_results.json")).unwrap(),
            "{\"r\":\"one\"}"
        );
        let t = target_with_files(d.path(), "two");
        save(&t, &state_dir(&cache, 1, 7)).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("manifest.json")).unwrap(),
            "{\"m\":\"two\"}"
        );
        assert!(!runs_dir(&cache, 1).join("7/.state.tmp").exists());
    }

    #[test]
    fn save_fails_without_run_results_and_leaves_no_copy() {
        let d = tempfile::tempdir().unwrap();
        let t = d.path().join("target");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("manifest.json"), "{}").unwrap();
        let cache = d.path().join("cache");
        assert!(save(&t, &state_dir(&cache, 1, 3)).is_err());
        assert_eq!(existing(&cache, 1, 3), None);
    }

    #[test]
    fn prune_keeps_the_newest_runs_by_id() {
        let d = tempfile::tempdir().unwrap();
        let cache = d.path().join("cache");
        let t = target_with_files(d.path(), "x");
        for run in [1, 2, 9, 10, 11] {
            save(&t, &state_dir(&cache, 4, run)).unwrap();
        }
        std::fs::write(runs_dir(&cache, 4).join("notes.txt"), "keep me").unwrap();
        prune(&runs_dir(&cache, 4), 3).unwrap();
        let kept: Vec<RunId> = [1, 2, 9, 10, 11]
            .into_iter()
            .filter(|r| existing(&cache, 4, *r).is_some())
            .collect();
        assert_eq!(kept, vec![9, 10, 11], "numeric order, not text order");
        assert!(runs_dir(&cache, 4).join("notes.txt").exists());
        prune(&runs_dir(&cache, 99), 3).unwrap();
    }
}

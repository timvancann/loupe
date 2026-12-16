//! Finding dbt projects under a folder (spec §2.1).

use std::path::{Path, PathBuf};

const SKIP: &[&str] = &["target", "dbt_packages", ".venv", "node_modules"];

/// Every folder under `root` (including `root`) holding a `dbt_project.yml`, skipping
/// `target/`, `dbt_packages/`, `.venv/`, `node_modules/` and hidden folders.
pub fn find_projects(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(root, &mut out, 0);
    out.sort();
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 12 {
        return;
    }
    if dir.join("dbt_project.yml").is_file() {
        out.push(dir.to_path_buf());
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if !ft.is_dir() {
            continue;
        }
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || SKIP.contains(&name.as_ref()) {
            continue;
        }
        walk(&e.path(), out, depth + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_nested_and_skips_ignored() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        for p in [
            "a",
            "group/b",
            "a/dbt_packages/pkg",
            "a/target/x",
            ".hidden/c",
            "node_modules/d",
            "x/.venv/e",
        ] {
            fs::create_dir_all(r.join(p)).unwrap();
            fs::write(r.join(p).join("dbt_project.yml"), "name: x").unwrap();
        }
        let found: Vec<_> = find_projects(r)
            .into_iter()
            .map(|p| crate::util::slash_path(p.strip_prefix(r).unwrap()))
            .collect();
        assert_eq!(found, vec!["a", "group/b"]);
    }

    /// A workspace folder like ~/repos/workspace: one real project next to unrelated repos, with
    /// package, venv, target and node_modules copies of dbt_project.yml that must not count.
    #[test]
    fn workspace_layout_finds_only_the_real_project() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let yml = |p: &str, text: &str| {
            fs::create_dir_all(r.join(p)).unwrap();
            fs::write(r.join(p).join("dbt_project.yml"), text).unwrap();
        };
        yml("warehouse", "name: \"analytics\"\nprofile: default\n");
        for p in [
            "warehouse/dbt_packages/dbt_utils",
            "warehouse/dbt_packages/dbt_utils/integration_tests",
            "warehouse/dbt_packages/dbt_date/integration_tests",
            "warehouse/.venv/lib/python3.12/site-packages/dbt/include/starter_project",
            "warehouse/target/compiled/analytics",
            "warehouse/.git/x",
            "dashboard/node_modules/some-pkg",
            "dashboard/node_modules/.pnpm/pkg/node_modules/inner",
        ] {
            yml(p, "name: not_me\n");
        }
        for p in ["directory/src", "infrastructure/modules"] {
            fs::create_dir_all(r.join(p)).unwrap();
        }
        let found = find_projects(r);
        assert_eq!(found, vec![r.join("warehouse")]);
        let file = crate::project::DbtProjectFile::read(&found[0]).unwrap();
        assert_eq!(file.name, "analytics");
    }
}

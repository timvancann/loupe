//! The base manifest cache (plan Task 4, changes spec D3, ruling 13): `git archive` into
//! `<cache>/bases/<project>/<key>/`, parsed there, newest 3 keys kept.
//!
//! A key folder holds `src/` (the extracted repository), `dbt_packages/` and `target/`. It is
//! extracted into `<key>.tmp` and renamed, so a half-written folder is never taken for a key;
//! a hit means `<key>/target/manifest.json` exists. The async steps (archive, parse) are driven
//! from `core/changes.rs`; everything here is plain filesystem work.

use std::path::{Path, PathBuf};

/// Keys kept per project.
pub const KEEP: usize = 3;

/// FNV-1a, 64 bit: a stable hash for cache keys (std's hasher may change between releases).
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The hash of a package-lock.yml; a missing lock (no packages) has its own value.
pub fn lock_hash(lock: Option<&str>) -> String {
    match lock {
        Some(text) => format!("{:016x}", fnv(text.as_bytes())),
        None => "none".into(),
    }
}

/// The cache key: the sha, the target, the dbt version and the base's package-lock hash.
pub fn cache_key(sha: &str, target: Option<&str>, dbt_version: Option<&str>, lock: &str) -> String {
    let rest = format!(
        "{}\0{}\0{}",
        target.unwrap_or(""),
        dbt_version.unwrap_or(""),
        lock
    );
    let short: String = sha.chars().take(12).collect();
    format!("{short}-{:016x}", fnv(rest.as_bytes()))
}

/// Copy the head's `dbt_packages` only when the base resolves the same packages and the head
/// has them installed; otherwise dbt installs the base's packages itself (needs the network).
pub fn should_copy_packages(base_lock: &str, head_lock: &str, head_has_packages: bool) -> bool {
    head_has_packages && base_lock == head_lock && base_lock != "none"
}

/// `<cache>/bases/<project>`.
pub fn project_dir(cache: &Path, project: i64) -> PathBuf {
    cache.join("bases").join(project.to_string())
}

/// The parsed base's target folder, when this key is already cached.
pub fn hit(key_dir: &Path) -> Option<PathBuf> {
    let target = key_dir.join("target");
    target.join("manifest.json").is_file().then_some(target)
}

/// Sets a folder's mtime. Windows opens a folder only with backup semantics, and needs write
/// access to change its times.
fn set_dir_mtime(dir: &Path, t: std::time::SystemTime) -> std::io::Result<()> {
    #[cfg(windows)]
    let f = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(dir)?
    };
    #[cfg(not(windows))]
    let f = std::fs::File::open(dir)?;
    f.set_modified(t)
}

/// Marks a key as just used, so pruning keeps it.
pub fn touch(dir: &Path) {
    let now = std::time::SystemTime::now();
    let ok = set_dir_mtime(dir, now).is_ok();
    if !ok {
        // Some platforms refuse to open a folder: bump it by creating and removing a file.
        let marker = dir.join(".touch");
        let _ = std::fs::write(&marker, b"");
        let _ = std::fs::remove_file(marker);
    }
}

/// Deletes all but the `keep` newest key folders (by mtime) and any leftover `.tmp` folders.
/// Returns the deleted folder names.
pub fn prune(project_dir: &Path, keep: usize) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(project_dir) else {
        return vec![];
    };
    let mut keys: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    let mut deleted = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".tmp") {
            if std::fs::remove_dir_all(&p).is_ok() {
                deleted.push(name);
            }
            continue;
        }
        let mtime = e
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        keys.push((mtime, p));
    }
    keys.sort_by_key(|k| std::cmp::Reverse(k.0));
    for (_, p) in keys.into_iter().skip(keep) {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if std::fs::remove_dir_all(&p).is_ok() {
            deleted.push(name);
        }
    }
    deleted
}

/// Copies a folder tree (the head's dbt_packages). Symlinks are followed.
pub fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    for e in walkdir::WalkDir::new(src).follow_links(true) {
        let e = e.map_err(|e| format!("Could not copy {}: {e}", src.display()))?;
        let rel = e.path().strip_prefix(src).unwrap_or(e.path());
        let to = dst.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&to)
                .map_err(|err| format!("Could not create {}: {err}", to.display()))?;
        } else {
            std::fs::copy(e.path(), &to)
                .map_err(|err| format!("Could not copy {}: {err}", e.path().display()))?;
        }
    }
    Ok(())
}

/// Fresh `<key>.tmp`: removes a stale tmp and a key folder without a manifest (a failed parse).
pub fn prepare_tmp(key_dir: &Path) -> Result<PathBuf, String> {
    let tmp = tmp_dir(key_dir);
    for d in [&tmp, &key_dir.to_path_buf()] {
        if d.exists() {
            std::fs::remove_dir_all(d)
                .map_err(|e| format!("Could not clear {}: {e}", d.display()))?;
        }
    }
    std::fs::create_dir_all(&tmp)
        .map_err(|e| format!("Could not create {}: {e}", tmp.display()))?;
    Ok(tmp)
}

pub fn tmp_dir(key_dir: &Path) -> PathBuf {
    let mut name = key_dir.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    key_dir.with_file_name(name)
}

/// The base parse's args (before `final_args` adds `--log-format json` and `--target`).
pub fn parse_args(key_dir: &Path, profiles_dir: Option<&Path>, log_dir: &Path) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "parse".into(),
        "--packages-install-path".into(),
        key_dir.join("dbt_packages").display().to_string(),
        "--target-path".into(),
        key_dir.join("target").display().to_string(),
        "--log-path".into(),
        log_dir.display().to_string(),
    ];
    if let Some(p) = profiles_dir {
        a.push("--profiles-dir".into());
        a.push(p.display().to_string());
    }
    a
}

/// The project folder inside an extracted key: `<key>/src/<prefix>`.
pub fn project_in(key_dir: &Path, prefix: &str) -> PathBuf {
    let src = key_dir.join("src");
    let p = prefix.trim_end_matches('/');
    if p.is_empty() {
        src
    } else {
        src.join(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn key_derivation() {
        let lock = lock_hash(Some("packages:\n- package: dbt-labs/dbt_utils\n"));
        let k = cache_key("abcdef0123456789", Some("dev"), Some("2.0.18"), &lock);
        assert!(k.starts_with("abcdef012345-"));
        assert_eq!(
            k,
            cache_key("abcdef0123456789", Some("dev"), Some("2.0.18"), &lock)
        );
        let others = [
            cache_key("abcdef0123456789", Some("prod"), Some("2.0.18"), &lock),
            cache_key("abcdef0123456789", Some("dev"), Some("2.0.19"), &lock),
            cache_key("abcdef0123456789", Some("dev"), Some("2.0.18"), "none"),
            cache_key("bbcdef0123456789", Some("dev"), Some("2.0.18"), &lock),
        ];
        for o in others {
            assert_ne!(o, k);
        }
        assert_eq!(lock_hash(None), "none");
        assert_ne!(lock_hash(Some("a")), lock_hash(Some("b")));
    }

    #[test]
    fn copy_only_when_locks_match() {
        let a = lock_hash(Some("x"));
        let b = lock_hash(Some("y"));
        assert!(should_copy_packages(&a, &a, true));
        assert!(!should_copy_packages(&a, &a, false));
        assert!(!should_copy_packages(&a, &b, true));
        assert!(!should_copy_packages("none", "none", true));
    }

    fn set_mtime(p: &Path, secs_ago: u64) {
        let t = SystemTime::now() - Duration::from_secs(secs_ago);
        set_dir_mtime(p, t).unwrap();
    }

    #[test]
    fn prune_keeps_the_newest_three() {
        let t = tempfile::tempdir().unwrap();
        for (i, name) in ["k1", "k2", "k3", "k4", "k5"].iter().enumerate() {
            let d = t.path().join(name);
            std::fs::create_dir_all(d.join("target")).unwrap();
            set_mtime(&d, 100 * (5 - i as u64)); // k5 newest
        }
        std::fs::create_dir_all(t.path().join("k9.tmp")).unwrap();
        // k1 used just now
        touch(&t.path().join("k1"));
        let mut deleted = prune(t.path(), KEEP);
        deleted.sort();
        assert_eq!(deleted, vec!["k2", "k3", "k9.tmp"]);
        for k in ["k1", "k4", "k5"] {
            assert!(t.path().join(k).is_dir(), "{k} kept");
        }
        assert!(prune(&t.path().join("missing"), KEEP).is_empty());
    }

    #[test]
    fn hit_tmp_and_copy() {
        let t = tempfile::tempdir().unwrap();
        let key = t.path().join("abc-1");
        assert_eq!(hit(&key), None);
        let tmp = prepare_tmp(&key).unwrap();
        assert_eq!(tmp, t.path().join("abc-1.tmp"));
        std::fs::create_dir_all(key.join("target")).unwrap();
        assert_eq!(hit(&key), None, "a folder without a manifest is no hit");
        std::fs::write(key.join("target/manifest.json"), "{}").unwrap();
        assert_eq!(hit(&key), Some(key.join("target")));
        // a retry clears both
        prepare_tmp(&key).unwrap();
        assert!(!key.exists());

        let src = t.path().join("pk");
        std::fs::create_dir_all(src.join("dbt_utils/macros")).unwrap();
        std::fs::write(src.join("dbt_utils/macros/a.sql"), "x").unwrap();
        copy_dir(&src, &tmp.join("dbt_packages")).unwrap();
        assert_eq!(
            std::fs::read_to_string(tmp.join("dbt_packages/dbt_utils/macros/a.sql")).unwrap(),
            "x"
        );
        assert_eq!(project_in(&key, "sub/proj/"), key.join("src/sub/proj"));
        assert_eq!(project_in(&key, ""), key.join("src"));
        let a = parse_args(&key, Some(Path::new("/p")), Path::new("/logs"));
        assert_eq!(a[0], "parse");
        assert!(a
            .windows(2)
            .any(|w| w[0] == "--profiles-dir" && w[1] == "/p"));
        assert!(a
            .windows(2)
            .any(|w| w[0] == "--target-path" && w[1] == key.join("target").display().to_string()));
    }
}

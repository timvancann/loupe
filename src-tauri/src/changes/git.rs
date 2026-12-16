//! Git helpers (plan Task 3, ruling 5): repo info, default branch, merge base, changed files,
//! commits ahead and `git archive` into a folder. Every call sets `GIT_OPTIONAL_LOCKS=0`, so
//! loupe never writes into `.git` (not even the index refresh `git status` would do).

use crate::types::{ChangedFile, ChangesErrorKind, FileStatus};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Why a git step failed. The first four are user errors with their own text (changes spec §1.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// The folder is not inside a git repository, or git is not installed.
    NotGit(String),
    /// The repository has no commits yet.
    NoCommits,
    /// No merge base with the default branch (usually a shallow clone), or no default branch.
    Shallow(String),
    /// Branch selected while HEAD is the default branch.
    OnDefaultBranch(String),
    /// Any other failed git call: its stderr.
    Failed(String),
}

impl GitError {
    /// The text the Changes page shows.
    pub fn message(&self) -> String {
        match self {
            Self::NotGit(m) | Self::Shallow(m) | Self::Failed(m) => m.clone(),
            Self::NoCommits => {
                "This repository has no commits yet, so there is nothing to compare with.".into()
            }
            Self::OnDefaultBranch(b) => {
                format!("You're on {b}: nothing to compare. Use Uncommitted.")
            }
        }
    }

    pub fn kind(&self) -> ChangesErrorKind {
        match self {
            Self::NotGit(_) => ChangesErrorKind::NotGit,
            Self::NoCommits => ChangesErrorKind::NoCommits,
            Self::Shallow(_) => ChangesErrorKind::Shallow,
            Self::OnDefaultBranch(_) => ChangesErrorKind::OnDefaultBranch,
            // A git failure is shown with its output, like a dbt failure.
            Self::Failed(_) => ChangesErrorKind::Dbt,
        }
    }
}

/// Runs one git command in `dir` and returns its stdout; a non-zero exit is `Failed(stderr)`.
pub trait GitRunner: Send + Sync {
    fn git(
        &self,
        dir: &Path,
        args: &[&str],
    ) -> impl Future<Output = Result<String, GitError>> + Send;
}

/// The real thing: `git -C <dir> <args>` with `GIT_OPTIONAL_LOCKS=0`.
pub struct ProcessGit;

fn git_binary() -> Result<PathBuf, GitError> {
    crate::util::find_executable("git").ok_or_else(|| {
        GitError::NotGit("git is not installed, so only Production and My dev work.".into())
    })
}

impl GitRunner for ProcessGit {
    async fn git(&self, dir: &Path, args: &[&str]) -> Result<String, GitError> {
        let git = git_binary()?;
        let run = crate::util::command(git)
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let out = tokio::time::timeout(GIT_TIMEOUT, run)
            .await
            .map_err(|_| GitError::Failed(format!("git {} took too long.", args.join(" "))))?
            .map_err(|e| GitError::Failed(format!("Could not run git: {e}")))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(GitError::Failed(if err.is_empty() {
                format!("git {} failed.", args.join(" "))
            } else {
                err
            }))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    /// The repository root.
    pub top: PathBuf,
    /// The project's folder relative to `top`, with a trailing `/`; empty at the root.
    pub prefix: String,
    /// HEAD's sha.
    pub head: String,
    /// The checked-out branch; None when detached.
    pub branch: Option<String>,
}

pub async fn repo_info(g: &impl GitRunner, dir: &Path) -> Result<RepoInfo, GitError> {
    let out = g
        .git(dir, &["rev-parse", "--show-toplevel", "--show-prefix"])
        .await
        .map_err(|e| match e {
            GitError::Failed(_) => GitError::NotGit(
                "This project is not in a git repository, so only Production and My dev work."
                    .into(),
            ),
            e => e,
        })?;
    let mut lines = out.lines();
    let top = PathBuf::from(lines.next().unwrap_or("").trim());
    let prefix = lines.next().unwrap_or("").trim().to_string();
    let head = g
        .git(dir, &["rev-parse", "--verify", "-q", "HEAD"])
        .await
        .map_err(|_| GitError::NoCommits)?
        .trim()
        .to_string();
    let branch = g
        .git(dir, &["symbolic-ref", "-q", "--short", "HEAD"])
        .await
        .ok()
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty());
    Ok(RepoInfo {
        top,
        prefix,
        head,
        branch,
    })
}

async fn resolves(g: &impl GitRunner, dir: &Path, rev: &str) -> bool {
    g.git(dir, &["rev-parse", "--verify", "-q", rev])
        .await
        .is_ok()
}

/// `origin/HEAD`, else `origin/main` or `origin/master`, else local `main` or `master`.
pub async fn default_branch(g: &impl GitRunner, dir: &Path) -> Result<String, GitError> {
    if let Ok(r) = g
        .git(dir, &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])
        .await
    {
        if let Some(b) = r.trim().strip_prefix("refs/remotes/") {
            if !b.is_empty() {
                return Ok(b.to_string());
            }
        }
    }
    for b in ["origin/main", "origin/master"] {
        if resolves(g, dir, &format!("refs/remotes/{b}")).await {
            return Ok(b.to_string());
        }
    }
    for b in ["main", "master"] {
        if resolves(g, dir, &format!("refs/heads/{b}")).await {
            return Ok(b.to_string());
        }
    }
    Err(GitError::Shallow(
        "No default branch found (origin/HEAD, origin/main, origin/master, main or master). \
         Use Uncommitted."
            .into(),
    ))
}

/// True when the checked-out branch is the default branch (`main` for `origin/main`).
pub fn on_default_branch(branch: Option<&str>, default: &str) -> bool {
    let short = default.strip_prefix("origin/").unwrap_or(default);
    branch == Some(short) || branch == Some(default)
}

pub async fn merge_base(
    g: &impl GitRunner,
    dir: &Path,
    a: &str,
    b: &str,
) -> Result<String, GitError> {
    let out = g.git(dir, &["merge-base", a, b]).await.map_err(|_| {
        GitError::Shallow(format!(
            "No common commit with {b}. If this is a shallow clone, fetch with \
             `git fetch --unshallow`."
        ))
    })?;
    Ok(out.trim().to_string())
}

pub async fn commits_ahead(g: &impl GitRunner, dir: &Path, base: &str) -> Result<u32, GitError> {
    let out = g
        .git(dir, &["rev-list", "--count", &format!("{base}..HEAD")])
        .await?;
    Ok(out.trim().parse().unwrap_or(0))
}

/// Changed files in the project folder against `base_sha`: the working tree diff (staged and
/// unstaged) plus untracked files. Paths are relative to the project folder.
pub async fn changed_files(
    g: &impl GitRunner,
    dir: &Path,
    base_sha: &str,
    prefix: &str,
) -> Result<Vec<ChangedFile>, GitError> {
    let diff = g
        .git(
            dir,
            &["diff", "--name-status", "--relative", "-z", base_sha, "--"],
        )
        .await?;
    let mut out = parse_name_status_z(&diff);
    let status = g
        .git(
            dir,
            &[
                "status",
                "--porcelain",
                "-z",
                "--untracked-files=all",
                "--",
                ".",
            ],
        )
        .await?;
    out.extend(parse_untracked_z(&status, prefix));
    Ok(out)
}

/// Files with uncommitted changes (tracked or untracked) in the project folder.
pub async fn uncommitted_count(g: &impl GitRunner, dir: &Path) -> Result<u32, GitError> {
    let status = g
        .git(
            dir,
            &[
                "status",
                "--porcelain",
                "-z",
                "--untracked-files=all",
                "--",
                ".",
            ],
        )
        .await?;
    Ok(count_status_z(&status))
}

/// A file at a commit, or None when it does not exist there. `rel` is relative to `dir`.
pub async fn show_file(g: &impl GitRunner, dir: &Path, sha: &str, rel: &str) -> Option<String> {
    g.git(dir, &["show", &format!("{sha}:./{rel}")]).await.ok()
}

/// The largest diff the Changes page shows; longer ones are cut at a line end.
pub const DIFF_CAP: usize = 512 * 1024;

/// The unified diff of one changed file between `base_sha` and the working tree (staged and
/// unstaged, like `changed_files`). An untracked file has no git diff: `untracked` is its content,
/// shown as all added. Paths are relative to `dir`.
pub async fn file_diff(
    g: &impl GitRunner,
    dir: &Path,
    base_sha: &str,
    f: &ChangedFile,
    untracked: Option<&str>,
) -> Result<String, GitError> {
    if f.status == FileStatus::Untracked {
        return Ok(untracked.map(added_diff).unwrap_or_default());
    }
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--relative",
        "-M",
        base_sha,
        "--",
    ];
    if let Some(old) = f.old_path.as_deref() {
        args.push(old);
    }
    args.push(&f.path);
    g.git(dir, &args).await
}

/// A new file's content as a one-hunk diff of added lines.
pub fn added_diff(content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let mut out = format!("@@ -0,0 +1,{} @@\n", lines.len());
    for l in lines {
        out.push('+');
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// `s` cut to at most `cap` bytes at a line end, and whether it was cut.
pub fn cap_lines(s: String, cap: usize) -> (String, bool) {
    if s.len() <= cap {
        return (s, false);
    }
    let mut end = cap;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    let end = s[..end].rfind('\n').map(|i| i + 1).unwrap_or(end);
    (s[..end].to_string(), true)
}

/// `git diff --name-status -z` output: `M\0path\0`, `R100\0old\0new\0`, ...
pub fn parse_name_status_z(s: &str) -> Vec<ChangedFile> {
    let mut parts = s.split('\0').filter(|p| !p.is_empty());
    let mut out = Vec::new();
    while let Some(code) = parts.next() {
        let first = code.chars().next().unwrap_or(' ');
        match first {
            'R' | 'C' => {
                let (Some(old), Some(new)) = (parts.next(), parts.next()) else {
                    break;
                };
                if first == 'R' {
                    out.push(ChangedFile {
                        status: FileStatus::Renamed,
                        path: new.to_string(),
                        old_path: Some(old.to_string()),
                    });
                } else {
                    out.push(ChangedFile {
                        status: FileStatus::Added,
                        path: new.to_string(),
                        old_path: None,
                    });
                }
            }
            _ => {
                let Some(path) = parts.next() else { break };
                let status = match first {
                    'A' => FileStatus::Added,
                    'D' => FileStatus::Deleted,
                    _ => FileStatus::Modified,
                };
                out.push(ChangedFile {
                    status,
                    path: path.to_string(),
                    old_path: None,
                });
            }
        }
    }
    out
}

/// Untracked entries (`?? path`) from `git status --porcelain -z`. Their paths are relative to
/// the repository root, so only those under `prefix` are kept, with it stripped (ruling 5).
pub fn parse_untracked_z(s: &str, prefix: &str) -> Vec<ChangedFile> {
    let mut out = Vec::new();
    let mut parts = s.split('\0').filter(|p| !p.is_empty());
    while let Some(entry) = parts.next() {
        if entry.len() < 4 {
            continue;
        }
        let (xy, path) = entry.split_at(3);
        // A staged rename or copy carries its old path as the next entry.
        if xy.starts_with('R') || xy.starts_with('C') {
            parts.next();
        }
        if xy != "?? " {
            continue;
        }
        if let Some(rel) = path.strip_prefix(prefix) {
            out.push(ChangedFile {
                status: FileStatus::Untracked,
                path: rel.to_string(),
                old_path: None,
            });
        }
    }
    out
}

fn count_status_z(s: &str) -> u32 {
    let mut n = 0;
    let mut parts = s.split('\0').filter(|p| !p.is_empty());
    while let Some(entry) = parts.next() {
        if entry.starts_with('R') || entry.starts_with('C') {
            parts.next();
        }
        n += 1;
    }
    n
}

/// `git archive --format=tar <sha>` unpacked into `dest` (blocking: call in `spawn_blocking`).
/// `top` must be the repository root: run from a subfolder, git archives only that subfolder.
/// The whole repository is extracted; the caller works in the project's prefix below it.
pub fn archive(top: &Path, sha: &str, dest: &Path) -> Result<(), String> {
    let git = git_binary().map_err(|e| e.message())?;
    std::fs::create_dir_all(dest)
        .map_err(|e| format!("Could not create {}: {e}", dest.display()))?;
    let mut child = crate::util::std_command(git)
        .arg("-C")
        .arg(top)
        .args(["archive", "--format=tar", sha])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run git archive: {e}"))?;
    let mut stderr = child.stderr.take().expect("piped stderr");
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stderr, &mut s);
        s
    });
    let stdout = child.stdout.take().expect("piped stdout");
    let mut tar = tar::Archive::new(stdout);
    let unpacked = tar.unpack(dest);
    // Drain whatever is left so git never blocks on a full pipe, then reap it.
    let mut rest = tar.into_inner();
    let _ = std::io::copy(&mut rest, &mut std::io::sink());
    let status = child
        .wait()
        .map_err(|e| format!("git archive stopped unexpectedly: {e}"))?;
    let err = err_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("git archive {sha} failed. {}", err.trim())
            .trim()
            .to_string());
    }
    unpacked.map_err(|e| format!("Could not unpack git archive {sha}: {e}"))
}

#[cfg(test)]
pub mod stub {
    use super::*;
    use std::collections::HashMap;

    /// Answers by the joined args; anything not listed fails.
    #[derive(Default)]
    pub struct StubGit(pub HashMap<String, Result<String, GitError>>);

    impl StubGit {
        pub fn with(mut self, args: &str, out: &str) -> Self {
            self.0.insert(args.to_string(), Ok(out.to_string()));
            self
        }
    }

    impl GitRunner for StubGit {
        async fn git(&self, _dir: &Path, args: &[&str]) -> Result<String, GitError> {
            self.0
                .get(&args.join(" "))
                .cloned()
                .unwrap_or_else(|| Err(GitError::Failed("unknown".into())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stub::StubGit;
    use super::*;

    fn dir() -> &'static Path {
        Path::new("/repo")
    }

    fn file(status: FileStatus, path: &str, old: Option<&str>) -> ChangedFile {
        ChangedFile {
            status,
            path: path.into(),
            old_path: old.map(Into::into),
        }
    }

    #[tokio::test]
    async fn file_diffs() {
        let g = StubGit::default()
            .with(
                "diff --no-color --no-ext-diff --relative -M abc -- models/a.sql",
                "diff --git a/models/a.sql b/models/a.sql\n@@ -1 +1 @@\n-x\n+y\n",
            )
            .with(
                "diff --no-color --no-ext-diff --relative -M abc -- models/old.sql models/new.sql",
                "rename from models/old.sql\n",
            );
        let m = file_diff(
            &g,
            dir(),
            "abc",
            &file(FileStatus::Modified, "models/a.sql", None),
            None,
        )
        .await
        .unwrap();
        assert!(m.ends_with("-x\n+y\n"));
        let r = file_diff(
            &g,
            dir(),
            "abc",
            &file(
                FileStatus::Renamed,
                "models/new.sql",
                Some("models/old.sql"),
            ),
            None,
        )
        .await
        .unwrap();
        assert_eq!(r, "rename from models/old.sql\n");
        // untracked: no git call, the content as added lines
        let u = file_diff(
            &g,
            dir(),
            "abc",
            &file(FileStatus::Untracked, "models/n.sql", None),
            Some("select 1\nfrom x\n"),
        )
        .await
        .unwrap();
        assert_eq!(u, "@@ -0,0 +1,2 @@\n+select 1\n+from x\n");
    }

    #[test]
    fn caps_at_a_line_end() {
        assert_eq!(cap_lines("ab\ncd\n".into(), 10), ("ab\ncd\n".into(), false));
        assert_eq!(
            cap_lines("ab\ncd\nef\n".into(), 7),
            ("ab\ncd\n".into(), true)
        );
        // no line end inside the cap: cut at a char boundary
        assert_eq!(cap_lines("héé\n".into(), 2), ("h".into(), true));
    }

    #[tokio::test]
    async fn default_branch_fallbacks() {
        let g = StubGit::default().with(
            "symbolic-ref -q refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk\n",
        );
        assert_eq!(default_branch(&g, dir()).await.unwrap(), "origin/trunk");

        let g = StubGit::default().with("rev-parse --verify -q refs/remotes/origin/master", "abc");
        assert_eq!(default_branch(&g, dir()).await.unwrap(), "origin/master");

        let g = StubGit::default()
            .with("rev-parse --verify -q refs/remotes/origin/main", "abc")
            .with("rev-parse --verify -q refs/remotes/origin/master", "abc");
        assert_eq!(default_branch(&g, dir()).await.unwrap(), "origin/main");

        let g = StubGit::default().with("rev-parse --verify -q refs/heads/master", "abc");
        assert_eq!(default_branch(&g, dir()).await.unwrap(), "master");

        let e = default_branch(&StubGit::default(), dir())
            .await
            .unwrap_err();
        assert_eq!(e.kind(), ChangesErrorKind::Shallow);
    }

    #[tokio::test]
    async fn repo_info_and_user_errors() {
        let e = repo_info(&StubGit::default(), dir()).await.unwrap_err();
        assert_eq!(e.kind(), ChangesErrorKind::NotGit);

        let g = StubGit::default().with("rev-parse --show-toplevel --show-prefix", "/repo\nsub/\n");
        assert_eq!(repo_info(&g, dir()).await.unwrap_err(), GitError::NoCommits);

        let g = g
            .with("rev-parse --verify -q HEAD", "abc123\n")
            .with("symbolic-ref -q --short HEAD", "feature/x\n");
        let info = repo_info(&g, dir()).await.unwrap();
        assert_eq!(info.top, PathBuf::from("/repo"));
        assert_eq!(info.prefix, "sub/");
        assert_eq!(info.head, "abc123");
        assert_eq!(info.branch.as_deref(), Some("feature/x"));

        let e = merge_base(&g, dir(), "HEAD", "origin/main")
            .await
            .unwrap_err();
        assert!(e.message().contains("git fetch --unshallow"));
        assert!(on_default_branch(Some("main"), "origin/main"));
        assert!(on_default_branch(Some("master"), "master"));
        assert!(!on_default_branch(Some("feature/x"), "origin/main"));
        assert!(!on_default_branch(None, "origin/main"));
        assert_eq!(
            GitError::OnDefaultBranch("main".into()).message(),
            "You're on main: nothing to compare. Use Uncommitted."
        );
    }

    #[test]
    fn name_status_z() {
        let s = "M\0models/a.sql\0A\0models/new.sql\0D\0models/gone.sql\0\
                 R100\0models/old name.sql\0models/new name.sql\0T\0seeds/x.csv\0";
        let f = parse_name_status_z(s);
        assert_eq!(f.len(), 5);
        assert_eq!(f[0].status, FileStatus::Modified);
        assert_eq!(f[0].path, "models/a.sql");
        assert_eq!(f[1].status, FileStatus::Added);
        assert_eq!(f[2].status, FileStatus::Deleted);
        assert_eq!(f[3].status, FileStatus::Renamed);
        assert_eq!(f[3].path, "models/new name.sql");
        assert_eq!(f[3].old_path.as_deref(), Some("models/old name.sql"));
        assert_eq!(f[4].status, FileStatus::Modified);
        assert!(parse_name_status_z("").is_empty());
    }

    #[test]
    fn untracked_with_prefix() {
        let s = "?? proj/models/new.sql\0 M proj/models/a.sql\0R  proj/b.sql\0proj/a.sql\0\
                 ?? other/x.sql\0?? proj/seeds/s.csv\0";
        let f = parse_untracked_z(s, "proj/");
        assert_eq!(
            f.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            vec!["models/new.sql", "seeds/s.csv"]
        );
        assert!(f.iter().all(|f| f.status == FileStatus::Untracked));
        // at the repo root everything counts
        assert_eq!(parse_untracked_z(s, "").len(), 3);
        assert_eq!(count_status_z(s), 5);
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

    #[tokio::test]
    async fn real_repo_archive_and_changes() {
        if crate::util::find_executable("git").is_none() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let repo = t.path().join("repo");
        let proj = repo.join("proj");
        std::fs::create_dir_all(proj.join("models")).unwrap();
        std::fs::write(proj.join("models/a.sql"), "select 1\n").unwrap();
        std::fs::write(repo.join("README.md"), "hi\n").unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        // a global autocrlf (the Windows default) would make archive write CRLF
        git(&repo, &["config", "core.autocrlf", "false"]);
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "one"]);

        let info = repo_info(&ProcessGit, &proj).await.unwrap();
        assert_eq!(info.prefix, "proj/");
        assert_eq!(info.branch.as_deref(), Some("main"));
        assert_eq!(default_branch(&ProcessGit, &proj).await.unwrap(), "main");

        std::fs::write(proj.join("models/a.sql"), "select 2\n").unwrap();
        std::fs::write(proj.join("models/b.sql"), "select 3\n").unwrap();
        std::fs::write(repo.join("outside.sql"), "x\n").unwrap();
        let files = changed_files(&ProcessGit, &proj, &info.head, &info.prefix)
            .await
            .unwrap();
        let mut got: Vec<(FileStatus, &str)> =
            files.iter().map(|f| (f.status, f.path.as_str())).collect();
        got.sort_by_key(|x| x.1);
        assert_eq!(
            got,
            vec![
                (FileStatus::Modified, "models/a.sql"),
                (FileStatus::Untracked, "models/b.sql")
            ]
        );
        assert_eq!(uncommitted_count(&ProcessGit, &proj).await.unwrap(), 2);
        assert_eq!(
            show_file(&ProcessGit, &proj, &info.head, "models/a.sql")
                .await
                .as_deref(),
            Some("select 1\n")
        );
        assert_eq!(
            show_file(&ProcessGit, &proj, &info.head, "package-lock.yml").await,
            None
        );
        assert_eq!(
            commits_ahead(&ProcessGit, &proj, &info.head).await.unwrap(),
            0
        );

        let dest = t.path().join("out");
        let sha = info.head.clone();
        archive(&info.top, &sha, &dest).unwrap();
        assert_eq!(
            std::fs::read_to_string(dest.join("proj/models/a.sql")).unwrap(),
            "select 1\n"
        );
        assert!(dest.join("README.md").is_file());
        assert!(!dest.join("proj/models/b.sql").exists());
        assert!(!dest.join("pax_global_header").exists());
        assert!(archive(&info.top, "0000000000000000000000000000000000000000", &dest).is_err());
    }
}

//! Starting dbt (spec §3.1, rulings 8 and 12): argument rules, process groups, signals.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;

const DEFER_COMMANDS: &[&str] = &["run", "build", "test", "show", "compile"];

/// Splits a command typed in the command bar. A leading `dbt` is dropped; flags that would
/// break loupe's log parsing are refused.
pub fn parse_user_command(cmd: &str) -> Result<Vec<String>, String> {
    let mut args =
        shell_words::split(cmd).map_err(|e| format!("Could not read that command: {e}."))?;
    if args.first().map(String::as_str) == Some("dbt") {
        args.remove(0);
    }
    if args.is_empty() {
        return Err("Type a dbt command, for example `build -s my_model`.".into());
    }
    for a in &args {
        if a == "--log-format" || a.starts_with("--log-format=") {
            return Err(
                "loupe sets the log format itself. Remove `--log-format` and try again.".into(),
            );
        }
        if a == "--quiet" || a == "-q" {
            return Err(format!(
                "loupe needs dbt's full output. Remove `{a}` and try again."
            ));
        }
    }
    Ok(args)
}

/// How a run decides on defer (ruling 6). Resolved in `Core::start_run_with`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeferMode {
    /// The project's command-bar toggle, as for every typed command.
    Auto,
    /// Never defer, whatever the toggle says (Changes builds against a git base).
    Off,
    /// Defer to this folder with `--favor-state` (Changes builds against Production, toggle on).
    On(PathBuf),
}

/// Options that take their value as the next word, so a value placed before the subcommand
/// (`--target dev build`) is not taken for it.
const VALUE_FLAGS: &[&str] = &[
    "--target",
    "-t",
    "--profile",
    "--profiles-dir",
    "--project-dir",
    "--target-path",
    "--log-path",
    "--log-format",
    "--log-level",
    "--vars",
    "--threads",
    "--state",
    "--defer-state",
];

/// The dbt subcommand in `args` (no leading `dbt`): the first word that is neither an option
/// nor an option's value.
pub fn subcommand(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while let Some(a) = args.get(i) {
        if !a.starts_with('-') {
            return Some(a);
        }
        i += if VALUE_FLAGS.contains(&a.as_str()) {
            2
        } else {
            1
        };
    }
    None
}

/// Resolve once before queueing. Unknown profiles must not inherit the project's default.
pub struct ExecutionPlan {
    pub args: Vec<String>,
    pub target: Option<String>,
    pub deferred: bool,
    pub on_project_target: bool,
}

pub fn execution_plan(
    user: &[String],
    selected: Option<&str>,
    default: Option<&str>,
    state: Option<&Path>,
    favor: bool,
) -> ExecutionPlan {
    let foreign = user.iter().any(|a| {
        matches!(
            a.split('=').next(),
            Some("--profile" | "--profiles-dir" | "--project-dir")
        )
    });
    let configured = selected.or(default).filter(|s| !s.is_empty());
    let fallback = if foreign { selected } else { configured };
    let (args, deferred) = final_args(user, fallback, state, favor);
    let target = args
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, a)| {
            if a == "--target" || a == "-t" {
                return Some(args.get(i + 1).map(String::as_str).unwrap_or_default());
            }
            a.strip_prefix("--target=")
                .or_else(|| a.strip_prefix("-t="))
        })
        .filter(|v| !v.is_empty() && !v.starts_with('-'))
        .map(str::to_owned);
    let on_project_target = !foreign && target.is_some() && target.as_deref() == configured;
    ExecutionPlan {
        args,
        target,
        deferred,
        on_project_target,
    }
}

/// Adds `--log-format json`, `--target` (unless typed) and, for run/build/test/show when defer is
/// on, `--defer --state <dir>` (unless typed); `favor_state` puts `--favor-state` right after
/// `--defer`. Returns the args and whether defer is enabled.
pub fn final_args(
    user: &[String],
    target: Option<&str>,
    defer_state: Option<&Path>,
    favor_state: bool,
) -> (Vec<String>, bool) {
    let mut args = user.to_vec();
    let typed = |flags: &[&str]| {
        user.iter().any(|a| {
            flags
                .iter()
                .any(|f| a == f || a.starts_with(&format!("{f}=")))
        })
    };
    args.push("--log-format".into());
    args.push("json".into());
    if let Some(t) = target {
        if !typed(&["--target", "-t"]) {
            args.push("--target".into());
            args.push(t.into());
        }
    }
    let mut deferred = user
        .iter()
        .rev()
        .find_map(|a| match a.as_str() {
            "--defer" | "--defer=true" => Some(true),
            "--no-defer" | "--defer=false" => Some(false),
            _ => None,
        })
        .unwrap_or(false);
    if let Some(state) = defer_state {
        let sub = subcommand(user).unwrap_or("");
        if DEFER_COMMANDS.contains(&sub)
            && !typed(&["--defer", "--no-defer", "--state", "--defer-state"])
        {
            args.push("--defer".into());
            if favor_state {
                args.push("--favor-state".into());
            }
            args.push("--state".into());
            args.push(state.display().to_string());
            deferred = true;
        }
    }
    (args, deferred)
}

/// Spawns dbt in its own process group with stdout and stderr piped.
pub fn spawn(
    dbt: &Path,
    dir: &Path,
    env: &[(String, String)],
    args: &[String],
) -> std::io::Result<Child> {
    let mut cmd = crate::util::command(dbt);
    // loupe reads output as UTF-8, but a piped Python on Windows writes the ANSI code page and
    // dies on the first emoji (dbt-score's medals). Before .env, so a project can override it.
    if cfg!(windows) {
        cmd.env("PYTHONUTF8", "1");
    }
    cmd.args(args)
        .current_dir(dir)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    cmd.spawn()
}

#[cfg(unix)]
pub fn signal_group(pid: u32, sig: i32) {
    // SAFETY: killpg only sends a signal; the group id is the child's pid (process_group(0)).
    unsafe {
        libc::killpg(pid as libc::pid_t, sig);
    }
}

#[cfg(unix)]
pub const SIGINT: i32 = libc::SIGINT;
#[cfg(unix)]
pub const SIGKILL: i32 = libc::SIGKILL;

#[cfg(windows)]
pub fn signal_group(pid: u32, _sig: i32) {
    // A windowless child shares no console with loupe, so there is no Ctrl+C to send: both
    // signals end the whole tree (uv's dbt.exe launcher, python, adapter subprocesses).
    let _ = crate::util::std_command("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|mut child| {
            std::thread::spawn(move || child.wait());
        });
}
#[cfg(windows)]
pub const SIGINT: i32 = 2;
#[cfg(windows)]
pub const SIGKILL: i32 = 9;

pub struct Captured {
    pub success: bool,
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
}

/// Runs dbt to completion and collects its output (for show and parse). `on_spawn` gets the pid.
pub async fn capture(
    dbt: &Path,
    dir: &Path,
    env: &[(String, String)],
    args: &[String],
    on_spawn: impl FnOnce(u32),
) -> Result<Captured, String> {
    let mut child = spawn(dbt, dir, env, args).map_err(|e| start_error(dbt, &e))?;
    if let Some(pid) = child.id() {
        on_spawn(pid);
    }
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let err_task = tokio::spawn(read_lines(BufReader::new(stderr)));
    let out = read_lines(BufReader::new(stdout)).await;
    let status = child
        .wait()
        .await
        .map_err(|e| format!("dbt stopped unexpectedly: {e}"))?;
    let err = err_task.await.unwrap_or_default();
    Ok(Captured {
        success: status.success(),
        stdout: out,
        stderr: err,
    })
}

async fn read_lines<R: tokio::io::AsyncRead + Unpin>(r: BufReader<R>) -> Vec<String> {
    let mut out = Vec::new();
    for_each_line(r, |l| out.push(l)).await;
    out
}

/// Calls `f` with every line until EOF. Invalid UTF-8 is replaced rather than ending the read:
/// stopping early would leave dbt blocked on a full pipe.
pub async fn for_each_line<R: tokio::io::AsyncRead + Unpin>(
    mut r: BufReader<R>,
    mut f: impl FnMut(String),
) {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                if buf.last() == Some(&b'\n') {
                    buf.pop();
                    if buf.last() == Some(&b'\r') {
                        buf.pop();
                    }
                }
                f(String::from_utf8_lossy(&buf).into_owned());
            }
        }
    }
}

pub fn start_error(dbt: &Path, e: &std::io::Error) -> String {
    format!("Could not start dbt at {}: {e}", dbt.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subcommand_skips_options_and_their_values() {
        let s = |c: &str| {
            let a = shell_words::split(c).unwrap();
            subcommand(&a).map(String::from)
        };
        assert_eq!(s("build -s a").as_deref(), Some("build"));
        assert_eq!(s("--target dev build").as_deref(), Some("build"));
        assert_eq!(s("--target=dev run").as_deref(), Some("run"));
        assert_eq!(s("--debug -t prod build").as_deref(), Some("build"));
        assert_eq!(s("--debug"), None);
    }

    #[test]
    fn user_commands() {
        assert_eq!(
            parse_user_command("dbt build -s +orders").unwrap(),
            vec!["build", "-s", "+orders"]
        );
        assert_eq!(
            parse_user_command("run --vars '{x: 1}'").unwrap(),
            vec!["run", "--vars", "{x: 1}"]
        );
        assert!(parse_user_command("build --log-format text")
            .unwrap_err()
            .contains("--log-format"));
        assert!(parse_user_command("build --log-format=text").is_err());
        assert!(parse_user_command("build -q").unwrap_err().contains("-q"));
        assert!(parse_user_command("dbt").is_err());
        assert!(parse_user_command("build 'unterminated").is_err());
    }

    #[tokio::test]
    async fn lines_survive_invalid_utf8() {
        let data: &[u8] = b"one\r\nt\xffo\nthree";
        let got = read_lines(BufReader::new(data)).await;
        assert_eq!(got, vec!["one", "t\u{fffd}o", "three"]);
    }

    #[test]
    fn execution_context_matches_argv() {
        let plan = |s: &str| {
            execution_plan(
                &parse_user_command(s).unwrap(),
                None,
                Some("dev"),
                Some(Path::new("/prod")),
                false,
            )
        };
        for flag in ["--target prod", "--target=prod", "-t prod", "-t=prod"] {
            let p = plan(&format!("build {flag} --defer --state dummy"));
            assert_eq!(p.target.as_deref(), Some("prod"));
            assert!(p.deferred && !p.on_project_target);
            assert!(!p.args.iter().any(|a| a == "dev"));
        }
        assert!(!plan("run --state dummy").deferred);
        assert!(!plan("run --no-defer").deferred);
        assert!(plan("build").on_project_target);
        assert_eq!(plan("run --profile other").target, None);
        let unknown = execution_plan(&["build".into()], None, None, None, false);
        assert!(!unknown.on_project_target && unknown.target.is_none());
    }

    #[test]
    fn args_target_and_defer() {
        let u = |s: &str| parse_user_command(s).unwrap();
        let state = Path::new("/prod");
        let (a, d) = final_args(&u("build -s x"), Some("dev"), Some(state), false);
        assert_eq!(
            a,
            vec![
                "build",
                "-s",
                "x",
                "--log-format",
                "json",
                "--target",
                "dev",
                "--defer",
                "--state",
                "/prod"
            ]
        );
        assert!(d);
        // compile defers like show (ruling 23), so the Compiled view matches what Run sends
        let (a, d) = final_args(&u("compile"), None, Some(state), false);
        assert_eq!(
            a,
            vec![
                "compile",
                "--log-format",
                "json",
                "--defer",
                "--state",
                "/prod"
            ]
        );
        assert!(d);
        let (a, d) = final_args(&u("parse"), None, Some(state), false);
        assert_eq!(a, vec!["parse", "--log-format", "json"]);
        assert!(!d);
        let (a, _) = final_args(&u("run -t prod"), Some("dev"), None, false);
        assert_eq!(a, vec!["run", "-t", "prod", "--log-format", "json"]);
        let (a, d) = final_args(&u("test --state other"), None, Some(state), false);
        assert_eq!(a, vec!["test", "--state", "other", "--log-format", "json"]);
        assert!(!d);
    }

    #[test]
    fn favor_state_follows_defer() {
        let u = |s: &str| parse_user_command(s).unwrap();
        let (a, d) = final_args(&u("build -s x+"), None, Some(Path::new("/prod")), true);
        assert_eq!(
            a,
            vec![
                "build",
                "-s",
                "x+",
                "--log-format",
                "json",
                "--defer",
                "--favor-state",
                "--state",
                "/prod"
            ]
        );
        assert!(d);
        // no defer folder: favor_state alone adds nothing
        let (a, d) = final_args(&u("build -s x"), None, None, true);
        assert_eq!(a, vec!["build", "-s", "x", "--log-format", "json"]);
        assert!(!d);
    }
}

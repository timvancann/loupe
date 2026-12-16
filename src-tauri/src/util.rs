//! Small helpers shared across modules.

use chrono::{DateTime, SecondsFormat, Utc};
use std::path::{Path, PathBuf};

pub fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

pub fn mtime_rfc3339(path: &Path) -> Option<String> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(DateTime::<Utc>::from(t).to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// dbt prefixes messages with `[error] [Name (dbt1234)]: `. Strip those for display.
pub fn clean_dbt_msg(msg: &str) -> String {
    let mut s = msg.trim();
    while s.starts_with('[') {
        match s.find(']') {
            Some(end) => {
                s = s[end + 1..].trim_start_matches(':').trim_start();
            }
            None => break,
        }
    }
    s.trim().to_string()
}

/// Find an executable by name on PATH plus the usual install folders a GUI app's PATH misses.
pub fn find_executable(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if cfg!(unix) {
        dirs.push("/usr/local/bin".into());
        dirs.push("/opt/homebrew/bin".into());
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/bin"));
        }
    }
    // Windows adds the extension itself only when it starts a process; `is_file` needs it
    // spelled out.
    let names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|ext| format!("{name}.{ext}"))
            .collect()
    } else {
        vec![name.to_string()]
    };
    dirs.into_iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

/// The OS opener for files, folders and links.
pub fn os_opener() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    }
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A `std` command that opens no console window: loupe is a GUI app on Windows, so every
/// console child (git, dbt, taskkill) would otherwise flash a terminal.
pub fn std_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The tokio twin of `std_command`.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// The OS spelling of a path built from manifest parts (`C:\p` joined with `models/x.sql`):
/// explorer rejects a mixed-separator path and opens the default folder instead.
pub fn native_path(p: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(p.to_string_lossy().replace('/', "\\"))
    } else {
        p.to_path_buf()
    }
}

/// A relative path spelled the way dbt's manifest spells it (`models/x.sql`) on every OS.
pub fn slash_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.into_owned()
    }
}

/// Truncate to at most `max` chars on a char boundary, adding "..." when cut.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{}...", cut.trim_end())
}

/// Only web and mail links go to the OS opener, so a crafted link cannot launch a local file
/// or app.
pub fn is_web_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|p| lower.starts_with(p))
        && !url.chars().any(char::is_control)
}

/// Opens a web or mail link in the system browser or mail app.
pub fn open_url(url: &str) -> Result<(), String> {
    if !is_web_url(url) {
        return Err(format!("loupe only opens web links, not {url}"));
    }
    std_command(os_opener())
        .arg(url.trim())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|mut child| {
            // reap it so no zombie is left behind
            std::thread::spawn(move || child.wait());
        })
        .map_err(|e| format!("Could not open {url}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_open() {
        assert!(is_web_url("https://app.powerbi.com/x"));
        assert!(is_web_url("mailto:a@example.org"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("/Applications/Calculator.app"));
        assert!(!is_web_url("javascript:alert(1)"));
    }

    #[test]
    fn cleans_dbt_prefixes() {
        assert_eq!(
            clean_dbt_msg("[error] [Generic (dbt1000)]: Internal: Catalog Error"),
            "Internal: Catalog Error"
        );
        assert_eq!(clean_dbt_msg("plain"), "plain");
    }
}

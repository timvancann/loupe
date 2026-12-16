//! The project-root files shown on the project home: README.md, dbt_project.yml, profiles.yml.
//! Only these names, only in the project root, and profiles.yml with its secrets masked.

use crate::types::ProjectFile;
use std::path::Path;

/// Shown in this order. README matches case-insensitively (README.md, Readme.md, readme.md).
const FILES: &[&str] = &["README.md", "dbt_project.yml", "profiles.yml"];
const MAX_BYTES: usize = 512 * 1024;
pub const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// Keys whose values are secrets, matched on the lowercased key.
pub fn is_secret_key(key: &str) -> bool {
    let k = key
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_ascii_lowercase();
    const EXACT: &[&str] = &[
        "pass",
        "pwd",
        "private_key",
        "private_key_passphrase",
        "keyfile_json",
    ];
    EXACT.contains(&k.as_str())
        || [
            "password",
            "secret",
            "token",
            "private_key",
            "passphrase",
            "api_key",
            "access_key",
        ]
        .iter()
        .any(|s| k.contains(s))
}

pub fn project_files_in(dir: &Path) -> Result<Vec<ProjectFile>, String> {
    let root = dir
        .canonicalize()
        .map_err(|e| format!("Could not read {}: {e}", dir.display()))?;
    let entries: Vec<String> = std::fs::read_dir(&root)
        .map_err(|e| format!("Could not read {}: {e}", root.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let mut out = Vec::new();
    for want in FILES {
        let Some(name) = entries.iter().find(|n| {
            if *want == "README.md" {
                n.eq_ignore_ascii_case(want)
            } else {
                n == want
            }
        }) else {
            continue;
        };
        let path = root.join(name);
        // A symlink pointing outside the project is not shown.
        match path.canonicalize() {
            Ok(p) if p.starts_with(&root) && p.is_file() => {}
            _ => continue,
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let truncated = bytes.len() > MAX_BYTES;
        let mut content =
            String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_BYTES)]).into_owned();
        let mut masked = 0;
        if *want == "profiles.yml" {
            (content, masked) = mask_secrets(&content);
        }
        out.push(ProjectFile {
            name: name.clone(),
            content,
            masked,
            truncated,
        });
    }
    Ok(out)
}

/// Replaces the values of secret keys (password, token, private_key, ...) with a mask, line by
/// line, including YAML block scalars (`private_key: |` and its indented lines).
pub fn mask_secrets(yaml: &str) -> (String, u32) {
    let mut out: Vec<String> = Vec::new();
    let mut count = 0;
    // Indent of a secret block scalar whose continuation lines are being masked.
    let mut block: Option<usize> = None;
    for line in yaml.lines() {
        let indent = line.len() - line.trim_start().len();
        if let Some(b) = block {
            if line.trim().is_empty() || indent > b {
                if !line.trim().is_empty() {
                    out.push(format!("{}{MASK}", &line[..indent]));
                } else {
                    out.push(line.to_string());
                }
                continue;
            }
            block = None;
        }
        let body = line.trim_start();
        let item = body.strip_prefix("- ").unwrap_or(body);
        let lead = line.len() - item.len();
        if item.starts_with('#') {
            out.push(line.to_string());
            continue;
        }
        if let Some((key, value)) = item.split_once(':') {
            let v = value.trim();
            if is_secret_key(key) && !key.contains(' ') && !v.is_empty() && !v.starts_with('#') {
                count += 1;
                if v.starts_with('|') || v.starts_with('>') {
                    block = Some(indent);
                    out.push(format!("{}{key}: {v}", &line[..lead]));
                } else {
                    out.push(format!("{}{key}: {MASK}", &line[..lead]));
                }
                continue;
            }
        }
        out.push(line.to_string());
    }
    let mut s = out.join("\n");
    if yaml.ends_with('\n') {
        s.push('\n');
    }
    (s, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_secret_values_and_block_scalars() {
        let yaml = "shop:\n  target: dev\n  outputs:\n    dev:\n      type: snowflake\n      user: analyst\n      password: hunter2\n      token: \"{{ env_var('T', 'abc') }}\"\n      private_key: |\n        -----BEGIN-----\n        MIIE\n      private_key_passphrase: x # comment\n      client_secret: s3\n      threads: 4\n";
        let (m, n) = mask_secrets(yaml);
        assert_eq!(n, 5);
        assert!(!m.contains("hunter2"));
        assert!(!m.contains("abc"));
        assert!(!m.contains("MIIE"));
        assert!(!m.contains("BEGIN"));
        assert!(!m.contains("s3"));
        assert!(m.contains("user: analyst"));
        assert!(m.contains("threads: 4"));
        assert!(m.contains(&format!("password: {MASK}")));
        assert!(m.contains("private_key: |"));
        assert!(m.ends_with('\n'));
    }

    #[test]
    fn only_allowlisted_root_files() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("Readme.md"), "# Hi").unwrap();
        std::fs::write(t.path().join("dbt_project.yml"), "name: x\n").unwrap();
        std::fs::write(t.path().join("secrets.yml"), "nope").unwrap();
        std::fs::write(t.path().join("profiles.yml"), "x:\n  password: pw\n").unwrap();
        let files = project_files_in(t.path()).unwrap();
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Readme.md", "dbt_project.yml", "profiles.yml"]);
        assert_eq!(files[2].masked, 1);
        assert!(!files[2].content.contains("pw\n"));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_out_of_the_project_are_skipped() {
        let t = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("x.md"), "secret").unwrap();
        std::os::unix::fs::symlink(outside.path().join("x.md"), t.path().join("README.md"))
            .unwrap();
        assert!(project_files_in(t.path()).unwrap().is_empty());
    }
}

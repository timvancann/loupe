//! Exercise the real launcher with isolated stand-ins. Never start a provider client.
#![cfg(target_os = "linux")]

mod common;
use common::*;
use loupe_lib::types::CodingAgent;
use std::{fs, process::Command, time::Duration};

#[tokio::test]
async fn handoff() {
    // Limit PATH in a separate test process so concurrent tests are unaffected.
    if std::env::var_os("LOUPE_TEST_BIN").is_none() {
        let bin = tempfile::tempdir().unwrap();
        for (name, script) in [
            ("gnome-terminal", "shift\nexec \"$@\""),
            ("codex", "printf '%s\\n' \"$@\" > codex.args"),
            ("claude", "printf '%s\\n' \"$@\" > claude.args"),
        ] {
            let path = bin.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            make_executable(&path);
        }
        let status = Command::new(std::env::current_exe().unwrap())
            .env("LOUPE_TEST_BIN", bin.path())
            .env("PATH", bin.path())
            .args(["--exact", "handoff"])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let bin = std::path::PathBuf::from(std::env::var_os("LOUPE_TEST_BIN").unwrap());
    assert_eq!(std::env::var_os("PATH").unwrap(), bin.as_os_str());
    let dir = tempfile::Builder::new()
        .prefix("test folder ' & ")
        .tempdir()
        .unwrap();
    let path = dir.path().to_str().unwrap().to_owned();
    let (core, _) = core(Duration::from_secs(1), false);
    core.store
        .call(move |c| {
            c.execute(
                "INSERT INTO projects(id,name,path,added_at) VALUES(1,'test',?1,'now')",
                [path],
            )?;
            c.execute_batch(
                "INSERT INTO runs(id,project_id,command,status) VALUES
            (1,1,'SECRET','running'),(2,1,'SECRET','error');",
            )
        })
        .await
        .unwrap();
    assert!(core.investigation(1, 1).await.is_err());
    assert!(core.investigation(2, 2).await.is_err());
    let review = core.investigation(1, 2).await.unwrap();
    assert_eq!(review.clients.len(), 2);
    for (name, client) in [
        ("codex", CodingAgent::Codex),
        ("claude", CodingAgent::Claude),
    ] {
        let file = dir.path().join(format!("{name}.args"));
        assert!(!file.exists());
        core.handoff_run(1, 2, client).await.unwrap();
        assert!(
            wait_until(Duration::from_secs(3), || fs::read_to_string(&file)
                .is_ok_and(|s| s.contains(&review.prompt)
                    && s.contains("--mcp")
                    && s.contains(&review.project)
                    && !s.contains("SECRET")))
            .await
        );
    }
}

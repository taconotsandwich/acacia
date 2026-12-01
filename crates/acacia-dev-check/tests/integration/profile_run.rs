use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

use serde_json::Value;

fn write_script(dir: &Path, body_unix: &str, body_windows: &str) -> std::path::PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = body_windows;
        let path = dir.join("script.sh");
        fs::write(&path, format!("#!/bin/sh\n{body_unix}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }
    #[cfg(windows)]
    {
        let _ = body_unix;
        let path = dir.join("script.cmd");
        fs::write(&path, format!("@echo off\r\n{body_windows}")).unwrap();
        path
    }
}

#[test]
fn profile_run_records_samples_summary_json_and_preserves_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let script = write_script(
        dir.path(),
        r#"printf '%s\n' "$@" > "${0%/*}/args"
printf '%s\n' "$ACACIA_PROFILE" > "${0%/*}/env"
until [ "$(grep -c '' "$ACACIA_PROFILE/samples.tsv")" -ge 2 ]; do sleep 0.02; done
exit 4
"#,
        concat!(
            "echo %~1 > \"%~dp0args\"\r\n",
            "echo %~2 >> \"%~dp0args\"\r\n",
            "echo %ACACIA_PROFILE% > \"%~dp0env\"\r\n",
            "ping -n 2 127.0.0.1 >nul\r\n",
            "exit /b 4\r\n",
        ),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"))
        .args(["profile-run", "--root"])
        .arg(dir.path())
        .arg("demo")
        .arg(&script)
        .args(["one", "--profile", "two"])
        .env("ACACIA_PROFILE_INTERVAL", "0.15")
        .env_remove("CARGO_TARGET_DIR")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(4),
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(dir.path().join("args")).unwrap().trim(), "one\ntwo");

    let mut folders = fs::read_dir(dir.path().join("target/acacia-dev/profile"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(folders.len(), 1);
    let profile = folders.pop().unwrap();
    assert!(profile.join("samples.tsv").is_file());
    assert!(profile.join("summary.txt").is_file());
    let summary_json: Value = serde_json::from_str(&fs::read_to_string(profile.join("summary.json")).unwrap()).unwrap();
    assert_eq!(summary_json["schema"], 1);
    assert_eq!(summary_json["recipe"], "demo");
    assert_eq!(summary_json["exit_code"], 4);
    assert_eq!(summary_json["interval_seconds"], 0.15);
    assert!(summary_json["samples"].as_u64().unwrap() >= 1);
}

#[test]
fn profile_run_rejects_invalid_interval() {
    let dir = tempfile::tempdir().unwrap();
    let script = write_script(dir.path(), "exit 0\n", "exit /b 0\r\n");
    let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"))
        .args(["profile-run", "--root"])
        .arg(dir.path())
        .arg("demo")
        .arg(&script)
        .env("ACACIA_PROFILE_INTERVAL", "0")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("ACACIA_PROFILE_INTERVAL"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

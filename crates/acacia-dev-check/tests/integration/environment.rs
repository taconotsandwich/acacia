use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let bin = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("rust-toolchain.toml")).unwrap()).unwrap();
    for (name, version) in [
        (
            "rustc",
            format!("rustc {}", config["toolchain"]["channel"].as_str().unwrap()),
        ),
        (
            "just",
            format!("just {}", acacia_dev_support::dev_tools::PINS.just),
        ),
    ] {
        let path = bin.path().join(name);
        fs::write(&path, format!("#!/bin/sh\nprintf '%s\\n' '{version}'\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    (bin, root)
}

fn command(root: &Path, bin: &Path, needs: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"));
    command
        .current_dir(root)
        .env("PATH", bin)
        .env("RUSTC", bin.join("rustc"))
        .env_remove("ACACIA_VIDEO_SOAK_MEDIA")
        .env_remove("ACACIA_VIDEO_QUALIFICATION_HOST")
        .args(["check", "environment"])
        .args(needs);
    command
}

fn failures(output: &Output) -> Vec<Value> {
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn the_subcommand_checks_unset_empty_and_missing_media_paths_and_accepts_set_values() {
    let (bin, root) = fixture();
    let needs = [
        "env:ACACIA_VIDEO_SOAK_MEDIA",
        "env:ACACIA_VIDEO_QUALIFICATION_HOST",
    ];
    let output = command(&root, bin.path(), &needs).output().unwrap();
    assert!(!output.status.success());
    assert_eq!(failures(&output).len(), 2);
    assert!(failures(&output).iter().all(|failure| {
        failure["reason"]
            .as_str()
            .unwrap()
            .contains("unset or empty")
    }));
    let output = command(&root, bin.path(), &needs)
        .env("ACACIA_VIDEO_SOAK_MEDIA", bin.path().join("missing"))
        .env("ACACIA_VIDEO_QUALIFICATION_HOST", "")
        .output()
        .unwrap();
    let failures = failures(&output);
    assert_eq!(failures.len(), 2);
    assert!(
        failures[0]["reason"]
            .as_str()
            .unwrap()
            .contains("path does not exist")
    );
    let output = command(&root, bin.path(), &needs)
        .env("ACACIA_VIDEO_SOAK_MEDIA", bin.path().join("rustc"))
        .env("ACACIA_VIDEO_QUALIFICATION_HOST", "test host")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[]\n");
}

#[test]
fn the_subcommand_aggregates_missing_tools_and_always_checks_rustc_and_just() {
    let (bin, root) = fixture();
    fs::remove_file(bin.path().join("rustc")).unwrap();
    fs::remove_file(bin.path().join("just")).unwrap();
    let output = command(&root, bin.path(), &["dotnet", "node"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let failures = failures(&output);
    assert_eq!(
        failures
            .iter()
            .map(|failure| failure["need"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["rustc", "just", "dotnet", "node"]
    );
    assert!(
        failures[2]["reason"]
            .as_str()
            .unwrap()
            .contains("global.json")
    );
    assert!(
        failures[2]["fix"]
            .as_str()
            .unwrap()
            .contains("run `just vendor tools`")
    );
}

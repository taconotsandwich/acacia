use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn real_just() -> PathBuf {
    let path = std::env::var_os("PATH").expect("PATH must be set");
    std::env::split_paths(&path)
        .map(|dir| dir.join("just"))
        .find(|candidate| candidate.is_file())
        .expect("just must be on PATH")
}

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

struct ProveHarness {
    dir: tempfile::TempDir,
}

impl ProveHarness {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let just_dir = root.join(".config/just");
        fs::create_dir_all(&just_dir).unwrap();
        let repo_just = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just");
        fs::copy(repo_just.join("prove.just"), just_dir.join("prove.just")).unwrap();
        fs::copy(repo_just.join("local-env"), just_dir.join("local-env")).unwrap();
        fs::write(root.join(".env"), "").unwrap();
        fs::write(
            root.join("justfile"),
            r#"set positional-arguments
host-tiers := "any host"
cross-tiers := "web no-std"

[private]
vendor-ready:
    @true

[private]
local-ready +tools:
    @true

import ".config/just/prove.just"
"#,
        )
        .unwrap();

        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        write_executable(
            &bin.join("just"),
            r#"#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$@" > "$PROVE_STATE/just-args"
"#,
        );
        write_executable(
            &bin.join("cargo"),
            r#"#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$@" > "$PROVE_STATE/cargo-args"
"#,
        );
        Self { dir }
    }

    fn run(&self, args: &[&str]) -> Output {
        let root = self.dir.path();
        let bin = root.join("bin");
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        Command::new(real_just())
            .current_dir(root)
            .arg("--justfile")
            .arg(root.join("justfile"))
            .arg("prove")
            .args(args)
            .env("PATH", path)
            .env("PROVE_STATE", root)
            .env("ACACIA_CHECK_UNIT", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn recorded(&self, file: &str) -> Vec<String> {
        fs::read_to_string(self.dir.path().join(file))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn prove_mutants_forwards_engine_profile_to_acacia_dev_check() {
    let harness = ProveHarness::new();
    let output = harness.run(&["mutants", "diff", "--engine-profile", "2d"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        harness.recorded("cargo-args"),
        [
            "run",
            "--quiet",
            "-p",
            "acacia-dev-check",
            "--locked",
            "--",
            "mutants",
            "--host-tiers",
            "any host",
            "--cross-tiers",
            "web no-std",
            "diff",
            "--engine-profile",
            "2d",
        ]
    );

    let harness = ProveHarness::new();
    let output = harness.run(&["mutants", "package", "acacia-physics2d", "--engine-profile=core"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(harness.recorded("cargo-args").ends_with(&[
        "package".to_owned(),
        "acacia-physics2d".to_owned(),
        "--engine-profile=core".to_owned(),
    ]));
}

#[test]
fn prove_kani_and_miri_forward_engine_profile_to_just_check() {
    let kani_default = ProveHarness::new();
    let output = kani_default.run(&["kani"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        kani_default.recorded("just-args"),
        [
            "check",
            "any",
            "host",
            "--skip-tier",
            "web",
            "--skip-tier",
            "no-std",
            "--step",
            "kani.classification",
        ]
    );

    let kani_scoped = ProveHarness::new();
    let output = kani_scoped.run(&["kani", "--engine-profile", "2d"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        kani_scoped.recorded("just-args"),
        [
            "check",
            "any",
            "host",
            "--skip-tier",
            "web",
            "--skip-tier",
            "no-std",
            "--engine-profile",
            "2d",
            "--step",
            "kani.classification",
        ]
    );

    let miri_scoped = ProveHarness::new();
    let output = miri_scoped.run(&["miri", "--engine-profile=core"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        miri_scoped.recorded("just-args"),
        [
            "check",
            "any",
            "host",
            "--skip-tier",
            "web",
            "--skip-tier",
            "no-std",
            "--engine-profile",
            "core",
            "--step",
            "soundness.miri",
        ]
    );
}

#[test]
fn prove_kani_and_miri_reject_missing_empty_or_unknown_flags() {
    for args in [
        &["kani", "--engine-profile"][..],
        &["kani", "--engine-profile", ""][..],
        &["miri", "--engine-profile="][..],
        &["kani", "--engine-profile", "   "][..],
        &["miri", "--unknown"][..],
    ] {
        let harness = ProveHarness::new();
        let output = harness.run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(harness.recorded("just-args").is_empty(), "{args:?}");
    }
}

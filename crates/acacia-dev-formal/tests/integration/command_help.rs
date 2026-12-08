use std::process::Command;

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    acacia_dev_support::test_support::assert_command_help([vec!["actions"]], |arguments, help| {
        Command::new(env!("CARGO_BIN_EXE_acacia-dev-formal"))
            .current_dir(directory.path())
            .env("PATH", directory.path())
            .args(arguments)
            .args(help)
            .output()
            .unwrap()
    });
}

#[cfg(unix)]
#[test]
fn kani_invocation_computes_positive_group_timeout() {
    use acacia_dev_support::dev_tools::PINS;
    use acacia_dev_support::kani_setup::CBMC_VERSION;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path();
    fs::create_dir(root.join("crates")).unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
    for args in [
        &["init", "--quiet"][..],
        &["config", "user.email", "test@example.com"],
        &["config", "user.name", "Kani Test"],
        &["config", "commit.gpgsign", "false"],
        &["add", "."],
        &["commit", "--quiet", "-m", "init"],
    ] {
        let status = Command::new("git")
            .current_dir(root)
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }

    let version = &PINS.kani_verifier;
    let kani_home = tempfile::tempdir().unwrap();
    let bundle = kani_home.path().join(format!("kani-{version}"));
    fs::create_dir_all(&bundle).unwrap();
    fs::write(bundle.join("toolchain"), b"").unwrap();

    let bin = tempfile::tempdir().unwrap();
    let cargo_bin = bin.path().join("cargo");
    let script = format!(
        concat!(
            "#!/bin/sh\n",
            "if [ \"$1\" = \"install\" ]; then\n",
            "  printf 'kani-verifier v{version}:\\n'\n",
            "  exit 0\n",
            "fi\n",
            "if [ \"$2\" = \"--version\" ]; then\n",
            "  printf 'Kani Rust Verifier {version} (cargo plugin)\\nCBMC {CBMC_VERSION}\\n'\n",
            "  exit 0\n",
            "fi\n",
            "printf 'simulated kani stop\\n' >&2\n",
            "exit 1\n",
        ),
        version = version,
        CBMC_VERSION = CBMC_VERSION,
    );
    fs::write(&cargo_bin, script).unwrap();
    fs::set_permissions(&cargo_bin, fs::Permissions::from_mode(0o755)).unwrap();

    let mut paths = vec![bin.path().to_path_buf()];
    if let Some(existing) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev-formal"))
        .current_dir(root)
        .env("KANI_HOME", kani_home.path())
        .env("PATH", std::env::join_paths(paths).unwrap())
        .arg("kani")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "kani succeeded unexpectedly");
    assert!(stderr.contains("simulated kani stop"), "{stderr}");
}

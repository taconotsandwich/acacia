use std::process::Command;

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [
        vec!["check", "actions"],
        vec!["check"],
        vec!["check", "tiers"],
        vec!["check", "bindgen"],
        vec!["check", "complexity"],
        vec!["check", "deny"],
        vec!["check", "k8s"],
        vec!["check", "line-cap"],
        vec!["check", "machete"],
        vec!["check", "nativeaot"],
        vec!["check", "toolchain"],
        vec!["check", "warnings"],
        vec!["plan"],
        vec!["inspect"],
        vec!["inspect", "core"],
        vec!["bench"],
        vec!["bench", "core"],
        vec!["bench", "list"],
        vec!["bench", "list", "core"],
        vec!["bench", "check"],
        vec!["coverage"],
        vec!["coverage", "--package=acacia-node"],
        vec!["coverage", "-pacacia-node"],
        vec!["packages", "plan"],
        vec!["packages", "plan", "--engine-profile", "2d"],
        vec!["packages"],
        vec!["packages", "sync"],
        vec!["mutants"],
        vec!["mutants", "diff"],
        vec!["mutants", "render"],
        vec!["mutants", "sweep"],
        vec!["bundle"],
        vec!["bundle", "--release"],
        vec!["bundle", "build"],
        vec!["bundle", "build", "core"],
        vec!["bundle", "install"],
        vec!["bundle", "reinstall"],
        vec!["bundle", "uninstall"],
        vec!["bundle", "dev"],
        vec!["bundle", "dev", "install"],
        vec!["bundle", "dev", "use"],
        vec!["bundle", "dev", "list"],
        vec!["bundle", "dev", "uninstall"],
    ] {
        let mut expected = None;
        for help in [&["--help"][..], &["-h"][..], &["--", "--help"][..]] {
            let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
                .current_dir(directory.path())
                .env("PATH", directory.path())
                .args(&arguments)
                .args(help)
                .output()
                .unwrap();

            assert!(
                output.status.success(),
                "{arguments:?} {help:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("just "),
                "{arguments:?} did not show command usage"
            );
            if let Some(expected) = &expected {
                assert_eq!(&output.stdout, expected, "{arguments:?} {help:?}");
            }
            expected = Some(output.stdout);
        }
    }
}

#[test]
fn individual_checks_reject_extra_arguments_before_starting_tools() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [
        vec!["check", "bindgen"],
        vec!["check", "complexity"],
        vec!["check", "k8s"],
        vec!["check", "line-cap"],
        vec!["check", "machete"],
        vec!["check", "nativeaot"],
        vec!["check", "toolchain"],
        vec!["check", "warnings"],
        vec!["bench", "check"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
            .current_dir(directory.path())
            .env("PATH", directory.path())
            .args(&arguments)
            .arg("unexpected")
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "{arguments:?} accepted an extra argument"
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected argument"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn normal_uninstall_works_without_build_tools_and_preserves_development_files() {
    use std::{fs, os::unix::fs::MetadataExt};

    let directory = tempfile::tempdir().unwrap();
    let prefix = directory.path().join("Applications with spaces");
    let invoke = |command: &str| {
        Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
            .current_dir(directory.path())
            .env("PATH", directory.path())
            .args(["bundle", command, "--prefix"])
            .arg(&prefix)
            .output()
            .unwrap()
    };
    let missing = invoke("reinstall");
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("not installed"));
    let app = prefix.join("acacia.app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("fixture"), "normal release").unwrap();
    let identity = fs::metadata(&app).unwrap();
    let receipt = prefix.join(".acacia-application.json");
    fs::write(
        &receipt,
        serde_json::json!({
            "kind": "acacia-application",
            "device": identity.dev(),
            "inode": identity.ino(),
            "desktop": null,
        })
        .to_string(),
    )
    .unwrap();
    let dev = prefix.join("share/acacia/dev-bundles/nightly");
    fs::create_dir_all(&dev).unwrap();
    fs::write(
        dev.join("receipt.json"),
        "preserve development installation",
    )
    .unwrap();
    let result = invoke("uninstall");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!app.exists());
    assert!(!receipt.exists());
    assert_eq!(
        fs::read_to_string(dev.join("receipt.json")).unwrap(),
        "preserve development installation"
    );
    assert!(invoke("uninstall").status.success());
}

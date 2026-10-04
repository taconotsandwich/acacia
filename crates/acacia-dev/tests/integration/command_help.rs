use std::process::Command;

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [
        vec!["check", "actions"],
        vec!["check", "bindgen"],
        vec!["check", "complexity"],
        vec!["check", "line-cap"],
        vec!["check", "nativeaot"],
        vec!["check", "toolchain"],
        vec!["inspect"],
        vec!["inspect", "core"],
        vec!["bench"],
        vec!["bench", "core"],
        vec!["bench", "list"],
        vec!["bench", "list", "core"],
        vec!["bench", "check"],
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

            let context = format!("{arguments:?} {help:?}");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success(),
                "{context}: {}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(stdout.contains("just "), "{context}: {stdout}");
            if let Some(expected) = &expected {
                assert!(
                    output.stdout == *expected,
                    "{context}: help differs from the first spelling:\n{stdout}"
                );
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
        vec!["check", "line-cap"],
        vec!["check", "nativeaot"],
        vec!["check", "toolchain"],
        vec!["bench", "check"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
            .current_dir(directory.path())
            .env("PATH", directory.path())
            .args(&arguments)
            .arg("unexpected")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{arguments:?} succeeded");
        assert!(
            stderr.contains("unexpected argument"),
            "{arguments:?}: {stderr}"
        );
    }
}

#[test]
fn check_names_its_tasks_when_given_none_of_them() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [vec!["check"], vec!["check", "fast"], vec!["check", "tiers"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
            .current_dir(directory.path())
            .env("PATH", directory.path())
            .args(&arguments)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{arguments:?} succeeded");
        assert!(
            stderr.contains(
                "check requires one of <actions|bindgen|complexity|line-cap|nativeaot|toolchain>"
            ),
            "{arguments:?}: {stderr}"
        );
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
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(!missing.status.success(), "reinstall succeeded");
    assert!(stderr.contains("not installed"), "{stderr}");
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
    let again = invoke("uninstall");
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
}

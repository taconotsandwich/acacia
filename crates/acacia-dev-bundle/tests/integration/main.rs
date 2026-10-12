use std::process::Command;

fn bundle(directory: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia-dev-bundle"));
    command.current_dir(directory).env("PATH", directory);
    command
}

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [
        vec![],
        vec!["--release"],
        vec!["build"],
        vec!["build", "core"],
        vec!["install"],
        vec!["reinstall"],
        vec!["uninstall"],
        vec!["dev"],
        vec!["dev", "install"],
        vec!["dev", "use"],
        vec!["dev", "list"],
        vec!["dev", "uninstall"],
    ] {
        let mut expected = None;
        for help in [&["--help"][..], &["-h"][..], &["--", "--help"][..]] {
            let output = bundle(directory.path())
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
fn slot_commands_are_reached_only_through_dev() {
    let directory = tempfile::tempdir().unwrap();
    for command in ["list", "use"] {
        let output = bundle(directory.path())
            .args([command, "--help"])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{command} succeeded");
        assert!(
            stderr.contains(&format!("unknown bundle command '{command}'")),
            "{command}: {stderr}"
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
        bundle(directory.path())
            .args([command, "--prefix"])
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

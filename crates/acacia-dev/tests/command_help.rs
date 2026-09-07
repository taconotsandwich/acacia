use std::process::Command;

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [
        vec!["actions"],
        vec!["check"],
        vec!["plan"],
        vec!["inspect"],
        vec!["inspect", "core"],
        vec!["bench"],
        vec!["bench", "core"],
        vec!["bench-list"],
        vec!["bench-list", "core"],
        vec!["coverage"],
        vec!["coverage", "--package=acacia-node"],
        vec!["coverage", "-pacacia-node"],
        vec!["editor-build-plan"],
        vec!["editor-build-plan", "--engine-profile", "2d"],
        vec!["engine-package-report"],
        vec!["engine-package-sync"],
        vec!["bundle"],
        vec!["bundle", "--release"],
        vec!["bundle", "build"],
        vec!["bundle", "build", "core"],
        vec!["bundle", "install"],
        vec!["bundle", "use"],
        vec!["bundle", "list"],
        vec!["bundle", "uninstall"],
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

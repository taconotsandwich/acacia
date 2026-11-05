use std::process::Command;

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    acacia_dev_support::test_support::assert_command_help(
        [
            vec!["check", "actions"],
            vec!["check", "complexity"],
            vec!["check", "toolchain"],
            vec!["inspect"],
            vec!["inspect", "core"],
            vec!["packages", "plan"],
            vec!["packages", "plan", "--engine-profile", "2d"],
            vec!["packages"],
            vec!["packages", "sync"],
            vec!["mutants"],
            vec!["mutants", "diff"],
            vec!["mutants", "render"],
            vec!["mutants", "sweep"],
        ],
        |arguments, help| {
            Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
                .current_dir(directory.path())
                .env("PATH", directory.path())
                .args(arguments)
                .args(help)
                .output()
                .unwrap()
        },
    );
}

#[test]
fn individual_checks_reject_extra_arguments_before_starting_tools() {
    let directory = tempfile::tempdir().unwrap();
    for arguments in [vec!["check", "complexity"], vec!["check", "toolchain"]] {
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
            stderr.contains("check requires one of <actions|complexity|toolchain>"),
            "{arguments:?}: {stderr}"
        );
    }
}

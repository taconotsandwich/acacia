use std::process::Command;

pub(super) fn benchmark_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia-bench"));
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(|name| name.starts_with("ACACIA_")) {
            command.env_remove(name);
        }
    }
    command
}

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    acacia_dev_support::test_support::assert_command_help(
        [
            vec![],
            vec!["build"],
            vec!["smoke"],
            vec!["list"],
            vec!["run"],
            vec!["show"],
            vec!["functions"],
            vec!["compare"],
            vec!["record"],
            vec!["gate"],
            vec!["check"],
        ],
        |arguments, help| {
            benchmark_command()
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
fn check_rejects_extra_arguments_before_starting_tools() {
    let directory = tempfile::tempdir().unwrap();
    let output = benchmark_command()
        .current_dir(directory.path())
        .env("PATH", directory.path())
        .args(["check", "unexpected"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "check succeeded");
    assert!(stderr.contains("unexpected argument"), "{stderr}");
}

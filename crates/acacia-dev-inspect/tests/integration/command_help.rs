use std::process::Command;

#[test]
fn command_help_works_without_a_workspace_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    acacia_dev_support::test_support::assert_command_help(
        [vec![], vec!["core"]],
        |arguments, help| {
            Command::new(env!("CARGO_BIN_EXE_acacia-dev-inspect"))
                .current_dir(directory.path())
                .env("PATH", directory.path())
                .args(arguments)
                .args(help)
                .output()
                .unwrap()
        },
    );
}

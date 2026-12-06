//! The `acacia-build` binary's exit status and messages.

use std::process::Command;

#[test]
fn a_missing_project_fails_the_command_and_names_it_on_stderr() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("Missing.csproj");
    let output = Command::new(env!("CARGO_BIN_EXE_acacia-build"))
        .current_dir(directory.path())
        .args(["native-aot", "--project"])
        .arg(&missing)
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("NativeAOT build failed: project file not found"),
        "{stderr}"
    );
    assert!(stderr.contains("Missing.csproj"), "{stderr}");
    assert!(output.stdout.is_empty());
}

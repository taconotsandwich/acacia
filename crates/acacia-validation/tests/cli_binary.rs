#![forbid(unsafe_code)]

use std::process::Command;

#[test]
fn validation_binary_executes_cli_entry_point() {
    let version = Command::new(env!("CARGO_BIN_EXE_validation"))
        .arg("--version")
        .output()
        .expect("run validation --version");
    assert!(version.status.success());
    let stdout = String::from_utf8_lossy(&version.stdout);
    assert!(stdout.contains("validation"), "unexpected stdout: {stdout}");

    let invalid = Command::new(env!("CARGO_BIN_EXE_validation"))
        .output()
        .expect("run validation without subcommand");
    assert_eq!(invalid.status.code(), Some(2));
}

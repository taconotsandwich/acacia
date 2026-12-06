//! The `acacia-build` binary's exit status and messages.

use std::path::Path;
use std::process::Command;

#[test]
fn a_missing_project_fails_the_command_and_names_it_on_stderr() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("Missing.csproj");
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let target_dir = directory.path().join("build");
    let output = Command::new("cargo")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR")
        .args(["run", "--locked", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .args(["--bin", "acacia-build", "--target-dir"])
        .arg(&target_dir)
        .args(["--", "native-aot", "--project"])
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

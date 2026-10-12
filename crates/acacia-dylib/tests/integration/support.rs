use std::path::{Path, PathBuf};

pub(crate) fn build_fixture(name: &str) -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("acacia-dylib must live under crates/");
    let fixture_dir = manifest_dir.join("tests").join("fixtures").join(name);
    let workspace_target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                workspace.join(path)
            }
        }
        None => workspace.join("target"),
    };
    let shared_target = workspace_target.join("fixture-plugins");

    let cargo = env!("CARGO");
    let output = std::process::Command::new(cargo)
        .args(["build", "--locked"])
        .current_dir(&fixture_dir)
        .env("CARGO_TARGET_DIR", &shared_target)
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("failed to run cargo build");

    assert!(
        output.status.success(),
        "cargo build failed for fixture `{}`:\nstdout: {}\nstderr: {}",
        name,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    shared_target
        .join("debug")
        .join(acacia_dylib::dylib_filename(name))
}

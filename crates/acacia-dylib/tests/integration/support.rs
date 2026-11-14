use std::path::{Path, PathBuf};

/// Compile the C fixture against the public header into `directory`. Symbols stay
/// hidden unless the header's export macro makes them public.
pub(crate) fn build_c_fixture(directory: &Path) -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let library = directory.join(acacia_dylib::dylib_filename("c_plugin"));
    // On Windows, MinGW GCC, the `windows-gnu` target's own C compiler. A DLL
    // with any `dllexport` symbol exports only those.
    let (compiler, flags) = if cfg!(windows) {
        ("gcc", ["-shared", "-static-libgcc"].as_slice())
    } else {
        ("cc", ["-shared", "-fPIC", "-fvisibility=hidden"].as_slice())
    };
    let output = std::process::Command::new(compiler)
        .args(flags)
        .args(["-Wall", "-Wextra", "-Werror", "-I"])
        .arg(manifest_dir.join("include"))
        .arg(manifest_dir.join("tests/fixtures/c-plugin/c_plugin.c"))
        .arg("-o")
        .arg(&library)
        .output()
        .unwrap_or_else(|error| panic!("failed to run {compiler}: {error}"));
    assert!(
        output.status.success(),
        "{compiler} failed for the C fixture:\n{}",
        String::from_utf8_lossy(&output.stderr),
    );
    library
}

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

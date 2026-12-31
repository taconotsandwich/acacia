use std::path::Path;
use std::process::Command;

/// Compiles `build.rs` and returns the cargo directives it prints when run for
/// `target_os` and `target_env`.
fn build_script_directives(directory: &Path, target_os: &str, target_env: &str) -> Vec<String> {
    let binary = directory.join(if cfg!(windows) {
        "build-script.exe"
    } else {
        "build-script"
    });
    if !binary.exists() {
        let output = Command::new("rustc")
            .args(["--edition=2024", "--crate-name", "build_script"])
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/build.rs"))
            .arg("-o")
            .arg(&binary)
            .output()
            .expect("run rustc");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    let out_dir = directory.join(format!("out-{target_os}-{target_env}"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let output = Command::new(&binary)
        .env("CARGO_CFG_TARGET_OS", target_os)
        .env("CARGO_CFG_TARGET_ENV", target_env)
        .env("OUT_DIR", &out_dir)
        .env_remove("ACACIA_SHADER_LIBRARY_PATH")
        .output()
        .expect("run the build script");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout)
        .expect("build script output is UTF-8")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn windows_runtime_uses_gnu_export_all_for_the_complete_ffi_surface() {
    let directory = tempfile::tempdir().unwrap();

    let gnu = build_script_directives(directory.path(), "windows", "gnu");
    assert!(
        gnu.iter()
            .any(|line| line == "cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-all-symbols"),
        "{gnu:?}"
    );
    let exports = directory.path().join("out-windows-gnu/exports.ver");
    let filter = [
        "cargo:rustc-link-arg-bin=acacia-runtime=-Xlinker".to_owned(),
        format!(
            "cargo:rustc-link-arg-bin=acacia-runtime=--version-script={}",
            exports.display()
        ),
    ];
    assert!(gnu.windows(2).any(|pair| pair == filter), "{gnu:?}");
    assert_eq!(std::fs::read_to_string(exports).unwrap(), "{ local: _R*; _Z*; };\n");
    assert!(
        gnu.iter()
            .any(|line| line == "cargo:rustc-link-arg=-Wl,--no-gc-sections"),
        "{gnu:?}"
    );

    let msvc = build_script_directives(directory.path(), "windows", "msvc");
    assert!(
        !msvc
            .iter()
            .any(|line| line.contains("--export-all-symbols") || line.contains("/EXPORT:")),
        "MSVC entry points carry their own export directives: {msvc:?}"
    );
    assert!(
        msvc.iter().all(|line| !line.starts_with("cargo:rustc-link-arg")),
        "{msvc:?}"
    );
}

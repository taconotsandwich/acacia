use super::*;
use acacia_asset::RuntimeRole;
use std::{fs, process::Command, time::SystemTime};

fn fixture_engine(root: &Path, output: &str) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"runtime-cache-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
    )
    .unwrap();
    let source = root.join("src/main.rs");
    fs::write(&source, format!("fn main() {{ println!(\"{output}\"); }}\n")).unwrap();
    let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    fs::File::options()
        .write(true)
        .open(source)
        .unwrap()
        .set_modified(old)
        .unwrap();
}

fn build_and_run(engine: &Path, cache_root: &Path) -> String {
    let target_dir = engine_source_cache(cache_root, engine).unwrap();
    // The per-engine target dir must hold the intermediates too: an inherited
    // build dir would share them between engine checkouts.
    let build = Command::new("cargo")
        .current_dir(engine)
        .args(["build", "--offline", "--quiet", "--target-dir"])
        .arg(&target_dir)
        .env_remove("CARGO_BUILD_BUILD_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "fixture build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let executable = target_dir
        .join("debug")
        .join(format!("runtime-cache-fixture{}", std::env::consts::EXE_SUFFIX));
    let run = Command::new(executable).output().unwrap();
    assert!(run.status.success());
    String::from_utf8(run.stdout).unwrap()
}

#[test]
fn engine_checkout_switch_does_not_reuse_newer_runtime_from_another_source_root() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first-engine");
    let second = dir.path().join("second-engine");
    fixture_engine(&first, "first runtime");
    fixture_engine(&second, "second runtime");
    let cache_root = dir.path().join("runtime");
    fs::create_dir_all(&cache_root).unwrap();
    let legacy_artifact = cache_root.join("legacy-runtime");
    fs::write(&legacy_artifact, "legacy output").unwrap();

    assert_eq!(build_and_run(&first, &cache_root), "first runtime\n");
    assert_eq!(build_and_run(&second, &cache_root), "second runtime\n");
    assert_eq!(build_and_run(&first, &cache_root), "first runtime\n");
    assert_eq!(fs::read_to_string(legacy_artifact).unwrap(), "legacy output");
}

#[cfg(unix)]
#[test]
fn canonical_engine_alias_reuses_the_existing_runtime_cache() {
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("engine");
    fixture_engine(&engine, "same runtime");
    let cache_root = dir.path().join("runtime");
    assert_eq!(build_and_run(&engine, &cache_root), "same runtime\n");
    let alias = dir.path().join("engine-alias");
    std::os::unix::fs::symlink(&engine, &alias).unwrap();
    let cached_executable = engine_source_cache(&cache_root, &alias)
        .unwrap()
        .join("debug/runtime-cache-fixture");
    let run = Command::new(cached_executable).output().unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, b"same runtime\n");
}

#[test]
fn runtime_build_scripts_use_shared_intermediates_with_deep_project_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'runtime-cache-fixture'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let ctx = crate::build::BuildContext::new(
        &project,
        crate::platform::BuildProfile::Dev,
        crate::platform::TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let host = project.join("a-project-with-a-deep-runtime-host-output-directory");
    fixture_engine(&host, "native runtime");
    fs::write(
        host.join("build.rs"),
        r#"fn main() {
    println!("cargo:rerun-if-env-changed=ACACIA_RUNTIME_BUILD_PATH_REPORT");
    std::fs::write(
        std::env::var_os("ACACIA_RUNTIME_BUILD_PATH_REPORT").unwrap(),
        std::env::var_os("OUT_DIR").unwrap().to_string_lossy().as_bytes(),
    ).unwrap();
}
"#,
    )
    .unwrap();
    let target = engine_source_cache(&host.join("target"), &acacia_paths::engine_source_root()).unwrap();
    let report = project.join("observed-build-script-directory");
    let mut command = Command::new("cargo");
    command
        .current_dir(&host)
        .args(["build", "--offline", "--quiet", "--target-dir"])
        .arg(&target)
        .env("ACACIA_RUNTIME_BUILD_PATH_REPORT", &report)
        .env_remove("CARGO_BUILD_TARGET");
    let shared = configure_shared_host_build(&ctx, &host, None, &mut command).unwrap();
    let output = ctx.run_command(&mut command, "build deep runtime fixture").unwrap();
    assert!(
        output.status.success(),
        "deep runtime build failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let intermediate = dunce::canonicalize(fs::read_to_string(report).unwrap()).unwrap();
    assert!(intermediate.starts_with(dunce::canonicalize(shared.path()).unwrap()));
    assert!(!intermediate.starts_with(dunce::canonicalize(&project).unwrap()));
    let artifact = target
        .join("debug")
        .join(format!("runtime-cache-fixture{}", std::env::consts::EXE_SUFFIX));
    let run = Command::new(artifact).output().unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, b"native runtime\n");
}

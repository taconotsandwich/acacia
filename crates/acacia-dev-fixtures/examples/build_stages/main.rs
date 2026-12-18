//! Measures minimal project build stage timings (`resolve`, `compile`, `stage`,
//! and `bundle`) using real Acacia manifest, node, staging, and bundling APIs.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use acacia_asset::{ProjectImportStore, RuntimeRole};
use acacia_benchmark_support::{record_measurement, set_case};
use acacia_build::{BuildContext, BuildProfile, TargetPlatform};
use acacia_dev_fixtures::bench_project::{
    SAMPLE_CORE_REL, copy_clean_project_tree, validate_project_layout, workspace_root,
};
use acacia_node::binary::write::write_binary;
use acacia_node::parse_node_file;
use acacia_project::bundle_staging::{
    StagedDestinations, reserve_destination, reserve_tree, stage_native_libraries, stage_resources,
};
use acacia_project::manifest::ProjectManifest;
use serde::{Deserialize, Serialize};

const HOST_CRATE_NAME: &str = "acacia-stage-fixture";
#[cfg_attr(test, allow(dead_code))]
static COMPILE_NONCE: AtomicU64 = AtomicU64::new(1);

#[cfg_attr(test, allow(dead_code))]
#[derive(Debug, Deserialize, Serialize)]
struct PreparedBuildStages {
    project_subdir: String,
    target_subdir: String,
    host_lock: String,
    core_crate: PathBuf,
}

#[cfg_attr(test, allow(dead_code))]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct StageTimings {
    total_ns: u128,
    resolve_ns: u128,
    compile_ns: u128,
    stage_ns: u128,
    bundle_ns: u128,
}

#[cfg(not(test))]
fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [action, root, destination] if action == "prepare" => prepare(Path::new(root), Path::new(destination)),
        [action, destination] if action == "run" => run(Path::new(destination)),
        [flag] if flag == "--check" => check_workspace(),
        _ => Err("expected prepare ROOT DEST, run DEST, or --check".to_string()),
    };
    acacia_dev_support::task_exit(result)
}

#[cfg(test)]
#[allow(dead_code)]
fn main() -> ExitCode {
    ExitCode::SUCCESS
}

#[cfg_attr(test, allow(dead_code))]
fn prepare(root: &Path, destination: &Path) -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        return Err("build-stages fixture preparation is forbidden during measurement".to_string());
    }
    let source = root.join(SAMPLE_CORE_REL);
    validate_project_layout(&source).map_err(|error| error.to_string())?;
    let core_crate = root.join("crates/acacia-core");
    let core_crate = fs::canonicalize(&core_crate).unwrap_or(core_crate);
    if !core_crate.join("Cargo.toml").is_file() {
        return Err(format!("acacia-core crate missing at {}", core_crate.display()));
    }
    let workspace_lock = root.join("Cargo.lock");
    if !workspace_lock.is_file() {
        return Err(format!("workspace Cargo.lock missing at {}", workspace_lock.display()));
    }

    let staged_project = destination.join("sample-core");
    if staged_project.exists() {
        fs::remove_dir_all(&staged_project)
            .map_err(|err| format!("clean staged project {}: {err}", staged_project.display()))?;
    }
    copy_clean_project_tree(&source, &staged_project).map_err(|error| error.to_string())?;

    let warm_host = destination.join("warm-host");
    let cargo_target = destination.join("cargo-target");
    write_stage_host_crate(&warm_host, &core_crate, &workspace_lock, 0)?;
    run_stage_host_build(&warm_host.join("Cargo.toml"), &cargo_target, false)?;
    let host_lock_dest = destination.join("stage-host.lock");
    fs::copy(warm_host.join("Cargo.lock"), &host_lock_dest)
        .map_err(|err| format!("save prepared stage-host lockfile {}: {err}", host_lock_dest.display()))?;
    fs::remove_dir_all(&warm_host)
        .map_err(|err| format!("remove temporary warm host {}: {err}", warm_host.display()))?;

    let prepared = PreparedBuildStages {
        project_subdir: "sample-core".to_string(),
        target_subdir: "cargo-target".to_string(),
        host_lock: "stage-host.lock".to_string(),
        core_crate,
    };
    let prepared_path = destination.join("prepared.json");
    let bytes = serde_json::to_vec_pretty(&prepared)
        .map_err(|err| format!("serialize prepared build-stages {}: {err}", prepared_path.display()))?;
    fs::write(&prepared_path, bytes)
        .map_err(|err| format!("write prepared build-stages {}: {err}", prepared_path.display()))?;
    Ok(())
}

#[cfg_attr(test, allow(dead_code))]
fn run(destination: &Path) -> Result<(), String> {
    let prepared = read_prepared(destination)?;
    let prepared_project = destination.join(&prepared.project_subdir);
    let cargo_target = destination.join(&prepared.target_subdir);
    let host_lock = destination.join(&prepared.host_lock);
    validate_project_layout(&prepared_project).map_err(|error| error.to_string())?;
    if !cargo_target.is_dir() {
        return Err(format!("prepared cargo target missing at {}", cargo_target.display()));
    }
    if !host_lock.is_file() {
        return Err(format!("prepared host Cargo.lock missing at {}", host_lock.display()));
    }

    let scratch = tempfile::tempdir().map_err(|err| format!("create temporary build workspace: {err}"))?;
    let work_project = scratch.path().join("sample-core");
    copy_clean_project_tree(&prepared_project, &work_project).map_err(|error| error.to_string())?;

    let host_dir = scratch.path().join("stage-host");
    let nonce = COMPILE_NONCE.fetch_add(1, Ordering::Relaxed);
    write_stage_host_crate(&host_dir, &prepared.core_crate, &host_lock, nonce)?;

    let timings = measure_build_stages(&work_project, &host_dir.join("Cargo.toml"), &cargo_target)?;

    set_case("build.stages.minimal");
    record_measurement("nanoseconds", timings.total_ns as f64);
    set_case("build.stages.minimal.resolve");
    record_measurement("nanoseconds", timings.resolve_ns as f64);
    set_case("build.stages.minimal.compile");
    record_measurement("nanoseconds", timings.compile_ns as f64);
    set_case("build.stages.minimal.stage");
    record_measurement("nanoseconds", timings.stage_ns as f64);
    set_case("build.stages.minimal.bundle");
    record_measurement("nanoseconds", timings.bundle_ns as f64);
    Ok(())
}

#[cfg(not(test))]
fn check_workspace() -> Result<(), String> {
    let root = workspace_root().map_err(|error| error.to_string())?;
    let source = root.join(SAMPLE_CORE_REL);
    validate_project_layout(&source).map_err(|error| error.to_string())?;
    let manifest = ProjectManifest::load(&source).map_err(|err| format!("load sample manifest: {err}"))?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| format!("resolve sample engine packages: {err}"))?;
    println!(
        "build-stages check ok: project={} packages={}",
        manifest.project.name,
        packages.enabled().len()
    );
    Ok(())
}

#[cfg_attr(test, allow(dead_code))]
fn read_prepared(destination: &Path) -> Result<PreparedBuildStages, String> {
    let path = destination.join("prepared.json");
    let bytes = fs::read(&path).map_err(|err| format!("read {}: {err}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|err| format!("parse {}: {err}", path.display()))
}

fn write_stage_host_crate(host_dir: &Path, core_crate: &Path, workspace_lock: &Path, nonce: u64) -> Result<(), String> {
    let src_dir = host_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|err| format!("create host src {}: {err}", src_dir.display()))?;
    let manifest = format!(
        "[package]\nname = \"{HOST_CRATE_NAME}\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n\
         [workspace]\n\n[dependencies]\nacacia-core = {{ path = \"{}\" }}\n",
        core_crate
            .display()
            .to_string()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
    );
    fs::write(host_dir.join("Cargo.toml"), manifest).map_err(|err| format!("write host Cargo.toml: {err}"))?;
    fs::copy(workspace_lock, host_dir.join("Cargo.lock")).map_err(|err| format!("copy Cargo.lock: {err}"))?;
    let main_rs = format!(
        "fn main() {{\n    let id = acacia_core::AssetId::from_stable_name(\"stage-fixture-{nonce}\");\n    \
         println!(\"{{id:?}}\");\n}}\n"
    );
    fs::write(src_dir.join("main.rs"), main_rs).map_err(|err| format!("write host main.rs: {err}"))?;
    Ok(())
}

#[cfg_attr(test, allow(dead_code))]
fn run_stage_host_build(manifest_path: &Path, cargo_target: &Path, locked: bool) -> Result<PathBuf, String> {
    let mut command = Command::new("cargo");
    command.args(["build", "--offline"]);
    if locked {
        command.arg("--locked");
    }
    command
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--target-dir")
        .arg(cargo_target)
        .env_remove("CARGO_BUILD_TARGET")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = command
        .output()
        .map_err(|err| format!("run cargo build for {}: {err}", manifest_path.display()))?;
    if !output.status.success() {
        return Err(format!(
            "cargo build failed for {}: {}",
            manifest_path.display(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let built_exe = cargo_target
        .join("debug")
        .join(format!("{HOST_CRATE_NAME}{}", std::env::consts::EXE_SUFFIX));
    if !built_exe.is_file() {
        return Err(format!("compiled stage host missing at {}", built_exe.display()));
    }
    Ok(built_exe)
}

#[cfg_attr(test, allow(dead_code))]
fn measure_build_stages(
    work_project: &Path,
    host_manifest: &Path,
    cargo_target: &Path,
) -> Result<StageTimings, String> {
    let total_start = Instant::now();

    let resolve_start = Instant::now();
    let manifest = ProjectManifest::load(work_project).map_err(|err| format!("load project manifest: {err}"))?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| format!("resolve engine packages: {err}"))?;
    if packages.enabled().is_empty() {
        return Err("resolved engine packages unexpectedly empty".to_string());
    }
    let target = TargetPlatform::detect_host();
    let context = BuildContext::new(work_project, BuildProfile::Dev, target, RuntimeRole::Client, None)
        .map_err(|err| format!("create build context: {err}"))?;
    let _store = ProjectImportStore::open(work_project).map_err(|err| format!("open import store: {err}"))?;
    let resolve_ns = resolve_start.elapsed().as_nanos();

    let compile_start = Instant::now();
    let built_exe = run_stage_host_build(host_manifest, cargo_target, true)?;
    let compile_ns = compile_start.elapsed().as_nanos();

    let stage_start = Instant::now();
    let staged_dir = context.build_dir.join("staged");
    let staged_data = staged_dir.join("data");
    let staged_worlds = staged_data.join("worlds");
    fs::create_dir_all(&staged_worlds)
        .map_err(|err| format!("create staged worlds dir {}: {err}", staged_worlds.display()))?;
    let app_name = &manifest.project.name;
    let staged_exe = staged_dir.join(format!("{app_name}{}", std::env::consts::EXE_SUFFIX));
    fs::copy(&built_exe, &staged_exe).map_err(|err| format!("copy staged executable: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged_exe, fs::Permissions::from_mode(0o755))
            .map_err(|err| format!("set executable permissions on {}: {err}", staged_exe.display()))?;
    }
    let world_src = fs::read_to_string(work_project.join("assets/worlds/main.acacia"))
        .map_err(|err| format!("read world asset: {err}"))?;
    let node_file = parse_node_file(&world_src).map_err(|err| format!("parse world node file: {err}"))?;
    let packed_world = write_binary(&node_file).map_err(|err| format!("pack world binary: {err}"))?;
    fs::write(staged_worlds.join("main.bin"), packed_world)
        .map_err(|err| format!("write staged world binary: {err}"))?;
    let mut destinations = StagedDestinations::new(target.package_token());
    reserve_destination(&mut destinations, &staged_exe, "staged executable")
        .map_err(|err| format!("reserve staged executable: {err}"))?;
    reserve_tree(&mut destinations, &staged_data, "staged runtime data")
        .map_err(|err| format!("reserve staged data tree: {err}"))?;
    stage_native_libraries(
        work_project,
        &manifest.bundle,
        target.package_token(),
        &staged_dir.join("lib"),
        &mut destinations,
    )
    .map_err(|err| format!("stage native libraries: {err}"))?;
    stage_resources(
        work_project,
        &manifest.bundle,
        target.package_token(),
        &staged_data,
        &mut destinations,
    )
    .map_err(|err| format!("stage bundle resources: {err}"))?;
    let stage_ns = stage_start.elapsed().as_nanos();

    let bundle_start = Instant::now();
    let bundle_dir = context.build_dir.join("bundle");
    let bundled = run_platform_bundle(&bundle_dir, app_name, &staged_exe)?;
    if !bundled.exists() {
        return Err(format!("expected bundled output at {}", bundled.display()));
    }
    let bundle_ns = bundle_start.elapsed().as_nanos();
    let total_ns = total_start.elapsed().as_nanos();

    Ok(StageTimings {
        total_ns,
        resolve_ns,
        compile_ns,
        stage_ns,
        bundle_ns,
    })
}

#[cfg(target_os = "macos")]
fn run_platform_bundle(bundle_dir: &Path, app_name: &str, staged_exe: &Path) -> Result<PathBuf, String> {
    acacia_build::bundle::bundle_macos(bundle_dir, app_name, staged_exe, None, None, None, &|| false)
        .map_err(|err| format!("bundle macOS app: {err}"))?;
    Ok(bundle_dir.join(format!("{app_name}.app")))
}

#[cfg(target_os = "linux")]
fn run_platform_bundle(bundle_dir: &Path, app_name: &str, staged_exe: &Path) -> Result<PathBuf, String> {
    acacia_build::bundle::bundle_linux(bundle_dir, app_name, staged_exe, None)
        .map_err(|err| format!("bundle Linux app: {err}"))?;
    Ok(bundle_dir.join(app_name))
}

#[cfg(target_os = "windows")]
fn run_platform_bundle(bundle_dir: &Path, app_name: &str, staged_exe: &Path) -> Result<PathBuf, String> {
    acacia_build::bundle::bundle_windows(bundle_dir, app_name, staged_exe, None, &|| false)
        .map_err(|err| format!("bundle Windows app: {err}"))?;
    Ok(bundle_dir.join(app_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_stage_host_crate_creates_valid_manifest_and_source() {
        let scratch = tempfile::tempdir().unwrap();
        let core = scratch.path().join("crates/acacia-core");
        fs::create_dir_all(&core).unwrap();
        let lock = scratch.path().join("Cargo.lock");
        fs::write(&lock, "version = 4\n").unwrap();
        let host = scratch.path().join("host");

        write_stage_host_crate(&host, &core, &lock, 42).unwrap();
        let toml = fs::read_to_string(host.join("Cargo.toml")).unwrap();
        assert!(toml.contains("acacia-stage-fixture"));
        assert!(toml.contains("[workspace]"));
        let src = fs::read_to_string(host.join("src/main.rs")).unwrap();
        assert!(src.contains("stage-fixture-42"));
    }

    #[test]
    fn resolve_and_stage_steps_work_on_sample_core_copy() {
        let root = workspace_root().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let project = scratch.path().join("sample-core");
        copy_clean_project_tree(&root.join(SAMPLE_CORE_REL), &project).unwrap();

        let manifest = ProjectManifest::load(&project).unwrap();
        let packages = manifest.resolve_engine_packages().unwrap();
        assert!(!packages.enabled().is_empty());

        let target = TargetPlatform::detect_host();
        let context = BuildContext::new(&project, BuildProfile::Dev, target, RuntimeRole::Client, None).unwrap();
        let world_src = fs::read_to_string(project.join("assets/worlds/main.acacia")).unwrap();
        let node = parse_node_file(&world_src).unwrap();
        let packed = write_binary(&node).unwrap();
        assert!(!packed.is_empty());

        let staged_exe = context.build_dir.join("staged").join("sample-core");
        fs::create_dir_all(staged_exe.parent().unwrap()).unwrap();
        fs::write(&staged_exe, b"#!/bin/sh\n").unwrap();
        let bundle_dir = context.build_dir.join("bundle");
        let bundled = run_platform_bundle(&bundle_dir, &manifest.project.name, &staged_exe).unwrap();
        assert!(bundled.exists());
    }
}

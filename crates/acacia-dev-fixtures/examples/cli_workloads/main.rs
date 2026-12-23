//! Measures minimal `acacia` CLI workloads (`check`, `doctor --json`, and cold
//! headless editor snapshot query) using an isolated prepared binary and copy
//! of `samples/sample-core`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

use acacia_benchmark_support::{record_measurement, set_case};
use acacia_dev_fixtures::bench_project::{
    SAMPLE_CORE_REL, copy_clean_project_tree, validate_project_layout, workspace_root,
};
use acacia_dev_support::cargo_target::cargo_target_dir;
use acacia_native_libs::{needed_libraries, pinned_library_dirs, stage_libraries};
use acacia_paths::install::{Bundle, InstallLayout, Tool};
use acacia_scripting_build::ensure_pinned_dotnet_sdk;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const WORKER_ENV: &str = "ACACIA_IMPORT_FIXTURE_WORKER_PATH";
const EDITOR_DOTNET_DIR_ENV: &str = "ACACIA_EDITOR_DOTNET_DIR";

#[derive(Debug, Deserialize, Serialize)]
struct PreparedCliWorkloads {
    bin_subdir: String,
    dotnet_subdir: String,
    project_subdir: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct CliMetrics {
    check_ns: u128,
    doctor_ns: u128,
    headless_query_ns: u128,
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
        return Err("CLI fixture preparation is forbidden during measurement".to_string());
    }
    let sample_source = root.join(SAMPLE_CORE_REL);
    validate_project_layout(&sample_source).map_err(|error| error.to_string())?;
    let worker_source = resolve_worker_source()?;

    let built_acacia = build_acacia_cli_binary(root)?;
    let mut search_dirs = pinned_library_dirs(std::env::var_os("LD_LIBRARY_PATH").as_deref());
    if let Some(InstallLayout::Bundle(worker_bundle)) = InstallLayout::of_executable(&worker_source) {
        let worker_libs = worker_bundle.native_libs_dir();
        if worker_libs.is_dir() && !search_dirs.contains(&worker_libs) {
            search_dirs.push(worker_libs);
        }
    }
    stage_cli_bundle(destination, &built_acacia, &worker_source, &search_dirs)?;

    let dotnet_dir = destination.join("dotnet");
    prepare_managed_editor_dotnet(root, &dotnet_dir)?;

    let staged_project = destination.join("sample-core");
    if staged_project.exists() {
        fs::remove_dir_all(&staged_project)
            .map_err(|err| format!("clean staged project {}: {err}", staged_project.display()))?;
    }
    copy_clean_project_tree(&sample_source, &staged_project).map_err(|error| error.to_string())?;

    let prepared = PreparedCliWorkloads {
        bin_subdir: "bin".to_string(),
        dotnet_subdir: "dotnet".to_string(),
        project_subdir: "sample-core".to_string(),
    };
    let prepared_path = destination.join("prepared.json");
    let bytes = serde_json::to_vec_pretty(&prepared)
        .map_err(|err| format!("serialize prepared CLI fixture {}: {err}", prepared_path.display()))?;
    fs::write(&prepared_path, bytes)
        .map_err(|err| format!("write prepared CLI fixture {}: {err}", prepared_path.display()))?;
    Ok(())
}

#[cfg_attr(test, allow(dead_code))]
fn run(destination: &Path) -> Result<(), String> {
    let (acacia_bin, dotnet_dir, prepared_project) = resolve_prepared_paths(destination)?;
    let metrics = measure_cli_workloads(&acacia_bin, &dotnet_dir, &prepared_project)?;

    set_case("cli.check.minimal");
    record_measurement("nanoseconds", metrics.check_ns as f64);
    set_case("cli.doctor.json");
    record_measurement("nanoseconds", metrics.doctor_ns as f64);
    set_case("cli.editor.headless-query");
    record_measurement("nanoseconds", metrics.headless_query_ns as f64);
    Ok(())
}

#[cfg(not(test))]
fn check_workspace() -> Result<(), String> {
    let root = workspace_root().map_err(|error| error.to_string())?;
    let source = root.join(SAMPLE_CORE_REL);
    validate_project_layout(&source).map_err(|error| error.to_string())?;
    println!("cli-workloads check ok: source={}", source.display());
    Ok(())
}

fn binary_name(stem: &str) -> String {
    format!("{stem}{}", std::env::consts::EXE_SUFFIX)
}

fn stage_cli_bundle(
    destination: &Path,
    cli_source: &Path,
    worker_source: &Path,
    search_dirs: &[PathBuf],
) -> Result<(), String> {
    let bundle = Bundle::prefix(destination.to_path_buf());
    let cli_dest = bundle.tool(Tool::Cli);
    let worker_dest = bundle.tool(Tool::ImportWorker);
    let bin_dir = cli_dest
        .parent()
        .ok_or_else(|| format!("bundle tool path has no parent: {}", cli_dest.display()))?;
    fs::create_dir_all(bin_dir).map_err(|err| format!("create bin directory {}: {err}", bin_dir.display()))?;

    copy_executable(cli_source, &cli_dest)?;
    copy_executable(worker_source, &worker_dest)?;
    let libs = needed_libraries(&[cli_dest, worker_dest], search_dirs)
        .map_err(|err| format!("collect native libraries for CLI workload fixture: {err}"))?;
    stage_libraries(&libs, &bundle.native_libs_dir())
        .map_err(|err| format!("stage native libraries for CLI workload fixture: {err}"))
}

#[cfg_attr(test, allow(dead_code))]
fn build_acacia_cli_binary(root: &Path) -> Result<PathBuf, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args([
            "build",
            "--locked",
            "--offline",
            "--release",
            "-p",
            "acacia-cli",
            "--bin",
            "acacia",
            "--no-default-features",
            "--features",
            "editor,acacia-core",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = command
        .output()
        .map_err(|err| format!("build acacia CLI binary: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo build acacia-cli failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let binary = cargo_target_dir(root).join("release").join(binary_name("acacia"));
    if !binary.is_file() {
        return Err(format!("built acacia CLI binary missing at {}", binary.display()));
    }
    Ok(binary)
}

#[cfg_attr(test, allow(dead_code))]
fn prepare_managed_editor_dotnet(root: &Path, destination: &Path) -> Result<(), String> {
    let dotnet = ensure_pinned_dotnet_sdk(&Default::default())
        .map_err(|err| format!("prepare pinned .NET SDK for managed editor: {err}"))?;
    for (project, extra_args) in [
        ("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj", &[][..]),
        (
            "dotnet/Acacia/Engine/Acacia.Engine.csproj",
            &["-p:AcaciaEditor=true"][..],
        ),
        (
            "dotnet/Acacia/Editor/Acacia.Editor.csproj",
            &["-p:AcaciaEditor=true"][..],
        ),
    ] {
        let mut command = dotnet.command_in(root);
        command
            .arg("build")
            .arg(root.join(project))
            .args(["-c", "Release", "--nologo", "-v", "quiet"])
            .args(extra_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = command
            .output()
            .map_err(|err| format!("run dotnet build for {project}: {err}"))?;
        if !output.status.success() {
            return Err(format!(
                "dotnet build {project} failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }

    let source_dir = root.join("target/dotnet/bin/Acacia.Editor/Release/net10.0");
    if !source_dir.join("Acacia.Editor.dll").is_file() || !source_dir.join("Acacia.Engine.dll").is_file() {
        return Err(format!("built managed editor missing in {}", source_dir.display()));
    }
    if destination.exists() {
        fs::remove_dir_all(destination)
            .map_err(|err| format!("clean managed editor dir {}: {err}", destination.display()))?;
    }
    fs::create_dir_all(destination)
        .map_err(|err| format!("create managed editor dir {}: {err}", destination.display()))?;
    for entry in fs::read_dir(&source_dir).map_err(|err| format!("read {}: {err}", source_dir.display()))? {
        let entry = entry.map_err(|err| format!("read entry in {}: {err}", source_dir.display()))?;
        let path = entry.path();
        if path.is_file() {
            fs::copy(&path, destination.join(entry.file_name()))
                .map_err(|err| format!("copy {}: {err}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg_attr(test, allow(dead_code))]
fn resolve_worker_source() -> Result<PathBuf, String> {
    if let Some(layout) = InstallLayout::current() {
        let sibling = layout.tool(Tool::ImportWorker);
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    if let Some(env_path) = std::env::var_os(WORKER_ENV) {
        let candidate = PathBuf::from(env_path);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "import fixture worker missing beside executable and in {WORKER_ENV}"
    ))
}

#[cfg_attr(test, allow(dead_code))]
fn copy_executable(source: &Path, destination: &Path) -> Result<(), String> {
    fs::copy(source, destination).map_err(|err| {
        format!(
            "copy executable {} to {}: {err}",
            source.display(),
            destination.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(destination, fs::Permissions::from_mode(0o755))
            .map_err(|err| format!("chmod executable {}: {err}", destination.display()))?;
    }
    Ok(())
}

fn resolve_prepared_paths(destination: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let prepared_path = destination.join("prepared.json");
    let bytes = fs::read(&prepared_path)
        .map_err(|err| format!("read prepared CLI fixture {}: {err}", prepared_path.display()))?;
    let prepared: PreparedCliWorkloads = serde_json::from_slice(&bytes)
        .map_err(|err| format!("parse prepared CLI fixture {}: {err}", prepared_path.display()))?;
    let bin_dir = destination.join(&prepared.bin_subdir);
    let acacia_bin = bin_dir.join(binary_name("acacia"));
    if !acacia_bin.is_file() {
        return Err(format!("prepared acacia binary missing at {}", acacia_bin.display()));
    }
    let worker_bin = bin_dir.join(binary_name("acacia-import-worker"));
    if !worker_bin.is_file() {
        return Err(format!(
            "prepared import worker binary missing at {}",
            worker_bin.display()
        ));
    }
    let dotnet_dir = destination.join(&prepared.dotnet_subdir);
    if !dotnet_dir.join("Acacia.Editor.dll").is_file() || !dotnet_dir.join("Acacia.Engine.dll").is_file() {
        return Err(format!(
            "prepared managed editor dotnet directory incomplete at {}",
            dotnet_dir.display()
        ));
    }
    let project_dir = destination.join(&prepared.project_subdir);
    validate_project_layout(&project_dir).map_err(|error| error.to_string())?;
    Ok((acacia_bin, dotnet_dir, project_dir))
}

#[cfg_attr(test, allow(dead_code))]
fn measure_cli_workloads(acacia_bin: &Path, dotnet_dir: &Path, prepared_project: &Path) -> Result<CliMetrics, String> {
    let scratch = tempfile::tempdir().map_err(|err| format!("create temporary CLI workspace: {err}"))?;
    let check_project = scratch.path().join("check-project");
    let doctor_project = scratch.path().join("doctor-project");
    let headless_project = scratch.path().join("headless-project");
    copy_clean_project_tree(prepared_project, &check_project).map_err(|error| error.to_string())?;
    copy_clean_project_tree(prepared_project, &doctor_project).map_err(|error| error.to_string())?;
    copy_clean_project_tree(prepared_project, &headless_project).map_err(|error| error.to_string())?;

    let check_arg = check_project
        .to_str()
        .ok_or_else(|| format!("non-UTF8 check project path: {}", check_project.display()))?;
    let (check_ns, check_stdout) = run_timed_cli(
        acacia_bin,
        &check_project,
        dotnet_dir,
        &["check", "--project", check_arg, "--json"],
    )?;
    validate_check_json(&check_stdout)?;

    let doctor_arg = doctor_project
        .to_str()
        .ok_or_else(|| format!("non-UTF8 doctor project path: {}", doctor_project.display()))?;
    let (doctor_ns, doctor_stdout) = run_timed_cli(
        acacia_bin,
        &doctor_project,
        dotnet_dir,
        &["doctor", "--project", doctor_arg, "--json"],
    )?;
    validate_doctor_json(&doctor_stdout)?;

    let (headless_query_ns, headless_stdout) = measure_headless_query(acacia_bin, &headless_project, dotnet_dir)?;
    validate_headless_snapshot_json(&headless_stdout)?;

    Ok(CliMetrics {
        check_ns,
        doctor_ns,
        headless_query_ns,
    })
}

/// The time to start the headless editor of `project` and have it answer its
/// snapshot, with that snapshot. The editor is closed after the timing.
#[cfg_attr(test, allow(dead_code))]
fn measure_headless_query(acacia_bin: &Path, project: &Path, dotnet_dir: &Path) -> Result<(u128, Vec<u8>), String> {
    let start = serde_json::json!({"project": project, "headless": true}).to_string();
    let (start_ns, _) = run_timed_cli(
        acacia_bin,
        project,
        dotnet_dir,
        &["run", "Acacia.Launcher.Editor.Start", "--args", &start],
    )?;
    let query = run_timed_cli(
        acacia_bin,
        project,
        dotnet_dir,
        &["run", "Acacia.Editor.Session.Snapshot"],
    );
    let closed = run_timed_cli(acacia_bin, project, dotnet_dir, &["run", "Acacia.Editor.Session.Close"]);
    let (query_ns, stdout) = query?;
    closed?;
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    while run_timed_cli(
        acacia_bin,
        project,
        dotnet_dir,
        &["run", "Acacia.Editor.Session.Status"],
    )
    .is_ok()
    {
        if Instant::now() >= deadline {
            return Err(format!("the headless editor of {} did not close", project.display()));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok((start_ns + query_ns, stdout))
}

#[cfg_attr(test, allow(dead_code))]
fn run_timed_cli(acacia_bin: &Path, cwd: &Path, dotnet_dir: &Path, args: &[&str]) -> Result<(u128, Vec<u8>), String> {
    let mut command = Command::new(acacia_bin);
    command
        .current_dir(cwd)
        .args(args)
        .env("NO_COLOR", "1")
        .env(EDITOR_DOTNET_DIR_ENV, dotnet_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let start = Instant::now();
    let output = command
        .output()
        .map_err(|err| format!("run {} {:?}: {err}", acacia_bin.display(), args))?;
    let elapsed_ns = start.elapsed().as_nanos();
    if !output.status.success() {
        return Err(format!(
            "acacia {:?} failed ({}):\nstdout: {}\nstderr: {}",
            args,
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok((elapsed_ns, output.stdout))
}

fn validate_check_json(stdout: &[u8]) -> Result<(), String> {
    let report: Value =
        serde_json::from_slice(stdout).map_err(|err| format!("parse acacia check JSON output: {err}"))?;
    let checked = report["checked"]
        .as_u64()
        .ok_or_else(|| format!("acacia check output missing numeric 'checked': {report}"))?;
    if checked == 0 {
        return Err(format!("acacia check checked zero files: {report}"));
    }
    let errors = report["errors"]
        .as_array()
        .ok_or_else(|| format!("acacia check output missing 'errors' array: {report}"))?;
    if !errors.is_empty() {
        return Err(format!("acacia check reported errors: {report}"));
    }
    Ok(())
}

fn validate_doctor_json(stdout: &[u8]) -> Result<(), String> {
    let report: Value =
        serde_json::from_slice(stdout).map_err(|err| format!("parse acacia doctor JSON output: {err}"))?;
    if report["ready"].as_bool() != Some(true) {
        return Err(format!("acacia doctor reported ready != true: {report}"));
    }
    Ok(())
}

fn validate_headless_snapshot_json(stdout: &[u8]) -> Result<(), String> {
    let report: Value =
        serde_json::from_slice(stdout).map_err(|err| format!("parse headless snapshot JSON output: {err}"))?;
    if !report["nodes"].is_array() {
        return Err(format!("headless snapshot missing nodes array: {report}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_validators_accept_expected_payloads_and_reject_errors() {
        validate_check_json(br#"{"checked":2,"errors":[]}"#).unwrap();
        assert!(validate_check_json(br#"{"checked":1,"errors":["broken"]}"#).is_err());

        validate_doctor_json(br#"{"ready":true,"checks":[]}"#).unwrap();
        assert!(validate_doctor_json(br#"{"ready":false,"checks":[]}"#).is_err());

        validate_headless_snapshot_json(br#"{"nodes":[]}"#).unwrap();
        assert!(validate_headless_snapshot_json(br#"{"error":{"code":"failed"}}"#).is_err());
    }

    #[test]
    fn resolve_prepared_paths_checks_binaries_dotnet_and_sample_project() {
        let root = workspace_root().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let dest = scratch.path();
        let bin_dir = dest.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::write(bin_dir.join(binary_name("acacia")), b"acacia").unwrap();
        fs::write(bin_dir.join(binary_name("acacia-import-worker")), b"worker").unwrap();
        let dotnet_dir = dest.join("dotnet");
        fs::create_dir_all(&dotnet_dir).unwrap();
        fs::write(dotnet_dir.join("Acacia.Editor.dll"), b"dll").unwrap();
        fs::write(dotnet_dir.join("Acacia.Engine.dll"), b"dll").unwrap();
        copy_clean_project_tree(&root.join(SAMPLE_CORE_REL), &dest.join("sample-core")).unwrap();
        let prepared = PreparedCliWorkloads {
            bin_subdir: "bin".to_string(),
            dotnet_subdir: "dotnet".to_string(),
            project_subdir: "sample-core".to_string(),
        };
        fs::write(dest.join("prepared.json"), serde_json::to_vec(&prepared).unwrap()).unwrap();

        let (acacia, resolved_dotnet, project) = resolve_prepared_paths(dest).unwrap();
        assert_eq!(acacia, bin_dir.join(binary_name("acacia")));
        assert_eq!(resolved_dotnet, dotnet_dir);
        assert_eq!(project, dest.join("sample-core"));
    }

    #[test]
    fn stage_cli_bundle_creates_prefix_layout_and_stages_native_libs() {
        let scratch = tempfile::tempdir().unwrap();
        let src = scratch.path().join("src");
        let dest = scratch.path().join("dest");
        fs::create_dir_all(&src).unwrap();
        let cli_src = src.join(binary_name("acacia"));
        let worker_src = src.join(binary_name("acacia-import-worker"));
        fs::write(&cli_src, b"placeholder-cli").unwrap();
        fs::write(&worker_src, b"placeholder-worker").unwrap();

        stage_cli_bundle(&dest, &cli_src, &worker_src, &[]).unwrap();
        let bundle = Bundle::prefix(dest);
        assert!(bundle.tool(Tool::Cli).is_file());
        assert!(bundle.tool(Tool::ImportWorker).is_file());
        assert!(!bundle.native_libs_dir().exists());
    }
}

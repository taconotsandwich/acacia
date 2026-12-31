use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

use serde_json::Value;
use toml::Value as TomlValue;

use super::{
    cli_support::{CargoLockSnapshot, acacia_bin},
    export_support, support,
};

const BARE_TARGET: &str = "aarch64-unknown-none";
const CLI_STEP_TIMEOUT: Duration = Duration::from_secs(120);
const PLAYER_RUN_TIMEOUT: Duration = Duration::from_secs(60);
const REVIEWED_C_ABI_EXPORTS: [&str; 4] = [
    "acacia_host_init",
    "acacia_host_tick",
    "acacia_host_shutdown",
    "acacia_host_exit_code",
];

fn run_captured_checked(mut command: Command, description: &str, timeout: Duration) -> Output {
    let deadline = Instant::now() + timeout;
    let output = acacia_process_supervisor::run_captured(&mut command, description, Some(deadline), &|| false, &[])
        .unwrap_or_else(|error| panic!("{description} failed to run: {error}"));
    assert!(
        output.status.success(),
        "{description} failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn scaffold_nostd_minimal(staging_name: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let staged = support::staging_directory(staging_name);
    let project = staged.path().join("acacia-runtime");
    let logs = staged.path().join("logs");
    fs::create_dir_all(&logs).expect("create log directory");

    let mut command = Command::new(acacia_bin());
    command
        .env("ACACIA_HOME", staged.path().join("acacia-home"))
        .arg("new")
        .arg(&project)
        .args(["--template", "sample-nostd-minimal", "--no-git"]);
    run_captured_checked(command, "acacia new sample-nostd-minimal", CLI_STEP_TIMEOUT);
    (staged, project, logs)
}

fn enable_packages(project: &Path, packages: &[&str]) {
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap();
    let source =
        fs::read_to_string(&manifest_path).unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));
    let mut manifest: TomlValue =
        toml::from_str(&source).unwrap_or_else(|error| panic!("parse {}: {error}", manifest_path.display()));
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .expect("[engine.packages].enabled array in project manifest");
    for package in packages {
        if !enabled.iter().any(|entry| entry.as_str() == Some(*package)) {
            enabled.push(TomlValue::String((*package).to_owned()));
        }
    }
    fs::write(
        &manifest_path,
        toml::to_string_pretty(&manifest).expect("serialize project manifest"),
    )
    .unwrap_or_else(|error| panic!("write {}: {error}", manifest_path.display()));
}

fn collect_relative_files(root: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display())) {
            let entry = entry.expect("read dir entry");
            let path = entry.path();
            if entry.file_type().expect("read entry type").is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .expect("relative path inside linked directory")
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(rel);
            }
        }
    }

    let mut files = Vec::new();
    walk(root, root, &mut files);
    files.sort();
    files
}

fn find_nostd_desktop_linked(project: &Path, executable_name: &str) -> PathBuf {
    let builds_dir = project.join("builds/client");
    let mut matches = Vec::new();
    for entry in fs::read_dir(&builds_dir).unwrap_or_else(|error| panic!("read {}: {error}", builds_dir.display())) {
        let entry = entry.expect("read build target dir");
        if !entry.file_type().expect("read entry type").is_dir() {
            continue;
        }
        let linked = entry.path().join("release/linked");
        if linked.join(executable_name).is_file() {
            matches.push(linked);
        }
    }
    assert_eq!(
        matches.len(),
        1,
        "expected exactly one desktop release linked directory in {}, found {matches:?}",
        builds_dir.display()
    );
    matches.into_iter().next().unwrap()
}

fn llvm_nm_tool() -> PathBuf {
    let sysroot_output = run_captured_checked(
        {
            let mut command = Command::new("rustc");
            command.args(["--print", "sysroot"]);
            command
        },
        "rustc --print sysroot",
        CLI_STEP_TIMEOUT,
    );
    let sysroot = PathBuf::from(
        String::from_utf8(sysroot_output.stdout)
            .expect("rustc sysroot should be UTF-8")
            .trim(),
    );
    let rustlib = sysroot.join("lib/rustlib");
    let tool = fs::read_dir(&rustlib)
        .unwrap_or_else(|error| panic!("read {}: {error}", rustlib.display()))
        .flatten()
        .find_map(|entry| {
            let candidate = entry.path().join("bin/llvm-nm");
            if candidate.is_file() {
                return Some(candidate);
            }
            let exe_candidate = entry.path().join(format!("bin/llvm-nm{}", env::consts::EXE_SUFFIX));
            exe_candidate.is_file().then_some(exe_candidate)
        });
    tool.unwrap_or_else(|| {
        panic!(
            "missing llvm-nm under {} (install the rustup llvm-tools component)",
            rustlib.display()
        )
    })
}

#[test]
#[ignore = "builds and executes a no_std desktop release through the shipped CLI; runs in isolation.cli-nostd-export"]
fn nostd_desktop_release_stages_only_content_image_and_exits_cleanly() {
    let cargo_lock = CargoLockSnapshot::capture(&support::workspace_root());
    support::stage_import_worker_beside(Path::new(acacia_bin()));

    let (_staged, project, logs) = scaffold_nostd_minimal("cli-nostd-desktop");
    let _build_logs = export_support::run_acacia_build(&project, &["--profile", "release"], &logs);
    cargo_lock.assert_unchanged();

    let executable_name = format!("acacia-runtime{}", env::consts::EXE_SUFFIX);
    let linked = find_nostd_desktop_linked(&project, &executable_name);
    let linked_files = collect_relative_files(&linked);
    assert_eq!(
        linked_files,
        vec![executable_name.as_str(), "data/content.image"],
        "no_std desktop release must stage only the runtime binary and content image"
    );

    let mut run_command = Command::new(linked.join(&executable_name));
    run_command.current_dir(&linked).args(["--ticks", "60"]);
    run_captured_checked(
        run_command,
        "no_std desktop acacia-runtime --ticks 60",
        PLAYER_RUN_TIMEOUT,
    );

    let build_root = linked.parent().expect("release build root");
    let runtime_host_manifest = build_root.join("runtime-host/Cargo.toml");
    assert!(
        runtime_host_manifest.is_file(),
        "expected generated runtime-host manifest at {}",
        runtime_host_manifest.display()
    );

    let mut metadata_command = Command::new("cargo");
    metadata_command
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(&runtime_host_manifest)
        .env_remove("CARGO_BUILD_TARGET");
    let metadata_output = run_captured_checked(
        metadata_command,
        "cargo metadata for generated runtime-host",
        CLI_STEP_TIMEOUT,
    );
    let metadata: Value = serde_json::from_slice(&metadata_output.stdout).expect("parse cargo metadata JSON");
    let packages = metadata["packages"].as_array().expect("cargo metadata packages array");
    assert!(!packages.is_empty(), "expected non-empty resolved cargo metadata graph");
    let runtime_packages = packages
        .iter()
        .filter(|package| package["name"].as_str() == Some("acacia-runtime"))
        .count();
    assert_eq!(
        runtime_packages, 0,
        "no_std desktop host Cargo graph must not depend on acacia-runtime"
    );

    cargo_lock.assert_unchanged();
}

#[test]
#[ignore = "builds a bare no_std staticlib release through the shipped CLI; runs in isolation.cli-nostd-export"]
fn bare_release_stages_staticlib_host_with_reviewed_c_abi_surface() {
    let target_list = run_captured_checked(
        {
            let mut command = Command::new("rustup");
            command.args(["target", "list", "--installed"]);
            command
        },
        "rustup target list --installed",
        CLI_STEP_TIMEOUT,
    );
    let installed_targets = String::from_utf8(target_list.stdout).expect("rustup output should be UTF-8");
    assert!(
        installed_targets.lines().any(|line| line.trim() == BARE_TARGET),
        "missing required rustup target {BARE_TARGET}"
    );
    let llvm_nm = llvm_nm_tool();

    let cargo_lock = CargoLockSnapshot::capture(&support::workspace_root());
    support::stage_import_worker_beside(Path::new(acacia_bin()));

    let (_staged, project, logs) = scaffold_nostd_minimal("cli-nostd-bare");
    enable_packages(&project, &["acacia-platform-build", "acacia-platform-bare"]);

    let _build_logs = export_support::run_acacia_build(&project, &["--profile", "release", "--target", "bare"], &logs);
    cargo_lock.assert_unchanged();

    let linked = project.join("builds/client/bare-handheld/release/linked");
    assert!(
        linked.is_dir(),
        "expected bare linked directory at {}",
        linked.display()
    );
    let linked_files = collect_relative_files(&linked);
    assert_eq!(
        linked_files,
        vec![
            "acacia-runtime-linkcheck",
            "acacia_host.h",
            "data/content.image",
            "libacacia_host.a",
        ],
        "bare release must stage the expected staticlib host bundle"
    );

    let archive = linked.join("libacacia_host.a");
    let nm_output = run_captured_checked(
        {
            let mut command = Command::new(&llvm_nm);
            command.args(["--defined-only", "--extern-only"]).arg(&archive);
            command
        },
        "llvm-nm on staged libacacia_host.a",
        CLI_STEP_TIMEOUT,
    );
    let nm_stdout = String::from_utf8(nm_output.stdout).expect("llvm-nm output should be UTF-8");
    let exported_symbols: BTreeSet<&str> = nm_stdout
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .collect();
    for symbol in REVIEWED_C_ABI_EXPORTS {
        assert!(
            exported_symbols.contains(symbol),
            "missing C ABI export {symbol} in {}; found symbols: {exported_symbols:?}",
            archive.display()
        );
    }

    cargo_lock.assert_unchanged();
}

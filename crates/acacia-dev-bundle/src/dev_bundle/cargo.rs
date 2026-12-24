use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_engine_identity::{EngineBuildIdentity, capture};
use acacia_engine_packages::BundleArtifact;

use super::{BundleError, plan::BundleBuildPlan, process::run_prepared_status};

pub(super) fn bundle_cargo_args(release: bool, artifacts: &[BundleArtifact], cli_features: &[String]) -> Vec<String> {
    let mut args = vec!["build".to_string()];
    if artifacts.contains(&BundleArtifact::Cli) {
        args.push("-p".to_string());
        args.push("acacia-cli".to_string());
    }
    args.push("--no-default-features".to_string());
    if release {
        args.push("--release".to_string());
    }
    let mut features = Vec::new();
    if artifacts.contains(&BundleArtifact::Cli) {
        features.extend(cli_features.iter().map(|feature| format!("acacia-cli/{feature}")));
    }
    if !features.is_empty() {
        args.push("--features".to_string());
        args.push(features.join(","));
    }
    args
}

pub(super) fn play_child_cargo_args(release: bool, play_child_features: &[String]) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-play-child".to_string(),
        "--bin".to_string(),
        "acacia-play-child".to_string(),
        "--no-default-features".to_string(),
        "--features".to_string(),
        play_child_features.join(","),
    ];
    if release {
        args.push("--release".to_string());
    }
    args
}

/// The engine library built for tests: the runtime's default features, as
/// every test build of it takes them, with the selection's runtime features
/// and `test-fixtures`, which no player build carries. A bundle ships it
/// beside `Acacia.Testing`.
pub(super) fn test_runtime_cargo_args(release: bool, runtime_features: &[String]) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-runtime-cdylib".to_string(),
        "--lib".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    let features = runtime_features
        .iter()
        .map(String::as_str)
        .chain(["test-fixtures"])
        .map(|feature| format!("acacia-runtime/{feature}"))
        .collect::<Vec<_>>();
    args.push("--features".to_string());
    args.push(features.join(","));
    args
}

/// Builds the binaries `plan` stages from the engine at `root`, writing to
/// [`cargo_target_dir`].
pub(super) fn build_bundle_bins(
    root: &Path,
    output: &Path,
    release: bool,
    plan: &BundleBuildPlan,
    identity: &EngineBuildIdentity,
) -> Result<(), BundleError> {
    let artifacts = &plan.artifacts;
    let args = bundle_cargo_args(release, artifacts, &plan.cli_features);
    run_engine_cargo(root, output, &args, identity)?;
    if artifacts.contains(&BundleArtifact::EditorApp) {
        // The child's native-play feature must not be unified into the editor
        // runtime linked by the shell.
        let child_args = play_child_cargo_args(release, &plan.play_child_features);
        run_engine_cargo(root, output, &child_args, identity)?;
    }
    if requires_import_worker(artifacts) {
        let worker_args = import_worker_cargo_args(release, &plan.import_features);
        run_engine_cargo(root, output, &worker_args, identity)?;
    }
    if super::requires_dotnet(artifacts) {
        let test_runtime_args = test_runtime_cargo_args(release, &plan.runtime_features);
        run_engine_cargo(root, output, &test_runtime_args, identity)?;
    }
    Ok(())
}

fn run_engine_cargo(
    root: &Path,
    output: &Path,
    args: &[String],
    identity: &EngineBuildIdentity,
) -> Result<(), BundleError> {
    let mut command = engine_cargo(root, output);
    capture::configure(&mut command, identity)?;
    run_prepared_status("cargo", command, args)
}

/// Removes `package`'s outputs from the target directory the bundle builds
/// into.
pub(super) fn run_engine_cargo_clean(root: &Path, output: &Path, package: &str) -> Result<(), BundleError> {
    let args = ["clean".to_string(), "-p".to_string(), package.to_string()];
    run_prepared_status("cargo", engine_cargo(root, output), &args)
}

/// Cargo in the engine workspace at `root`, writing to [`cargo_target_dir`]:
/// the bundle stages its tools from there.
fn engine_cargo(root: &Path, output: &Path) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env("CARGO_TARGET_DIR", cargo_target_dir(root, output));
    command
}

pub(super) fn import_worker_cargo_args(release: bool, import_features: &[String]) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-import".to_string(),
        "--bin".to_string(),
        "acacia-import-worker".to_string(),
        "--no-default-features".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    let mut features = vec!["import-worker".to_string()];
    for feature in import_features {
        if !features.iter().any(|existing| existing == feature) {
            features.push(feature.clone());
        }
    }
    args.push("--features".to_string());
    args.push(features.join(","));
    args
}

fn requires_import_worker(artifacts: &[BundleArtifact]) -> bool {
    artifacts.contains(&BundleArtifact::Cli) || artifacts.contains(&BundleArtifact::EditorApp)
}

/// Where the bundle's cargo builds write: `CARGO_TARGET_DIR`, taken from
/// `root` when relative, else the engine output root `output` itself, which
/// is a checkout's `target`.
pub(super) fn cargo_target_dir(root: &Path, output: &Path) -> PathBuf {
    target_dir_from(root, output, env::var_os("CARGO_TARGET_DIR"))
}

fn target_dir_from(root: &Path, output: &Path, configured: Option<OsString>) -> PathBuf {
    match configured.map(PathBuf::from) {
        Some(path) if path.is_absolute() => path,
        Some(path) => root.join(path),
        None => output.to_path_buf(),
    }
}

#[cfg(test)]
#[path = "../tests/dev_bundle/cargo/mod.rs"]
mod tests;

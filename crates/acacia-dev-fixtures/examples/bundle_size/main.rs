//! Builds one real, minimal 2D macOS game and reports its shipped bytes.
//! The fixture uses direct Metal and an attached Rust script. Preparation
//! builds the app and diagnostic reports; collection reads their exact counters
//! for the unified benchmark comparison.

mod crate_contributions;
mod fixture;
mod measurement;
mod prepared;

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use self::{
    fixture::{PROJECT_NAME, SCAFFOLD_TEMPLATE},
    measurement::BundleMeasurement,
};

const ENGINE_ROOT_ENV: &str = "ACACIA_BUNDLE_SIZE_ENGINE_ROOT";

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [action, root, destination] if action == "prepare" => {
            prepared::prepare(Path::new(root), Path::new(destination))
        }
        [action, destination] if action == "run" => prepared::collect(Path::new(destination)),
        _ => Err("expected prepare ROOT DEST or run DEST".into()),
    };
    acacia_dev_support::task_exit(result)
}

fn scaffold_project(engine_root: &Path, project_dir: &Path) -> Result<(), String> {
    let dir = utf8_path(project_dir)?;
    // The project joins this launcher's list, not the user's.
    let launcher = tempfile::tempdir().map_err(|error| format!("create a temporary ACACIA_HOME: {error}"))?;
    run_cli(
        cli(engine_root).env("ACACIA_HOME", launcher.path()),
        &["new", dir, "--template", SCAFFOLD_TEMPLATE, "--no-git"],
    )
}

fn build_project(engine_root: &Path, project_dir: &Path) -> Result<(), String> {
    let dir = utf8_path(project_dir)?;
    run_cli(
        &mut cli(engine_root),
        &["build", "--project", dir, "--profile", "release"],
    )
}

/// The `acacia` command of the engine at `engine_root`, without its arguments.
fn cli(engine_root: &Path) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(engine_root)
        .args(["run", "--quiet", "-p", "acacia-cli", "--features", "build", "--"]);
    command
}

fn run_cli(command: &mut Command, args: &[&str]) -> Result<(), String> {
    let status = command
        .args(args)
        .status()
        .map_err(|error| format!("start acacia {}: {error}", args.join(" ")))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("acacia {} failed with {status}", args.join(" ")))
    }
}

fn print_measurement(measurement: &BundleMeasurement) {
    println!(
        "build.bundle-size.{PROJECT_NAME}.total-bytes: {} bytes",
        measurement.total_bytes
    );
    println!(
        "build.bundle-size.{PROJECT_NAME}.exe-bytes: {} bytes",
        measurement.executable_bytes
    );
    println!(
        "build.bundle-size.{PROJECT_NAME}.shader-library-bytes: {} bytes",
        measurement.shader.bytes
    );
    println!(
        "build.bundle-size.{PROJECT_NAME}.shader-variants: {} variants",
        measurement.shader.variants
    );
    println!("bundle: {}", measurement.app.display());
    for file in &measurement.files {
        println!("  bundle file {}: {} bytes", file.relative_path.display(), file.bytes);
    }
    println!("measurement summary: {}", measurement.summary_path.display());
    println!("bundle file inventory: {}", measurement.bundle_files_path.display());
    println!("baked shader library: {}", measurement.shader.path.display());
    println!(
        "runtime Cargo manifest: {}",
        measurement.runtime_graph.manifest_path.display()
    );
    println!(
        "runtime feature proof: {}",
        measurement.runtime_graph.feature_tree_path.display()
    );
    println!(
        "per-crate text contributions: {}",
        measurement.crate_contributions.path.display()
    );
    println!(
        "cargo-bloat JSON: {}",
        measurement.crate_contributions.json_path.display()
    );
    println!(
        "cargo-bloat diagnostic executable: {} bytes; text section: {} bytes",
        measurement.crate_contributions.file_bytes, measurement.crate_contributions.text_bytes
    );
    println!(
        "cargo-bloat working directory: {}",
        measurement.runtime_graph.host_dir.display()
    );
}

fn utf8_path(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("bundle-size path is not UTF-8: {}", path.display()))
}

fn engine_root(default: &Path, configured: Option<OsString>) -> Result<PathBuf, String> {
    let requested = configured.map_or_else(|| default.to_path_buf(), PathBuf::from);
    let root = fs::canonicalize(&requested)
        .map_err(|error| format!("canonicalize bundle-size engine root {}: {error}", requested.display()))?;
    if !root.join("Cargo.toml").is_file() || !root.join("crates/acacia-cli").is_dir() {
        return Err(format!(
            "bundle-size engine root is not an Acacia checkout: {}",
            root.display()
        ));
    }
    Ok(root)
}

#[derive(Debug)]
struct PreparedWorkdir {
    path: PathBuf,
}

fn prepare_workdir(root: &Path, configured: Option<OsString>) -> Result<PreparedWorkdir, String> {
    let path = PathBuf::from(configured.ok_or("bundle-size preparation requires an explicit persistent destination")?);
    if !path.is_absolute() {
        return Err(format!(
            "bundle-size destination must be an absolute path: {}",
            path.display()
        ));
    }
    if path.starts_with(root.join("target")) || path.components().any(|component| component.as_os_str() == "target") {
        return Err("bundle-size destination must stay outside target directories".into());
    }
    if path.exists() {
        return Err(format!(
            "bundle-size destination must name a new path so prior artifacts cannot contaminate the measurement: {}",
            path.display()
        ));
    }
    fs::create_dir_all(&path).map_err(|error| format!("create bundle-size workdir {}: {error}", path.display()))?;
    Ok(PreparedWorkdir { path })
}

#[cfg(test)]
#[path = "../../src/tests/bundle_size/mod.rs"]
mod tests;

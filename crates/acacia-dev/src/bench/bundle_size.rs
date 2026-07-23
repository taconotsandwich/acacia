//! Builds one real, minimal 2D macOS game and reports its shipped bytes.
//! The fixture uses direct Metal and an attached Rust script. The runner reads
//! no size reference and enforces no byte threshold; every byte result is a
//! measurement for comparison with another checkout.

#[path = "bundle_size/comparison.rs"]
mod comparison;
#[path = "bundle_size/crate_contributions.rs"]
mod crate_contributions;
#[path = "bundle_size/fixture.rs"]
mod fixture;
#[path = "bundle_size/measurement.rs"]
mod measurement;

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use self::{
    fixture::{PROJECT_NAME, SCAFFOLD_TEMPLATE},
    measurement::BundleMeasurement,
};
use super::registry::BenchmarkTarget;

const ENGINE_ROOT_ENV: &str = "ACACIA_BUNDLE_SIZE_ENGINE_ROOT";
const WORKDIR_ENV: &str = "ACACIA_BUNDLE_SIZE_WORKDIR";
const BASELINE_ENV: &str = "ACACIA_BUNDLE_SIZE_BASELINE";
const METRICS: [&str; 4] = [
    "total-bytes",
    "exe-bytes",
    "shader-library-bytes",
    "shader-variants",
];

pub(super) fn registered_cases() -> Vec<String> {
    METRICS
        .iter()
        .map(|metric| format!("build.bundle-size.{PROJECT_NAME}.{metric}"))
        .collect()
}

pub(super) fn validate_cases(target_id: &str, cases: &[String]) -> Result<(), String> {
    let expected = registered_cases();
    if cases != expected.as_slice() {
        return Err(format!(
            "benchmark target '{target_id}' cases do not match the bundle-size runner: registered={cases:?}, expected={expected:?}"
        ));
    }
    Ok(())
}

pub(super) fn run(root: &Path, target: &BenchmarkTarget) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err(format!(
            "benchmark target '{}' measures a direct-Metal macOS .app and requires a macOS host",
            target.id
        ));
    }
    let engine_root = engine_root(root, std::env::var_os(ENGINE_ROOT_ENV))?;
    let workdir = prepare_workdir(root, std::env::var_os(WORKDIR_ENV))?;
    let baseline = std::env::var_os(BASELINE_ENV).map(PathBuf::from);
    if baseline.is_some() && !workdir.retained {
        return Err(format!(
            "{BASELINE_ENV} requires {WORKDIR_ENV} so the comparison report is retained"
        ));
    }
    let result = run_measurement(
        &engine_root,
        &workdir.path,
        workdir.retained,
        baseline.as_deref(),
    );
    if !workdir.retained {
        let _ = fs::remove_dir_all(&workdir.path);
    }
    result
}

fn run_measurement(
    engine_root: &Path,
    workdir: &Path,
    retained: bool,
    baseline: Option<&Path>,
) -> Result<(), String> {
    let project_dir = workdir.join(PROJECT_NAME);
    scaffold_project(engine_root, &project_dir)?;
    fixture::configure(engine_root, &project_dir)?;
    build_project(engine_root, &project_dir)?;
    let measurement = measurement::measure(&project_dir)?;
    print_measurement(&measurement, retained);
    if let Some(baseline) = baseline {
        let current = measurement
            .summary_path
            .parent()
            .ok_or_else(|| "measurement summary has no parent directory".to_string())?;
        let report = comparison::write(baseline, current)?;
        println!("current-vs-baseline comparison: {}", report.display());
    }
    Ok(())
}

fn scaffold_project(engine_root: &Path, project_dir: &Path) -> Result<(), String> {
    let dir = utf8_path(project_dir)?;
    run_cli(
        engine_root,
        &["new", dir, "--template", SCAFFOLD_TEMPLATE, "--no-git"],
    )
}

fn build_project(engine_root: &Path, project_dir: &Path) -> Result<(), String> {
    let dir = utf8_path(project_dir)?;
    run_cli(
        engine_root,
        &["build", "--project", dir, "--profile", "release"],
    )
}

fn run_cli(engine_root: &Path, args: &[&str]) -> Result<(), String> {
    let status = Command::new("cargo")
        .current_dir(engine_root)
        .args(["run", "--quiet", "-p", "acacia-cli", "--features", "build"])
        .arg("--")
        .args(args)
        .status()
        .map_err(|error| format!("start acacia {}: {error}", args.join(" ")))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("acacia {} failed with {status}", args.join(" ")))
    }
}

fn print_measurement(measurement: &BundleMeasurement, retained: bool) {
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
        println!(
            "  bundle file {}: {} bytes",
            file.relative_path.display(),
            file.bytes
        );
    }
    println!(
        "measurement summary: {}",
        measurement.summary_path.display()
    );
    println!(
        "bundle file inventory: {}",
        measurement.bundle_files_path.display()
    );
    println!(
        "baked shader library: {}",
        measurement.shader.path.display()
    );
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
    if retained {
        println!(
            "cargo-bloat working directory: {}",
            measurement.runtime_graph.host_dir.display()
        );
    } else {
        println!(
            "set {WORKDIR_ENV} to a new absolute path to retain the generated host and reports"
        );
    }
}

fn utf8_path(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("bundle-size path is not UTF-8: {}", path.display()))
}

fn engine_root(default: &Path, configured: Option<OsString>) -> Result<PathBuf, String> {
    let requested = configured.map_or_else(|| default.to_path_buf(), PathBuf::from);
    let root = fs::canonicalize(&requested).map_err(|error| {
        format!(
            "canonicalize bundle-size engine root {}: {error}",
            requested.display()
        )
    })?;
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
    retained: bool,
}

fn prepare_workdir(root: &Path, configured: Option<OsString>) -> Result<PreparedWorkdir, String> {
    let (path, retained) = match configured {
        Some(configured) => {
            let path = PathBuf::from(configured);
            if !path.is_absolute() {
                return Err(format!(
                    "{WORKDIR_ENV} must be an absolute path: {}",
                    path.display()
                ));
            }
            if path.exists() {
                return Err(format!(
                    "{WORKDIR_ENV} must name a new path so prior artifacts cannot contaminate the measurement: {}",
                    path.display()
                ));
            }
            (path, true)
        }
        None => (
            root.join("target")
                .join("acacia-dev")
                .join(format!("bundle-size-{}", std::process::id())),
            false,
        ),
    };
    if !retained && path.exists() {
        fs::remove_dir_all(&path)
            .map_err(|error| format!("clear bundle-size workdir {}: {error}", path.display()))?;
    }
    fs::create_dir_all(&path)
        .map_err(|error| format!("create bundle-size workdir {}: {error}", path.display()))?;
    Ok(PreparedWorkdir { path, retained })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_cases_are_the_exact_measurement_inventory() {
        assert_eq!(
            registered_cases(),
            [
                "build.bundle-size.metal-2d-rust-z.total-bytes",
                "build.bundle-size.metal-2d-rust-z.exe-bytes",
                "build.bundle-size.metal-2d-rust-z.shader-library-bytes",
                "build.bundle-size.metal-2d-rust-z.shader-variants",
            ]
        );
        validate_cases("bundle-size", &registered_cases()).unwrap();
    }

    #[test]
    fn validate_cases_rejects_registry_drift() {
        let mut reordered = registered_cases();
        reordered.swap(0, 1);
        let error = validate_cases("bundle-size", &reordered).unwrap_err();
        assert!(
            error.contains("do not match the bundle-size runner"),
            "{error}"
        );
        assert!(validate_cases("bundle-size", &[]).is_err());
    }

    #[test]
    fn retained_workdir_must_be_new_and_absolute() {
        let relative = prepare_workdir(Path::new("/engine"), Some("relative".into())).unwrap_err();
        assert!(relative.contains("absolute path"), "{relative}");
        let existing = tempfile::tempdir().unwrap();
        let error = prepare_workdir(
            Path::new("/engine"),
            Some(existing.path().as_os_str().into()),
        )
        .unwrap_err();
        assert!(error.contains("must name a new path"), "{error}");
    }

    #[test]
    fn configured_engine_root_must_be_an_acacia_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let error = engine_root(dir.path(), None).unwrap_err();
        assert!(error.contains("not an Acacia checkout"), "{error}");
    }
}

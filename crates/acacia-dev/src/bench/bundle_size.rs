//! The `bundle-size` benchmark runner: scaffold a real game project with the
//! repository CLI, build it with `--profile release`, and report the shipped
//! macOS bundle sizes in bytes. This is a measurement, not a gate — no size
//! cap is enforced here (the build's own size report owns caps).

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::registry::BenchmarkTarget;

/// The reference scaffold: the 2d-minimal template pinned to the size
/// campaign's config-A engine package set.
const SCAFFOLD_TEMPLATE: &str = "2d-minimal";
const CONFIG_A_PACKAGES: [&str; 7] = [
    "acacia-input",
    "acacia-render",
    "acacia-render2d",
    "acacia-script-rs",
    "acacia-window",
    "acacia-platform-build",
    "acacia-platform-macos",
];

struct Flavor {
    id: &'static str,
    lean: bool,
}

/// One flavor per shipped configuration: the untouched release defaults and
/// the contest-lean knob set ([build.release] panic="abort" plus every
/// [build.features] trim).
const FLAVORS: [Flavor; 2] = [
    Flavor {
        id: "release-defaults",
        lean: false,
    },
    Flavor {
        id: "release-lean",
        lean: true,
    },
];
const METRICS: [&str; 2] = ["total-bytes", "exe-bytes"];

/// The exact case inventory this runner produces, in emission order. The
/// registry validates its `cases` against this list, so benchmarks.toml and
/// the runner cannot drift apart.
pub(super) fn registered_cases() -> Vec<String> {
    FLAVORS
        .iter()
        .flat_map(|flavor| {
            METRICS
                .iter()
                .map(|metric| format!("build.bundle-size.{}.{metric}", flavor.id))
        })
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
            "benchmark target '{}' measures the macOS .app bundle and requires a macOS host",
            target.id
        ));
    }
    let workdir = root
        .join("target")
        .join("acacia-dev")
        .join(format!("bundle-size-{}", std::process::id()));
    let result = run_flavors(root, &workdir);
    let _ = fs::remove_dir_all(&workdir);
    result
}

fn run_flavors(root: &Path, workdir: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(workdir);
    fs::create_dir_all(workdir)
        .map_err(|err| format!("create bundle-size workdir {}: {err}", workdir.display()))?;
    for flavor in &FLAVORS {
        let project_dir = workdir.join(flavor.id);
        scaffold_project(root, &project_dir)?;
        pin_manifest(&project_dir.join("acacia.toml"), flavor.lean)?;
        build_project(root, &project_dir)?;
        let measurement = measure_bundle(&project_dir, flavor.id)?;
        println!(
            "build.bundle-size.{}.total-bytes: {} bytes",
            flavor.id, measurement.total_bytes
        );
        println!(
            "build.bundle-size.{}.exe-bytes: {} bytes",
            flavor.id, measurement.executable_bytes
        );
    }
    Ok(())
}

/// Every CLI call goes through `cargo run -p acacia-cli` so the measured
/// pipeline is the current checkout, never an installed `acacia` binary.
fn run_cli(root: &Path, args: &[&str]) -> Result<(), String> {
    let status = Command::new("cargo")
        .current_dir(root)
        .args(["run", "--quiet", "-p", "acacia-cli", "--features", "build"])
        .arg("--")
        .args(args)
        .status()
        .map_err(|err| format!("start acacia {}: {err}", args.join(" ")))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("acacia {} failed with {status}", args.join(" ")))
    }
}

fn scaffold_project(root: &Path, project_dir: &Path) -> Result<(), String> {
    let dir = utf8_path(project_dir)?;
    run_cli(
        root,
        &["new", dir, "--template", SCAFFOLD_TEMPLATE, "--no-git"],
    )
}

fn build_project(root: &Path, project_dir: &Path) -> Result<(), String> {
    let dir = utf8_path(project_dir)?;
    run_cli(root, &["build", "--project", dir, "--profile", "release"])
}

fn utf8_path(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("bundle-size path is not UTF-8: {}", path.display()))
}

fn pin_manifest(manifest_path: &Path, lean: bool) -> Result<(), String> {
    let text = fs::read_to_string(manifest_path)
        .map_err(|err| format!("read scaffold manifest {}: {err}", manifest_path.display()))?;
    let pinned = pinned_manifest(&text, lean)?;
    fs::write(manifest_path, pinned)
        .map_err(|err| format!("write pinned manifest {}: {err}", manifest_path.display()))
}

/// Pin the scaffolded acacia.toml to the config-A package set, and for the
/// lean flavor add the [build.release]/[build.features] trim knobs. Every
/// field the scaffold wrote (project name, engine version, startup world)
/// survives untouched.
fn pinned_manifest(text: &str, lean: bool) -> Result<String, String> {
    let mut manifest = text
        .parse::<toml::Table>()
        .map_err(|err| format!("parse scaffold manifest: {err}"))?;
    let packages = manifest
        .get_mut("engine")
        .and_then(toml::Value::as_table_mut)
        .and_then(|engine| engine.get_mut("packages"))
        .and_then(toml::Value::as_table_mut)
        .ok_or_else(|| "scaffold manifest has no [engine.packages] table".to_string())?;
    packages.insert(
        "enabled".to_string(),
        toml::Value::Array(
            CONFIG_A_PACKAGES
                .iter()
                .map(|package| toml::Value::String((*package).to_string()))
                .collect(),
        ),
    );
    if lean {
        let build = manifest
            .get_mut("build")
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(|| "scaffold manifest has no [build] table".to_string())?;
        let mut release = toml::Table::new();
        release.insert(
            "panic".to_string(),
            toml::Value::String("abort".to_string()),
        );
        build.insert("release".to_string(), toml::Value::Table(release));
        let mut features = toml::Table::new();
        features.insert("runtime_codecs".to_string(), toml::Value::Boolean(false));
        features.insert("gamepad".to_string(), toml::Value::Boolean(false));
        features.insert("hot_reload".to_string(), toml::Value::Boolean(false));
        features.insert(
            "tracing_level".to_string(),
            toml::Value::String("off".to_string()),
        );
        build.insert("features".to_string(), toml::Value::Table(features));
    }
    toml::to_string(&manifest).map_err(|err| format!("serialize pinned manifest: {err}"))
}

struct BundleMeasurement {
    total_bytes: u64,
    executable_bytes: u64,
}

fn measure_bundle(project_dir: &Path, name: &str) -> Result<BundleMeasurement, String> {
    let app = find_app_bundle(&project_dir.join("build"), name)?;
    let total_bytes = directory_file_bytes(&app)?;
    let executable = app.join("Contents").join("MacOS").join(name);
    let executable_bytes = fs::symlink_metadata(&executable)
        .map_err(|err| format!("stat bundle executable {}: {err}", executable.display()))?
        .len();
    Ok(BundleMeasurement {
        total_bytes,
        executable_bytes,
    })
}

/// Locate the one `<name>.app` the build produced under `<project>/build`.
/// The bundle output nests under the rust target triple, so discovery keeps
/// this runner independent of the build tree's platform naming.
fn find_app_bundle(build_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let bundle_name = format!("{name}.app");
    let mut found = Vec::new();
    let mut pending = vec![build_dir.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)
            .map_err(|err| format!("read build directory {}: {err}", directory.display()))?
        {
            let path = entry
                .map_err(|err| format!("read build entry in {}: {err}", directory.display()))?
                .path();
            if !path.is_dir() {
                continue;
            }
            if path.file_name().and_then(|value| value.to_str()) == Some(&bundle_name) {
                found.push(path);
            } else {
                pending.push(path);
            }
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!(
            "build produced no {bundle_name} under {}",
            build_dir.display()
        )),
        _ => Err(format!(
            "build produced more than one {bundle_name} under {}: {found:?}",
            build_dir.display()
        )),
    }
}

/// Stat-sum every regular file under `dir`, recursively. Directories carry no
/// bytes of their own and symlinks are not followed.
fn directory_file_bytes(dir: &Path) -> Result<u64, String> {
    let mut total = 0u64;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)
            .map_err(|err| format!("read bundle directory {}: {err}", directory.display()))?
        {
            let path = entry
                .map_err(|err| format!("read bundle entry in {}: {err}", directory.display()))?
                .path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|err| format!("stat bundle entry {}: {err}", path.display()))?;
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                total += metadata.len();
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCAFFOLD_MANIFEST: &str = r#"[project]
name = "release-defaults"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [
  "acacia-render2d",
]

[build]
startup_world = "assets/worlds/main.acacia"
"#;

    #[test]
    fn registered_cases_cover_every_flavor_and_metric_once() {
        assert_eq!(
            registered_cases(),
            [
                "build.bundle-size.release-defaults.total-bytes",
                "build.bundle-size.release-defaults.exe-bytes",
                "build.bundle-size.release-lean.total-bytes",
                "build.bundle-size.release-lean.exe-bytes",
            ]
        );
        validate_cases("bundle-size", &registered_cases()).unwrap();
    }

    #[test]
    fn validate_cases_rejects_drift_from_the_runner_inventory() {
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
    fn pinned_manifest_installs_the_config_a_package_set() {
        let pinned = pinned_manifest(SCAFFOLD_MANIFEST, false).unwrap();
        let manifest = pinned.parse::<toml::Table>().unwrap();
        let enabled = manifest["engine"]["packages"]["enabled"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        assert_eq!(enabled, CONFIG_A_PACKAGES);
        assert_eq!(
            manifest["project"]["name"].as_str(),
            Some("release-defaults")
        );
        assert_eq!(
            manifest["build"]["startup_world"].as_str(),
            Some("assets/worlds/main.acacia")
        );
        assert!(manifest["build"].get("release").is_none());
        assert!(manifest["build"].get("features").is_none());
    }

    #[test]
    fn pinned_manifest_lean_adds_every_trim_knob() {
        let pinned = pinned_manifest(SCAFFOLD_MANIFEST, true).unwrap();
        let manifest = pinned.parse::<toml::Table>().unwrap();
        assert_eq!(
            manifest["build"]["release"]["panic"].as_str(),
            Some("abort")
        );
        let features = manifest["build"]["features"].as_table().unwrap();
        assert_eq!(features["runtime_codecs"].as_bool(), Some(false));
        assert_eq!(features["gamepad"].as_bool(), Some(false));
        assert_eq!(features["hot_reload"].as_bool(), Some(false));
        assert_eq!(features["tracing_level"].as_str(), Some("off"));
    }

    #[test]
    fn pinned_manifest_rejects_manifests_without_the_pinned_tables() {
        assert!(pinned_manifest("[project]\nname = \"x\"\n", false).is_err());
        assert!(pinned_manifest("[engine.packages]\nenabled = []\n", true).is_err());
    }

    #[test]
    fn directory_file_bytes_sums_nested_regular_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Game.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(bundle.join("Contents/Resources/data")).unwrap();
        fs::write(bundle.join("Contents/MacOS/Game"), vec![0u8; 1000]).unwrap();
        fs::write(bundle.join("Contents/Info.plist"), vec![0u8; 300]).unwrap();
        fs::write(
            bundle.join("Contents/Resources/data/pack.bin"),
            vec![0u8; 77],
        )
        .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            bundle.join("Contents/MacOS/Game"),
            bundle.join("Contents/MacOS/GameLink"),
        )
        .unwrap();
        assert_eq!(directory_file_bytes(&bundle).unwrap(), 1377);
    }

    #[test]
    fn directory_file_bytes_reports_missing_bundles() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("absent.app");
        assert!(directory_file_bytes(&missing).is_err());
    }

    #[test]
    fn find_app_bundle_discovers_the_one_bundle_under_any_target_layout() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir
            .path()
            .join("build/aarch64-apple-darwin/release/bundle/game.app");
        fs::create_dir_all(&bundle).unwrap();
        fs::write(bundle.parent().unwrap().join("game.app.txt"), b"decoy").unwrap();
        assert_eq!(
            find_app_bundle(&dir.path().join("build"), "game").unwrap(),
            bundle
        );
        let error = find_app_bundle(&dir.path().join("build"), "other").unwrap_err();
        assert!(error.contains("no other.app"), "{error}");
        let second = dir.path().join("build/x86_64-apple-darwin/game.app");
        fs::create_dir_all(&second).unwrap();
        let error = find_app_bundle(&dir.path().join("build"), "game").unwrap_err();
        assert!(error.contains("more than one game.app"), "{error}");
    }
}

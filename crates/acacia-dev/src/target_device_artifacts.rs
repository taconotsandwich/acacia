use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use acacia_validation::target_runtime::PROBE_BUNDLE_ID;
use serde_json::Value;

use crate::acceptance_artifacts::require_no_args;
use crate::import_artifacts::IMPORT_FIXTURE_WORKER;
use crate::test_artifacts::{capture_cargo_artifacts, publish_executable, CargoArtifactSelector};
use crate::verify::{ACCEPTANCE_ACACIA_CLI, FIXTURE_DEBUGINFO_ENV};

#[cfg(windows)]
pub(crate) const ACCEPTANCE_TARGET_DEVICE_RUNNER: &str =
    "target/acacia-dev/acceptance-target-device-runner/acacia-target-device-runner.exe";
#[cfg(not(windows))]
pub(crate) const ACCEPTANCE_TARGET_DEVICE_RUNNER: &str =
    "target/acacia-dev/acceptance-target-device-runner/acacia-target-device-runner";

const RUNNER_BUILD_ROOT: &str = "target/acacia-dev/acceptance-target-device-runner";
const RUNNER_ARTIFACT: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "target-device runner",
    target_names: &["acacia-target-device-runner"],
    target_kind: "bin",
    test_profile: false,
};

const TARGET_RUNTIME_ROOT: &str = "target/acacia-dev/acceptance-target-runtime";
const PROBE_FIXTURE: &str = "crates/acacia-acceptance/tests/fixtures/target_runtime_probe";
const PROBE_FIXTURE_FILES: [&str; 4] = [
    "acacia.toml",
    "assets/worlds/main.acacia",
    "scripts/Cargo.toml",
    "scripts/src/lib.rs",
];
const PROBE_MANIFEST: &str = "scripts/Cargo.toml";
const PROBE_LOCK: &str = "scripts/Cargo.lock";
const PROJECT_DIRECTORY: &str = "project";
const BIN_DIRECTORY: &str = "bin";
// The copy sits at the fixture's depth, but under `target/` rather than
// `crates/`, so its path dependencies climb one more level and name `crates/`.
const FIXTURE_DEPENDENCY_ROOT: &str = "path = \"../../../../../";
const COPY_DEPENDENCY_ROOT: &str = "path = \"../../../../../../crates/";

/// A packaged build of the target-runtime probe fixture, as the target-device
/// runner launches it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TargetRuntimeProbe {
    Android,
    Ios,
}

impl TargetRuntimeProbe {
    const ALL: [Self; 2] = [Self::Android, Self::Ios];

    /// The producer operand that selects this probe.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
        }
    }

    const fn cli_target(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios-simulator",
        }
    }

    pub(crate) const fn package(self) -> &'static str {
        match self {
            Self::Android => "target/acacia-dev/acceptance-target-runtime/android/app-debug.apk",
            Self::Ios => "target/acacia-dev/acceptance-target-runtime/ios/targetruntimeprobe.zip",
        }
    }

    /// The runner finds this file by name inside the package: in the APK's
    /// arm64 library directory, or inside the iOS app bundle.
    pub(crate) const fn executable(self) -> &'static str {
        match self {
            Self::Android => {
                "target/acacia-dev/acceptance-target-runtime/android/libacacia_runtime.so"
            }
            Self::Ios => "target/acacia-dev/acceptance-target-runtime/ios/targetruntimeprobe",
        }
    }
}

pub(crate) fn stage_target_device_runner(args: Vec<String>) -> Result<(), String> {
    require_no_args("acceptance-target-device-runner", &args)?;
    let root = super::workspace_root()?;
    let source = build_runner(&root)?;
    publish_executable(
        RUNNER_ARTIFACT.label,
        &source,
        &root.join(ACCEPTANCE_TARGET_DEVICE_RUNNER),
    )
}

fn build_runner(root: &Path) -> Result<PathBuf, String> {
    let target_dir = root.join(RUNNER_BUILD_ROOT);
    fs::create_dir_all(&target_dir).map_err(|error| {
        format!(
            "create target-device runner build root {}: {error}",
            target_dir.display()
        )
    })?;
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env(FIXTURE_DEBUGINFO_ENV, "0")
        .args([
            "build",
            "-p",
            "acacia-target-device-runner",
            "--bin",
            "acacia-target-device-runner",
            "--message-format=json-render-diagnostics",
            "--target-dir",
        ])
        .arg(&target_dir);
    let artifacts = capture_cargo_artifacts(RUNNER_ARTIFACT.label, &RUNNER_ARTIFACT, &mut command)?;
    let [artifact] = <[PathBuf; 1]>::try_from(artifacts.into_iter().collect::<Vec<_>>()).map_err(
        |artifacts| {
            format!(
                "target-device runner build reported {} executables",
                artifacts.len()
            )
        },
    )?;
    contained(&artifact, &target_dir, RUNNER_ARTIFACT.label)
}

/// Packages the probe fixture for one target with the staged acceptance CLI
/// and publishes the package and the executable the runner launches.
pub(crate) fn stage_target_runtime_probe(args: Vec<String>) -> Result<(), String> {
    let probe = parse_probe_operands(&args)?;
    let root = super::workspace_root()?;
    let output = root.join(TARGET_RUNTIME_ROOT).join(probe.name());
    let project = output.join(PROJECT_DIRECTORY);
    let bin = output.join(BIN_DIRECTORY);
    remove_directory(&project)?;
    remove_directory(&bin)?;
    copy_probe_fixture(&root, &project)?;
    // The CLI finds its import worker only beside its own executable.
    let cli = bin.join(format!("acacia{}", std::env::consts::EXE_SUFFIX));
    publish_executable(
        "acceptance Acacia CLI",
        &root.join(ACCEPTANCE_ACACIA_CLI),
        &cli,
    )?;
    publish_executable(
        "import fixture worker",
        &root.join(IMPORT_FIXTURE_WORKER),
        &bin.join(format!(
            "acacia-import-worker{}",
            std::env::consts::EXE_SUFFIX
        )),
    )?;
    let artifact = build_probe(&cli, &project, probe)?;
    println!(
        "target-runtime probe bundle ID {PROBE_BUNDLE_ID} matches the {} build",
        probe.cli_target()
    );
    let package = root.join(probe.package());
    let executable = root.join(probe.executable());
    match probe {
        TargetRuntimeProbe::Android => {
            publish_executable("Android probe APK", &artifact, &package)?;
            let name = file_name(probe.executable());
            let library = project.join(name);
            extract_apk_library(&artifact, name, &library)?;
            publish_executable("Android probe runtime library", &library, &executable)
        }
        TargetRuntimeProbe::Ios => {
            let archive = project.join(file_name(probe.package()));
            archive_app(&artifact, &archive)?;
            publish_executable("iOS probe package", &archive, &package)?;
            publish_executable(
                "iOS probe executable",
                &artifact.join(file_name(probe.executable())),
                &executable,
            )
        }
    }
}

fn parse_probe_operands(args: &[String]) -> Result<TargetRuntimeProbe, String> {
    let probe = match args {
        [name, cli, worker] if cli == ACCEPTANCE_ACACIA_CLI && worker == IMPORT_FIXTURE_WORKER => {
            TargetRuntimeProbe::ALL
                .into_iter()
                .find(|probe| probe.name() == name)
        }
        _ => None,
    };
    probe.ok_or_else(|| {
        format!(
            "acceptance-target-runtime-probe requires <android|ios> {ACCEPTANCE_ACACIA_CLI} \
             {IMPORT_FIXTURE_WORKER}; received {args:?}"
        )
    })
}

fn copy_probe_fixture(root: &Path, project: &Path) -> Result<(), String> {
    let fixture = root.join(PROBE_FIXTURE);
    for relative in PROBE_FIXTURE_FILES {
        let destination = project.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
        fs::copy(fixture.join(relative), &destination)
            .map_err(|error| format!("copy probe fixture file {relative}: {error}"))?;
    }
    let manifest = project.join(PROBE_MANIFEST);
    let source = fs::read_to_string(&manifest)
        .map_err(|error| format!("read {}: {error}", manifest.display()))?;
    fs::write(&manifest, relocate_path_dependencies(&source)?)
        .map_err(|error| format!("write {}: {error}", manifest.display()))?;
    // The CLI's builds are not locked, so the copy resolves from the
    // workspace's own lock rather than from whatever is newest.
    fs::copy(root.join("Cargo.lock"), project.join(PROBE_LOCK))
        .map_err(|error| format!("seed the probe copy's Cargo.lock: {error}"))?;
    Ok(())
}

fn relocate_path_dependencies(manifest: &str) -> Result<String, String> {
    let dependencies = manifest.matches(FIXTURE_DEPENDENCY_ROOT).count();
    if dependencies == 0 || dependencies != manifest.matches("path = \"").count() {
        return Err(format!(
            "the probe manifest must name every path dependency through \
             `{FIXTURE_DEPENDENCY_ROOT}`"
        ));
    }
    Ok(manifest.replace(FIXTURE_DEPENDENCY_ROOT, COPY_DEPENDENCY_ROOT))
}

fn build_probe(cli: &Path, project: &Path, probe: TargetRuntimeProbe) -> Result<PathBuf, String> {
    let target = probe.cli_target();
    let output = Command::new(cli)
        .current_dir(project)
        .env(FIXTURE_DEBUGINFO_ENV, "0")
        .args(["test", "build", "--project"])
        .arg(project)
        .args(["--host", "player", "--target", target])
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("start the {target} probe build: {error}"))?;
    let artifact = probe_artifact(&output.stdout, target)?;
    if !output.status.success() {
        return Err(format!(
            "the {target} probe build exited with {}",
            output.status
        ));
    }
    contained(&artifact, project, "probe build artifact")
}

/// Reads the one JSON result `acacia test build` prints and returns the
/// packaged artifact when it is the probe's bundle for `target`.
fn probe_artifact(stdout: &[u8], target: &str) -> Result<PathBuf, String> {
    let result = serde_json::from_slice::<Value>(stdout).map_err(|error| {
        format!(
            "the {target} probe build did not print one JSON result ({error}): {}",
            String::from_utf8_lossy(stdout)
        )
    })?;
    if let Some(failure) = result.get("Err") {
        return Err(format!("the {target} probe build failed: {failure}"));
    }
    let image = result
        .get("Ok")
        .ok_or_else(|| format!("the {target} probe build printed no image: {result}"))?;
    let field = |name: &str| image.get(name).and_then(Value::as_str);
    if field("target") != Some(target) {
        return Err(format!(
            "the {target} probe build reported target {:?}",
            image.get("target")
        ));
    }
    if field("bundle_id") != Some(PROBE_BUNDLE_ID) {
        return Err(format!(
            "the {target} probe build reported bundle ID {:?}, not {PROBE_BUNDLE_ID}",
            image.get("bundle_id")
        ));
    }
    field("artifact")
        .map(PathBuf::from)
        .ok_or_else(|| format!("the {target} probe build reported no artifact: {image}"))
}

fn extract_apk_library(apk: &Path, name: &str, library: &Path) -> Result<(), String> {
    let entry = format!("lib/arm64-v8a/{name}");
    let file = fs::File::create(library)
        .map_err(|error| format!("create {}: {error}", library.display()))?;
    let status = Command::new("unzip")
        .arg("-p")
        .arg(apk)
        .arg(&entry)
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(Stdio::inherit())
        .status()
        .map_err(|error| format!("run unzip: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "unzip could not extract {entry} from {} ({status})",
            apk.display()
        ))
    }
}

fn archive_app(app: &Path, archive: &Path) -> Result<(), String> {
    let status = Command::new("/usr/bin/ditto")
        .args(["-c", "-k", "--norsrc", "--keepParent"])
        .arg(app)
        .arg(archive)
        .stdin(Stdio::null())
        .status()
        .map_err(|error| format!("run ditto: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "ditto could not archive {} ({status})",
            app.display()
        ))
    }
}

fn file_name(relative: &'static str) -> &'static str {
    relative.rsplit('/').next().unwrap_or(relative)
}

fn contained(path: &Path, root: &Path, label: &str) -> Result<PathBuf, String> {
    let path = fs::canonicalize(path)
        .map_err(|error| format!("canonicalize {label} {}: {error}", path.display()))?;
    let root = fs::canonicalize(root)
        .map_err(|error| format!("canonicalize {}: {error}", root.display()))?;
    if path.starts_with(&root) {
        Ok(path)
    } else {
        Err(format!(
            "{label} {} escapes {}",
            path.display(),
            root.display()
        ))
    }
}

fn remove_directory(directory: &Path) -> Result<(), String> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(format!("remove {}: {error}", directory.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "tests/target_device_artifacts/mod.rs"]
mod tests;

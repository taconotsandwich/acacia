use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead as _, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde_json::Value;

#[cfg(windows)]
pub(crate) const ACCEPTANCE_TEST_WORKER: &str =
    "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test.exe";
#[cfg(not(windows))]
pub(crate) const ACCEPTANCE_TEST_WORKER: &str =
    "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test";

#[cfg(windows)]
pub(crate) const ACCEPTANCE_WASM_BINDGEN: &str =
    "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen.exe";
#[cfg(not(windows))]
pub(crate) const ACCEPTANCE_WASM_BINDGEN: &str =
    "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen";

const TEST_BUILD_ROOT: &str = "target";
const WASM_BINDGEN_PACKAGE: &str = "wasm-bindgen";

pub(crate) fn stage_test_worker(args: Vec<String>) -> Result<(), String> {
    require_no_args("acceptance-test-worker", &args)?;
    let root = super::workspace_root()?;
    let source = build_test_worker(&root)?;
    copy_executable(&source, &root.join(ACCEPTANCE_TEST_WORKER))
}

pub(crate) fn stage_wasm_bindgen(args: Vec<String>) -> Result<(), String> {
    require_no_args("acceptance-wasm-bindgen", &args)?;
    let root = super::workspace_root()?;
    let lock = fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|error| format!("read workspace Cargo.lock: {error}"))?;
    let version = locked_wasm_bindgen_version(&lock)?;
    let install_root = root.join("target/acacia-dev/acceptance-wasm-bindgen");
    fs::create_dir_all(&install_root).map_err(|error| {
        format!(
            "create wasm-bindgen installation root {}: {error}",
            install_root.display()
        )
    })?;
    let status = Command::new("cargo")
        .current_dir(&root)
        .args([
            "install",
            "wasm-bindgen-cli",
            "--version",
            &format!("={version}"),
            "--locked",
            "--force",
            "--root",
        ])
        .arg(&install_root)
        .status()
        .map_err(|error| format!("start locked wasm-bindgen installation: {error}"))?;
    if !status.success() {
        return Err(format!(
            "install wasm-bindgen-cli {version} failed with {status}"
        ));
    }
    validate_wasm_bindgen(&root.join(ACCEPTANCE_WASM_BINDGEN), &version)
}

fn require_no_args(command: &str, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!("{command} accepts no arguments; received {args:?}"))
    }
}

fn build_test_worker(root: &Path) -> Result<PathBuf, String> {
    let target_dir = root.join(TEST_BUILD_ROOT);
    fs::create_dir_all(&target_dir).map_err(|error| {
        format!(
            "create acceptance-test build root {}: {error}",
            target_dir.display()
        )
    })?;
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args([
            "test",
            "-p",
            "acacia-acceptance",
            "--lib",
            "--no-run",
            "--message-format=json-render-diagnostics",
            "--target-dir",
        ])
        .arg(&target_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|error| format!("start acceptance-test worker build: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "acceptance-test worker build has no stdout pipe".to_owned())?;
    let mut artifacts = BTreeSet::new();
    let mut build_finished = None;
    for line in BufReader::new(stdout).lines() {
        let line =
            line.map_err(|error| format!("read acceptance-test worker build output: {error}"))?;
        match serde_json::from_str::<Value>(&line) {
            Ok(message) => observe_cargo_message(&message, &mut artifacts, &mut build_finished)?,
            Err(_) if !line.trim().is_empty() => eprintln!("{line}"),
            Err(_) => {}
        }
    }
    let status = child
        .wait()
        .map_err(|error| format!("wait for acceptance-test worker build: {error}"))?;
    if !status.success() {
        return Err(format!("acceptance-test worker build failed with {status}"));
    }
    if build_finished != Some(true) {
        return Err(format!(
            "acceptance-test worker build omitted a successful build-finished message: \
             {build_finished:?}"
        ));
    }
    if artifacts.len() != 1 {
        return Err(
            "acceptance-test worker build did not identify exactly one libtest executable"
                .to_owned(),
        );
    }
    let artifact = artifacts
        .into_iter()
        .next()
        .expect("one-element artifact set has one value");
    let artifact = fs::canonicalize(&artifact).map_err(|error| {
        format!(
            "canonicalize acceptance-test worker {}: {error}",
            artifact.display()
        )
    })?;
    let canonical_target = fs::canonicalize(target_dir)
        .map_err(|error| format!("canonicalize acceptance-test build root: {error}"))?;
    if !artifact.starts_with(&canonical_target) {
        return Err(format!(
            "acceptance-test worker {} escapes build root {}",
            artifact.display(),
            canonical_target.display()
        ));
    }
    Ok(artifact)
}

fn observe_cargo_message(
    message: &Value,
    artifacts: &mut BTreeSet<PathBuf>,
    build_finished: &mut Option<bool>,
) -> Result<(), String> {
    match message.get("reason").and_then(Value::as_str) {
        Some("compiler-artifact") if is_acceptance_libtest_artifact(message) => {
            let executable = message
                .get("executable")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    "acceptance libtest compiler artifact has no executable path".to_owned()
                })?;
            artifacts.insert(PathBuf::from(executable));
        }
        Some("compiler-message") => {
            if let Some(rendered) = message
                .get("message")
                .and_then(|value| value.get("rendered"))
                .and_then(Value::as_str)
            {
                eprint!("{rendered}");
            }
        }
        Some("build-finished") => {
            let success = message
                .get("success")
                .and_then(Value::as_bool)
                .ok_or_else(|| "Cargo build-finished message has no success value".to_owned())?;
            if build_finished.replace(success).is_some() {
                return Err("Cargo emitted more than one build-finished message".to_owned());
            }
        }
        _ => {}
    }
    Ok(())
}

fn is_acceptance_libtest_artifact(message: &Value) -> bool {
    message
        .get("target")
        .and_then(|target| target.get("name"))
        .and_then(Value::as_str)
        == Some("acacia_acceptance")
        && message
            .get("target")
            .and_then(|target| target.get("kind"))
            .and_then(Value::as_array)
            .is_some_and(|kinds| kinds.iter().any(|kind| kind.as_str() == Some("lib")))
        && message
            .get("profile")
            .and_then(|profile| profile.get("test"))
            .and_then(Value::as_bool)
            == Some(true)
}

fn copy_executable(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = fs::metadata(source).map_err(|error| {
        format!(
            "inspect acceptance-test worker {}: {error}",
            source.display()
        )
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "acceptance-test worker {} is not a nonempty regular file",
            source.display()
        ));
    }
    let parent = destination.parent().ok_or_else(|| {
        format!(
            "acceptance-test destination {} has no parent",
            destination.display()
        )
    })?;
    fs::create_dir_all(parent).map_err(|error| {
        format!(
            "create acceptance-test destination {}: {error}",
            parent.display()
        )
    })?;
    let temporary = parent.join(format!(
        ".acacia-acceptance-test-{}.tmp",
        std::process::id()
    ));
    remove_generated_file(&temporary)?;
    fs::copy(source, &temporary).map_err(|error| {
        format!(
            "copy acceptance-test worker {} to {}: {error}",
            source.display(),
            temporary.display()
        )
    })?;
    fs::set_permissions(&temporary, metadata.permissions()).map_err(|error| {
        format!(
            "preserve acceptance-test worker permissions at {}: {error}",
            temporary.display()
        )
    })?;
    fs::File::open(&temporary)
        .and_then(|file| file.sync_all())
        .map_err(|error| {
            format!(
                "synchronize acceptance-test worker {}: {error}",
                temporary.display()
            )
        })?;
    remove_generated_file(destination)?;
    fs::rename(&temporary, destination).map_err(|error| {
        format!(
            "publish acceptance-test worker {}: {error}",
            destination.display()
        )
    })?;
    let published = fs::metadata(destination).map_err(|error| {
        format!(
            "inspect published acceptance-test worker {}: {error}",
            destination.display()
        )
    })?;
    if published.is_file() && published.len() == metadata.len() {
        Ok(())
    } else {
        Err(format!(
            "published acceptance-test worker {} does not retain its source size",
            destination.display()
        ))
    }
}

fn remove_generated_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove generated file {}: {error}", path.display())),
    }
}

fn locked_wasm_bindgen_version(lock: &str) -> Result<String, String> {
    let document = lock
        .parse::<toml::Value>()
        .map_err(|error| format!("parse workspace Cargo.lock: {error}"))?;
    let packages = document
        .get("package")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "workspace Cargo.lock has no package inventory".to_owned())?;
    let versions = packages
        .iter()
        .filter(|package| {
            package.get("name").and_then(toml::Value::as_str) == Some(WASM_BINDGEN_PACKAGE)
        })
        .filter_map(|package| package.get("version").and_then(toml::Value::as_str))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if versions.len() != 1 {
        return Err(
            "workspace Cargo.lock must bind exactly one wasm-bindgen package version".to_owned(),
        );
    }
    Ok(versions
        .into_iter()
        .next()
        .expect("one-element version set has one value"))
}

fn validate_wasm_bindgen(executable: &Path, version: &str) -> Result<(), String> {
    let metadata = fs::metadata(executable).map_err(|error| {
        format!(
            "inspect installed wasm-bindgen {}: {error}",
            executable.display()
        )
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "installed wasm-bindgen {} is not a nonempty regular file",
            executable.display()
        ));
    }
    let output = Command::new(executable)
        .arg("--version")
        .output()
        .map_err(|error| format!("run installed wasm-bindgen --version: {error}"))?;
    let expected = format!("wasm-bindgen {version}\n");
    if output.status.success() && output.stdout == expected.as_bytes() && output.stderr.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "installed wasm-bindgen did not report exact version {version}: status={}, \
             stdout={:?}, stderr={:?}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_messages_select_only_the_acceptance_libtest_executable() {
        let mut artifacts = BTreeSet::new();
        let mut finished = None;
        for message in [
            serde_json::json!({
                "reason": "compiler-artifact",
                "target": { "name": "dependency", "kind": ["lib"] },
                "profile": { "test": true },
                "executable": "/tmp/dependency"
            }),
            serde_json::json!({
                "reason": "compiler-artifact",
                "target": { "name": "acacia_acceptance", "kind": ["lib"] },
                "profile": { "test": false },
                "executable": "/tmp/not-a-test"
            }),
            serde_json::json!({
                "reason": "compiler-artifact",
                "target": { "name": "acacia_acceptance", "kind": ["lib"] },
                "profile": { "test": true },
                "executable": "/tmp/acacia-acceptance-test"
            }),
            serde_json::json!({ "reason": "build-finished", "success": true }),
        ] {
            observe_cargo_message(&message, &mut artifacts, &mut finished).unwrap();
        }
        assert_eq!(
            artifacts,
            BTreeSet::from([PathBuf::from("/tmp/acacia-acceptance-test")])
        );
        assert_eq!(finished, Some(true));
    }

    #[test]
    fn duplicate_build_finished_messages_are_rejected() {
        let mut artifacts = BTreeSet::new();
        let mut finished = None;
        let message = serde_json::json!({ "reason": "build-finished", "success": true });
        observe_cargo_message(&message, &mut artifacts, &mut finished).unwrap();
        assert!(observe_cargo_message(&message, &mut artifacts, &mut finished).is_err());
    }

    #[test]
    fn locked_wasm_bindgen_requires_one_exact_version() {
        let lock = r#"
version = 4

[[package]]
name = "wasm-bindgen"
version = "0.2.126"
"#;
        assert_eq!(locked_wasm_bindgen_version(lock).unwrap(), "0.2.126");
        assert!(locked_wasm_bindgen_version("version = 4").is_err());
        assert!(locked_wasm_bindgen_version(
            r#"
version = 4
[[package]]
name = "wasm-bindgen"
version = "0.2.125"
[[package]]
name = "wasm-bindgen"
version = "0.2.126"
"#
        )
        .is_err());
    }

    #[test]
    fn artifact_commands_reject_positional_arguments() {
        assert!(require_no_args("acceptance-test-worker", &[]).is_ok());
        assert!(require_no_args("acceptance-test-worker", &["extra".to_owned()]).is_err());
    }
}

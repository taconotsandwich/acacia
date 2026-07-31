use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::test_artifacts::{capture_cargo_artifacts, publish_executable, CargoArtifactSelector};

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
const ACCEPTANCE_LIBTEST: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "acceptance libtest",
    target_names: &["acacia_acceptance"],
    target_kind: "lib",
    test_profile: true,
};

pub(crate) fn stage_test_worker(args: Vec<String>) -> Result<(), String> {
    require_no_args("acceptance-test-worker", &args)?;
    let root = super::workspace_root()?;
    let source = build_test_worker(&root)?;
    publish_executable(
        "acceptance-test worker",
        &source,
        &root.join(ACCEPTANCE_TEST_WORKER),
    )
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
        .arg(&target_dir);
    let artifacts =
        capture_cargo_artifacts("acceptance-test worker", &ACCEPTANCE_LIBTEST, &mut command)?;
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

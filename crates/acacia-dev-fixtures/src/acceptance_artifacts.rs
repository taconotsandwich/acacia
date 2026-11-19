use std::{collections::BTreeSet, fs, path::Path, process::Command};

use acacia_dev_support::workspace_artifacts::{ArtifactKind, require_produced};

#[cfg(windows)]
pub const ACCEPTANCE_TEST_WORKER: &str =
    "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test.exe";
#[cfg(not(windows))]
pub const ACCEPTANCE_TEST_WORKER: &str =
    "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test";

#[cfg(windows)]
pub const ACCEPTANCE_WASM_BINDGEN: &str =
    "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen.exe";
#[cfg(not(windows))]
pub const ACCEPTANCE_WASM_BINDGEN: &str =
    "target/acacia-dev/acceptance-wasm-bindgen/bin/wasm-bindgen";

/// The folder the CLI installs into, and its build folder, which no other
/// command reads or writes.
const WASM_BINDGEN_ROOT: &str = "target/acacia-dev/acceptance-wasm-bindgen";
pub const WASM_BINDGEN_BUILD: &str = "target/acacia-dev/acceptance-wasm-bindgen/build";

const WASM_BINDGEN_PACKAGE: &str = "wasm-bindgen";

/// Installs the wasm-bindgen CLI that Cargo.lock pins, unless the staged one
/// already reports that version.
pub fn stage_wasm_bindgen(args: Vec<String>) -> Result<(), String> {
    require_no_args("acceptance-wasm-bindgen", &args)?;
    let root = acacia_dev_support::workspace_root()?;
    let lock = fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|error| format!("read workspace Cargo.lock: {error}"))?;
    let version = locked_wasm_bindgen_version(&lock)?;
    let executable = root.join(ACCEPTANCE_WASM_BINDGEN);
    if validate_wasm_bindgen(&executable, &version).is_err() {
        install_wasm_bindgen(&root, &version)?;
        validate_wasm_bindgen(&executable, &version)?;
    }
    require_produced(&root, ACCEPTANCE_WASM_BINDGEN, ArtifactKind::Executable)
}

fn install_wasm_bindgen(root: &Path, version: &str) -> Result<(), String> {
    let install_root = root.join(WASM_BINDGEN_ROOT);
    fs::create_dir_all(&install_root).map_err(|error| {
        format!(
            "create wasm-bindgen installation root {}: {error}",
            install_root.display()
        )
    })?;
    let status = Command::new("cargo")
        .current_dir(root)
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
        // A kept build folder, where a reinstall reuses what the last one compiled.
        .arg("--target-dir")
        .arg(root.join(WASM_BINDGEN_BUILD))
        .status()
        .map_err(|error| format!("start locked wasm-bindgen installation: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "install wasm-bindgen-cli {version} failed with {status}"
        ))
    }
}

pub fn require_no_args(command: &str, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!("{command} accepts no arguments; received {args:?}"))
    }
}

fn locked_wasm_bindgen_version(lock: &str) -> Result<String, String> {
    let document = toml::from_str::<toml::Value>(lock)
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
#[path = "tests/acceptance_artifacts/mod.rs"]
mod tests;

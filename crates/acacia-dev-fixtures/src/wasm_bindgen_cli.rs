//! The wasm-bindgen CLI that `Cargo.lock` pins, which the web steps and the
//! benchmarks that bind wasm read.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use acacia_dev_support::{
    WorkspaceRootError,
    workspace_artifacts::{ArtifactKind, WorkspaceArtifactError, require_produced},
};

#[derive(Debug, thiserror::Error)]
pub enum WasmBindgenError {
    #[error("{command} accepts no arguments; received {received:?}")]
    UnexpectedArgs { command: String, received: Vec<String> },
    #[error("{0}")]
    WorkspaceRoot(#[from] WorkspaceRootError),
    #[error("{0}")]
    WorkspaceArtifact(#[from] WorkspaceArtifactError),
    #[error("read workspace Cargo.lock: {0}")]
    ReadCargoLock(#[source] io::Error),
    #[error("parse workspace Cargo.lock: {0}")]
    ParseCargoLock(#[source] toml::de::Error),
    #[error("workspace Cargo.lock has no package inventory")]
    MissingLockPackageInventory,
    #[error("workspace Cargo.lock must bind exactly one wasm-bindgen package version")]
    InvalidWasmBindgenVersionCount,
    #[error("create wasm-bindgen installation root {}: {source}", path.display())]
    CreateInstallRoot {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("start locked wasm-bindgen installation: {0}")]
    InstallSpawn(#[source] io::Error),
    #[error("install wasm-bindgen-cli {version} failed with {status}")]
    InstallNonZeroExit { version: String, status: ExitStatus },
    #[error("inspect installed wasm-bindgen {}: {source}", path.display())]
    InspectInstalled {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("installed wasm-bindgen {} is not a nonempty regular file", path.display())]
    InvalidInstalledFile { path: PathBuf },
    #[error("run installed wasm-bindgen --version: {0}")]
    VersionSpawn(#[source] io::Error),
    #[error("installed wasm-bindgen --version failed with {status}: stderr={stderr:?}")]
    VersionNonZeroExit { status: ExitStatus, stderr: String },
    #[error(
        "installed wasm-bindgen did not report exact version {version}: \
         stdout={stdout:?}, stderr={stderr:?}"
    )]
    VersionMismatch {
        version: String,
        stdout: String,
        stderr: String,
    },
}

#[cfg(windows)]
const WASM_BINDGEN: &str = "target/acacia-dev/wasm-bindgen/bin/wasm-bindgen.exe";
#[cfg(not(windows))]
const WASM_BINDGEN: &str = "target/acacia-dev/wasm-bindgen/bin/wasm-bindgen";

/// The folder the CLI installs into, and its build folder, which no other
/// command reads or writes.
const WASM_BINDGEN_ROOT: &str = "target/acacia-dev/wasm-bindgen";
pub const WASM_BINDGEN_BUILD: &str = "target/acacia-dev/wasm-bindgen/build";

const WASM_BINDGEN_PACKAGE: &str = "wasm-bindgen";

/// Installs the wasm-bindgen CLI that Cargo.lock pins, unless the staged one
/// already reports that version.
pub fn stage_wasm_bindgen(args: Vec<String>) -> Result<(), WasmBindgenError> {
    require_no_args("wasm-bindgen", &args)?;
    let root = acacia_dev_support::workspace_root()?;
    let lock = fs::read_to_string(root.join("Cargo.lock")).map_err(WasmBindgenError::ReadCargoLock)?;
    let version = locked_wasm_bindgen_version(&lock)?;
    let executable = root.join(WASM_BINDGEN);
    if validate_wasm_bindgen(&executable, &version).is_err() {
        install_wasm_bindgen(&root, &version)?;
        validate_wasm_bindgen(&executable, &version)?;
    }
    require_produced(&root, WASM_BINDGEN, ArtifactKind::Executable)?;
    Ok(())
}

fn install_wasm_bindgen(root: &Path, version: &str) -> Result<(), WasmBindgenError> {
    let install_root = root.join(WASM_BINDGEN_ROOT);
    fs::create_dir_all(&install_root).map_err(|source| WasmBindgenError::CreateInstallRoot {
        path: install_root.clone(),
        source,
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
        .map_err(WasmBindgenError::InstallSpawn)?;
    if status.success() {
        Ok(())
    } else {
        Err(WasmBindgenError::InstallNonZeroExit {
            version: version.to_owned(),
            status,
        })
    }
}

pub fn require_no_args(command: &str, args: &[String]) -> Result<(), WasmBindgenError> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(WasmBindgenError::UnexpectedArgs {
            command: command.to_owned(),
            received: args.to_vec(),
        })
    }
}

fn locked_wasm_bindgen_version(lock: &str) -> Result<String, WasmBindgenError> {
    let document = toml::from_str::<toml::Value>(lock).map_err(WasmBindgenError::ParseCargoLock)?;
    let packages = document
        .get("package")
        .and_then(toml::Value::as_array)
        .ok_or(WasmBindgenError::MissingLockPackageInventory)?;
    let versions = packages
        .iter()
        .filter(|package| package.get("name").and_then(toml::Value::as_str) == Some(WASM_BINDGEN_PACKAGE))
        .filter_map(|package| package.get("version").and_then(toml::Value::as_str))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if versions.len() != 1 {
        return Err(WasmBindgenError::InvalidWasmBindgenVersionCount);
    }
    Ok(versions
        .into_iter()
        .next()
        .expect("one-element version set has one value"))
}

fn validate_wasm_bindgen(executable: &Path, version: &str) -> Result<(), WasmBindgenError> {
    let metadata = fs::metadata(executable).map_err(|source| WasmBindgenError::InspectInstalled {
        path: executable.to_path_buf(),
        source,
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(WasmBindgenError::InvalidInstalledFile {
            path: executable.to_path_buf(),
        });
    }
    let output = Command::new(executable)
        .arg("--version")
        .output()
        .map_err(WasmBindgenError::VersionSpawn)?;
    if !output.status.success() {
        return Err(WasmBindgenError::VersionNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    let expected = format!("wasm-bindgen {version}\n");
    if output.stdout == expected.as_bytes() && output.stderr.is_empty() {
        Ok(())
    } else {
        Err(WasmBindgenError::VersionMismatch {
            version: version.to_owned(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

#[cfg(test)]
#[path = "tests/wasm_bindgen_cli/mod.rs"]
mod tests;

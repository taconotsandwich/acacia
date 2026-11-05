use acacia_process_supervisor::run_captured;
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use serde::Deserialize;

use crate::{
    bounded_file::read_bounded_nofollow_regular_file,
    executable_artifact::{HostedExecutableArtifact, RequiredExecutableArtifact},
};

pub(super) const LOCKED_WASM_BINDGEN_VERSION: &str = "0.2.130";
const CARGO_LOCK_LIMIT: u64 = 8 * 1024 * 1024;

pub(super) struct PreparedWasmBindgen {
    hosted: HostedExecutableArtifact,
}

impl PreparedWasmBindgen {
    pub(super) fn identity(&self) -> &crate::executable_artifact::ExecutableFileIdentity {
        self.hosted.identity()
    }

    pub(super) fn canonical_path(&self) -> &Path {
        self.hosted.canonical_path()
    }

    pub(super) fn validate_unchanged(
        &self,
        retained: &RequiredExecutableArtifact,
    ) -> Result<(), String> {
        self.hosted
            .validate_unchanged(retained)
            .map_err(|error| format!("validate seeded wasm-bindgen executable: {error}"))
    }
}

pub(super) fn prepare_wasm_bindgen(
    workspace_root: &Path,
    retained: &RequiredExecutableArtifact,
) -> Result<PreparedWasmBindgen, String> {
    require_locked_workspace_version()?;
    validate_version(retained.canonical_path(), "retained wasm-bindgen")?;
    let relative = Path::new(acacia_paths::PROJECT_MACHINE_LOCAL_DIR)
        .join(acacia_paths::PROJECT_CACHE_DIR)
        .join("tools")
        .join("wasm-bindgen")
        .join(LOCKED_WASM_BINDGEN_VERSION)
        .join("bin");
    let bin = create_real_directory_chain(workspace_root, &relative)?;
    let hosted = retained
        .copy_into(&bin)
        .map_err(|error| format!("seed exact wasm-bindgen into isolated cache: {error}"))?;
    validate_version(hosted.canonical_path(), "seeded wasm-bindgen")?;
    Ok(PreparedWasmBindgen { hosted })
}

fn require_locked_workspace_version() -> Result<(), String> {
    let lock_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    let bytes = read_bounded_nofollow_regular_file(
        &lock_path,
        "workspace Cargo.lock",
        CARGO_LOCK_LIMIT,
        None,
    )
    .map_err(|error| error.to_string())?;
    let source =
        std::str::from_utf8(&bytes).map_err(|_| "workspace Cargo.lock is not UTF-8".to_owned())?;
    let lock = toml::from_str::<CargoLock>(source)
        .map_err(|error| format!("parse workspace Cargo.lock: {error}"))?;
    let versions = lock
        .package
        .iter()
        .filter(|package| package.name == "wasm-bindgen")
        .map(|package| package.version.as_str())
        .collect::<Vec<_>>();
    if versions != [LOCKED_WASM_BINDGEN_VERSION] {
        return Err(format!(
            "workspace Cargo.lock binds wasm-bindgen versions {versions:?}, expected exactly \
             {LOCKED_WASM_BINDGEN_VERSION}"
        ));
    }
    Ok(())
}

fn validate_version(executable: &Path, label: &str) -> Result<(), String> {
    let mut command = Command::new(executable);
    command
        .arg("--version")
        .env_clear()
        .stdin(Stdio::null())
        .current_dir(
            executable
                .parent()
                .ok_or_else(|| format!("{label} has no parent directory"))?,
        );
    let output = run_captured(
        &mut command,
        &format!("{label} version probe"),
        Some(std::time::Instant::now() + Duration::from_secs(30)),
        &|| false,
    )
    .map_err(|error| error.to_string())?;
    let expected = format!("wasm-bindgen {LOCKED_WASM_BINDGEN_VERSION}\n");
    if !output.status.success() || output.stdout != expected.as_bytes() || !output.stderr.is_empty()
    {
        return Err(format!(
            "{label} does not report exact locked version {LOCKED_WASM_BINDGEN_VERSION}: status \
             {}, stdout {:?}, stderr {:?}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn create_real_directory_chain(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("canonicalize Web workspace root: {error}"))?;
    if canonical_root != root {
        return Err(format!(
            "Web workspace root `{}` is not canonical `{}`",
            root.display(),
            canonical_root.display()
        ));
    }
    let mut current = canonical_root;
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err(format!(
                "wasm-bindgen cache path `{}` is not a normal relative path",
                relative.display()
            ));
        };
        current.push(component);
        match current.symlink_metadata() {
            Ok(metadata) if !metadata.file_type().is_dir() => {
                return Err(format!(
                    "wasm-bindgen cache component `{}` is not a real directory",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    format!(
                        "create wasm-bindgen cache component `{}`: {error}",
                        current.display()
                    )
                })?;
            }
            Err(error) => {
                return Err(format!(
                    "inspect wasm-bindgen cache component `{}`: {error}",
                    current.display()
                ));
            }
        }
        let canonical = current.canonicalize().map_err(|error| {
            format!(
                "canonicalize wasm-bindgen cache component `{}`: {error}",
                current.display()
            )
        })?;
        if canonical != current {
            return Err(format!(
                "wasm-bindgen cache component `{}` resolves to `{}`",
                current.display(),
                canonical.display()
            ));
        }
    }
    Ok(current)
}

#[derive(Deserialize)]
struct CargoLock {
    package: Vec<CargoLockPackage>,
}

#[derive(Deserialize)]
struct CargoLockPackage {
    name: String,
    version: String,
}

#[cfg(test)]
#[path = "../../tests/scenario/reviewed_platform_build/wasm_bindgen_host/mod.rs"]
mod tests;

use std::path::{Path, PathBuf};

use crate::error::BuildError as CliError;

use super::{workspace_root, BuildContext, BuildProfile};

pub(super) fn run_wasm_bindgen(
    ctx: &BuildContext,
    wasm_path: &Path,
    out_dir: &Path,
) -> Result<(), CliError> {
    let bindgen = resolve_wasm_bindgen_cli(ctx)?;
    let output = std::process::Command::new(&bindgen)
        .arg("--target")
        .arg("web")
        .args(wasm_bindgen_profile_args(ctx.profile))
        .arg("--out-dir")
        .arg(out_dir)
        .arg("--out-name")
        .arg("acacia_runtime")
        .arg(wasm_path)
        .output()
        .map_err(|err| CliError::Other(format!("failed to run wasm-bindgen: {err}")))?;

    if output.status.success() {
        return Ok(());
    }

    Err(CliError::Other(format!(
        "{} failed:\n{}",
        bindgen.display(),
        String::from_utf8_lossy(&output.stderr)
    )))
}

fn wasm_bindgen_profile_args(profile: BuildProfile) -> &'static [&'static str] {
    match profile {
        BuildProfile::Dev => &[],
        BuildProfile::Release => &["--no-typescript"],
    }
}

fn resolve_wasm_bindgen_cli(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    let version = locked_wasm_bindgen_version()?;
    let root = ctx
        .cache_dir
        .join("tools")
        .join("wasm-bindgen")
        .join(&version);
    let binary = root.join("bin").join(wasm_bindgen_binary_name());
    if wasm_bindgen_binary_matches(&binary, &version) {
        return Ok(binary);
    }

    eprintln!(
        "  installing wasm-bindgen-cli {version} into {}",
        root.display()
    );
    std::fs::create_dir_all(&root)?;
    let mut command = std::process::Command::new("cargo");
    command
        .arg("install")
        .arg("wasm-bindgen-cli")
        .arg("--version")
        .arg(&version)
        .arg("--root")
        .arg(&root)
        .arg("--locked");
    super::cargo_jobs::append_explicit_jobs(&mut command);
    let status = command
        .status()
        .map_err(|err| CliError::Other(format!("failed to install wasm-bindgen-cli: {err}")))?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "cargo install wasm-bindgen-cli {version} failed"
        )));
    }
    if wasm_bindgen_binary_matches(&binary, &version) {
        Ok(binary)
    } else {
        Err(CliError::Other(format!(
            "installed wasm-bindgen-cli at {} does not report version {version}",
            binary.display()
        )))
    }
}

fn wasm_bindgen_binary_name() -> &'static str {
    if cfg!(windows) {
        "wasm-bindgen.exe"
    } else {
        "wasm-bindgen"
    }
}

fn wasm_bindgen_binary_matches(binary: &Path, version: &str) -> bool {
    if !binary.is_file() {
        return false;
    }
    let Ok(output) = std::process::Command::new(binary).arg("--version").output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.trim() == format!("wasm-bindgen {version}")
}

#[derive(serde::Deserialize)]
struct CargoLockFile {
    package: Vec<CargoLockPackage>,
}

#[derive(serde::Deserialize)]
struct CargoLockPackage {
    name: String,
    version: String,
}

fn locked_wasm_bindgen_version() -> Result<String, CliError> {
    let lock_path = workspace_root().join("Cargo.lock");
    let lock_text = std::fs::read_to_string(&lock_path).map_err(|err| {
        CliError::Other(format!(
            "failed to read workspace Cargo.lock at {}: {err}",
            lock_path.display()
        ))
    })?;
    locked_wasm_bindgen_version_from_str(&lock_text)
}

pub(super) fn locked_wasm_bindgen_version_from_str(lock_text: &str) -> Result<String, CliError> {
    let lock: CargoLockFile = toml::from_str(lock_text)
        .map_err(|err| CliError::Other(format!("failed to parse workspace Cargo.lock: {err}")))?;
    lock.package
        .into_iter()
        .find(|package| package.name == "wasm-bindgen")
        .map(|package| package.version)
        .ok_or_else(|| CliError::Other("workspace Cargo.lock has no wasm-bindgen package".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_wasm_bindgen_omits_typescript_declarations() {
        assert!(wasm_bindgen_profile_args(BuildProfile::Dev).is_empty());
        assert_eq!(
            wasm_bindgen_profile_args(BuildProfile::Release),
            &["--no-typescript"]
        );
    }
}

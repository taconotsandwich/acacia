use std::{
    format, fs,
    path::Path,
    process::Command,
    string::{String, ToString},
};

use crate::{EngineBuildIdentity, ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE};

/// Source checkouts own their current identity. Exported source distributions
/// carry the producer's stamp alongside Cargo.toml.
pub fn from_source(root: &Path) -> Result<EngineBuildIdentity, String> {
    if !root.join(".git").exists() {
        return read(&root.join(ENGINE_IDENTITY_FILE));
    }
    let top = git(root, &["rev-parse", "--show-toplevel"])?;
    let top = Path::new(top.trim())
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if top != root.canonicalize().map_err(|error| error.to_string())? {
        return Err("engine source must be the root of its Git checkout".into());
    }
    let commit = git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let status = git(
        root,
        &["status", "--porcelain=v1", "--untracked-files=normal"],
    )?;
    let manifest_path = root.join("crates/acacia-engine-identity/Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("read {}: {error}", manifest_path.display()))?;
    let manifest: toml::Value = toml::from_str(&manifest).map_err(|error| error.to_string())?;
    let version = manifest
        .get("package")
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .ok_or("engine identity package must declare its release version")?;
    EngineBuildIdentity::new(version.into(), commit.trim().into(), !status.is_empty())
        .map_err(String::from)
}

pub fn read(path: &Path) -> Result<EngineBuildIdentity, String> {
    let bytes = fs::read(path)
        .map_err(|error| format!("read engine identity {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("invalid engine identity {}: {error}", path.display()))
}

pub fn write(path: &Path, identity: &EngineBuildIdentity) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(identity).map_err(|error| error.to_string())?;
    if fs::read(path).ok().as_deref() != Some(&bytes) {
        fs::write(path, bytes)
            .map_err(|error| format!("write engine identity {}: {error}", path.display()))?;
    }
    Ok(())
}

pub fn configure(command: &mut Command, identity: &EngineBuildIdentity) -> Result<(), String> {
    let encoded = serde_json::to_string(identity).map_err(|error| error.to_string())?;
    command.env(ENGINE_IDENTITY_ENV, encoded);
    Ok(())
}

pub fn require_unchanged(root: &Path, expected: &EngineBuildIdentity) -> Result<(), String> {
    let actual = from_source(root)?;
    if &actual != expected {
        return Err(format!(
            "engine identity changed during compilation: expected {expected}, found {actual}; rebuild with stable engine sources"
        ));
    }
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        // A caller's Git environment must not redirect identity to a game repo.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .map_err(|error| format!("read engine Git identity: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "read engine Git identity: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use serde::Serialize;

use super::{play_image::PlayImageBuildError, EngineSource};

#[derive(Clone, Serialize)]
struct Toolchain {
    selection: Option<OsString>,
    rustc: String,
    cargo: String,
    host: String,
}

pub(super) fn directory(
    engine: &EngineSource,
    working_dir: &Path,
    target: Option<&str>,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<PathBuf, PlayImageBuildError> {
    let (rustc, selection) = version(
        ("RUSTC", "rustc", "-vV"),
        engine,
        working_dir,
        deadline,
        should_cancel,
    )?;
    let (cargo, _) = version(
        ("CARGO", "cargo", "--version"),
        engine,
        working_dir,
        deadline,
        should_cancel,
    )?;
    let host = rustc
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .filter(|host| !host.is_empty())
        .ok_or_else(|| "Rust compiler did not report a host target".to_owned())?
        .to_owned();
    let toolchain = Toolchain {
        selection,
        rustc,
        cargo,
        host,
    };
    let paths = acacia_paths::AcaciaPaths::discover().map_err(|error| error.to_string())?;
    Ok(paths
        .native_build_cache_dir()
        .join(key(engine, &toolchain, target)?))
}

fn key(
    engine: &EngineSource,
    toolchain: &Toolchain,
    target: Option<&str>,
) -> Result<String, PlayImageBuildError> {
    let source = engine
        .root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let encoded = serde_json::to_vec(&(
        &engine.identity,
        source,
        toolchain,
        target.unwrap_or(&toolchain.host),
    ))
    .map_err(|error| error.to_string())?;
    Ok(acacia_asset::hash_bytes(&encoded).to_string())
}

fn version(
    program: (&str, &str, &str),
    engine: &EngineSource,
    working_dir: &Path,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(String, Option<OsString>), PlayImageBuildError> {
    let (variable, fallback, flag) = program;
    let mut command = Command::new(std::env::var_os(variable).unwrap_or_else(|| fallback.into()));
    command.arg(flag).current_dir(working_dir);
    acacia_engine_identity::toolchain::configure(&mut command, &engine.root)?;
    let selection = command
        .get_envs()
        .find(|(name, _)| *name == "RUSTUP_TOOLCHAIN")
        .and_then(|(_, value)| value.map(OsString::from))
        .or_else(|| std::env::var_os("RUSTUP_TOOLCHAIN"));
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        &format!("identify {fallback} for shared native builds"),
        deadline,
        should_cancel,
    )?;
    if !output.status.success() {
        return Err(format!(
            "identify {fallback} for shared native builds: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    let version = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    Ok((version, selection))
}

#[cfg(test)]
#[path = "../tests/native_plugins/shared_build.rs"]
mod tests;

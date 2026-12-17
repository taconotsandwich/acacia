use super::{EngineSource, PlayImageBenchmarkError};
use crate::native_plugins::engine_snapshot::{self, inventory};
use acacia_asset::hash_file;
use acacia_engine_identity::{ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE, capture};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const VERSION: u8 = 0;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    engine: EngineSource,
    files: BTreeMap<PathBuf, String>,
    host_sha256: String,
}

pub fn prepare(root: &Path, destination: &Path) -> Result<PathBuf, PlayImageBenchmarkError> {
    let root = root.canonicalize()?;
    fs::create_dir_all(destination)?;
    let destination = destination.canonicalize()?;
    if destination.starts_with(&root) {
        return Err(PlayImageBenchmarkError::DestinationInsideCheckout);
    }
    let engine = destination.join("engine");
    let (mut engine_source, files) = retain(&root, &engine)?;
    let build = destination.join("host-build");
    fs::create_dir(&build)?;
    let mut command = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .current_dir(&engine)
        .args([
            "build",
            "--locked",
            "--offline",
            "--release",
            "--message-format=json",
            "-p",
            "acacia-project",
            "--example",
            "play_image_reuse",
            "--features",
            "benchmarks",
            "--target-dir",
        ])
        .arg(&build)
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_BUILD_BUILD_DIR", build.join("intermediates"))
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove(ENGINE_IDENTITY_ENV);
    acacia_engine_identity::toolchain::configure(&mut command, &engine)?;
    let output = command.output()?;
    fs::write(destination.join("host-build.stdout.jsonl"), &output.stdout)?;
    fs::write(destination.join("host-build.stderr.txt"), &output.stderr)?;
    if !output.status.success() {
        return Err(PlayImageBenchmarkError::HostBuildNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    if inventory(&engine)? != files {
        return Err(PlayImageBenchmarkError::BuildChangedSource);
    }
    let executable = destination.join(host_name());
    fs::copy(
        build
            .join("release/examples")
            .join(format!("play_image_reuse{}", env::consts::EXE_SUFFIX)),
        &executable,
    )?;
    engine_source.root = PathBuf::from("engine");
    let snapshot = Snapshot {
        version: VERSION,
        engine: engine_source,
        files,
        host_sha256: hash_file(&executable)?.to_string(),
    };
    fs::write(destination.join("source.json"), serde_json::to_vec_pretty(&snapshot)?)?;
    fs::remove_dir_all(build)?;
    retained_host(&destination)
}

fn retain(root: &Path, engine: &Path) -> Result<(EngineSource, BTreeMap<PathBuf, String>), PlayImageBenchmarkError> {
    let retained = engine_snapshot::retain(root, engine)?;
    capture::write(&engine.join(ENGINE_IDENTITY_FILE), &retained.identity)?;
    let files = inventory(engine)?;
    Ok((
        EngineSource {
            root: engine.to_path_buf(),
            identity: retained.identity,
        },
        files,
    ))
}

pub fn retained_host(destination: &Path) -> Result<PathBuf, PlayImageBenchmarkError> {
    let destination = destination.canonicalize()?;
    let snapshot: Snapshot = serde_json::from_slice(&fs::read(destination.join("source.json"))?)?;
    let engine = destination.join("engine").canonicalize()?;
    let executable = destination.join(host_name());
    if snapshot.version != VERSION
        || snapshot.engine.root != Path::new("engine")
        || snapshot.files.is_empty()
        || inventory(&engine)? != snapshot.files
        || hash_file(&executable)?.to_string() != snapshot.host_sha256
    {
        return Err(PlayImageBenchmarkError::RetainedHostChanged);
    }
    capture::require_unchanged(&engine, &snapshot.engine.identity)?;
    Ok(executable)
}

fn host_name() -> String {
    format!("snapshot-host{}", env::consts::EXE_SUFFIX)
}

#[cfg(test)]
#[path = "../../../tests/native_plugins/play_image_snapshot.rs"]
mod tests;

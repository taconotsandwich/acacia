use super::{EngineSource, PlayImageBenchmarkError};
use acacia_asset::hash_file;
use acacia_engine_identity::{ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE, capture};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Component, Path, PathBuf},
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
    fs::create_dir(engine).map_err(|source| PlayImageBenchmarkError::CreateRetainedSource {
        path: engine.to_path_buf(),
        source,
    })?;
    let identity = capture::from_source(root)?;
    let before = inventory(root)?;
    for (relative, digest) in &before {
        let output = engine.join(relative);
        fs::create_dir_all(output.parent().unwrap())?;
        fs::copy(root.join(relative), &output)?;
        if hash_file(&output)?.to_string() != *digest {
            return Err(PlayImageBenchmarkError::SourceChangedWhileRetaining { path: relative.clone() });
        }
    }
    if inventory(root)? != before || capture::from_source(root)? != identity {
        return Err(PlayImageBenchmarkError::SourceChangedDuringPrepare);
    }
    capture::write(&engine.join(ENGINE_IDENTITY_FILE), &identity)?;
    let files = inventory(engine)?;
    Ok((
        EngineSource {
            root: engine.to_path_buf(),
            identity,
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

pub(super) fn inventory(root: &Path) -> Result<BTreeMap<PathBuf, String>, PlayImageBenchmarkError> {
    let mut paths = BTreeSet::new();
    if root.join(".git").exists() {
        let output = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["ls-files", "--cached", "--others", "--exclude-standard", "-z"])
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_COMMON_DIR")
            .output()?;
        if !output.status.success() {
            return Err(PlayImageBenchmarkError::GitLsFilesNonZeroExit {
                status: output.status,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        for path in output.stdout.split(|byte| *byte == 0).filter(|path| !path.is_empty()) {
            let relative = PathBuf::from(std::str::from_utf8(path)?);
            if included(&relative)? && root.join(&relative).exists() {
                collect(root, &relative, &mut paths, &mut BTreeSet::new())?;
            }
        }
        if root.join("vendor").is_dir() {
            collect(root, Path::new("vendor"), &mut paths, &mut BTreeSet::new())?;
        }
    } else {
        collect(root, Path::new(""), &mut paths, &mut BTreeSet::new())?;
    }
    paths
        .into_iter()
        .map(|relative| {
            let digest = hash_file(&root.join(&relative))?.to_string();
            Ok((relative, digest))
        })
        .collect()
}

fn collect(
    root: &Path,
    relative: &Path,
    paths: &mut BTreeSet<PathBuf>,
    ancestors: &mut BTreeSet<PathBuf>,
) -> Result<(), PlayImageBenchmarkError> {
    if !included(relative)? {
        return Ok(());
    }
    let path = root.join(relative);
    let canonical = path.canonicalize()?;
    if !canonical.starts_with(root) {
        return Err(PlayImageBenchmarkError::SymlinkEscapesCheckout {
            path: relative.to_path_buf(),
        });
    }
    if path.is_file() {
        paths.insert(relative.to_path_buf());
    } else if path.is_dir() {
        if !ancestors.insert(canonical.clone()) {
            return Err(PlayImageBenchmarkError::SymlinkCycle);
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            collect(root, &relative.join(entry.file_name()), paths, ancestors)?;
        }
        ancestors.remove(&canonical);
    } else {
        return Err(PlayImageBenchmarkError::UnsupportedSourceEntry {
            path: relative.to_path_buf(),
        });
    }
    Ok(())
}

fn included(relative: &Path) -> Result<bool, PlayImageBenchmarkError> {
    if relative.is_absolute()
        || relative
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(PlayImageBenchmarkError::InventoryEscapedCheckout);
    }
    Ok(!relative.components().any(|part| {
        matches!(
            part.as_os_str().to_str(),
            Some("target" | "worktree" | ".git" | "caches" | ".cache" | ".repos" | ".staging" | ".lock" | ".codegraph")
        )
    }))
}

fn host_name() -> String {
    format!("snapshot-host{}", env::consts::EXE_SUFFIX)
}

#[cfg(test)]
#[path = "../../../tests/native_plugins/play_image_snapshot.rs"]
mod tests;

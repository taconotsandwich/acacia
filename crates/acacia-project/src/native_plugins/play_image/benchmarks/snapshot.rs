use super::EngineSource;
use acacia_asset::hash_file;
use acacia_engine_identity::{ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE, capture};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    engine: EngineSource,
    files: BTreeMap<PathBuf, String>,
    host_sha256: String,
}

pub fn prepare(root: &Path, destination: &Path) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    let destination = destination.canonicalize().map_err(|e| e.to_string())?;
    if destination.starts_with(&root) {
        return Err("retained benchmark source must live outside the checkout".into());
    }
    let engine = destination.join("engine");
    let (mut engine_source, files) = retain(&root, &engine)?;
    let build = destination.join("host-build");
    fs::create_dir(&build).map_err(|e| e.to_string())?;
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
    let output = command.output().map_err(|e| e.to_string())?;
    fs::write(destination.join("host-build.stdout.jsonl"), &output.stdout)
        .map_err(|e| e.to_string())?;
    fs::write(destination.join("host-build.stderr.txt"), &output.stderr)
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "retained benchmark host build failed: {}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if inventory(&engine)? != files {
        return Err("building the retained host changed its engine source".into());
    }
    let executable = destination.join(host_name());
    fs::copy(
        build
            .join("release/examples")
            .join(format!("play_image_reuse{}", env::consts::EXE_SUFFIX)),
        &executable,
    )
    .map_err(|e| e.to_string())?;
    engine_source.root = PathBuf::from("engine");
    let snapshot = Snapshot {
        version: 1,
        engine: engine_source,
        files,
        host_sha256: hash_file(&executable)
            .map_err(|e| e.to_string())?
            .to_string(),
    };
    fs::write(
        destination.join("source.json"),
        serde_json::to_vec_pretty(&snapshot).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::remove_dir_all(build).map_err(|e| e.to_string())?;
    retained_host(&destination)
}

fn retain(root: &Path, engine: &Path) -> Result<(EngineSource, BTreeMap<PathBuf, String>), String> {
    fs::create_dir(engine)
        .map_err(|e| format!("create retained source {}: {e}", engine.display()))?;
    let identity = capture::from_source(root)?;
    let before = inventory(root)?;
    for (relative, digest) in &before {
        let output = engine.join(relative);
        fs::create_dir_all(output.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::copy(root.join(relative), &output).map_err(|e| e.to_string())?;
        if hash_file(&output).map_err(|e| e.to_string())?.to_string() != *digest {
            return Err(format!(
                "source changed while retaining {}",
                relative.display()
            ));
        }
    }
    if inventory(root)? != before || capture::from_source(root)? != identity {
        return Err("engine source changed while preparing its retained benchmark".into());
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

pub fn retained_host(destination: &Path) -> Result<PathBuf, String> {
    let destination = destination.canonicalize().map_err(|e| e.to_string())?;
    let snapshot: Snapshot = serde_json::from_slice(
        &fs::read(destination.join("source.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let engine = destination
        .join("engine")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let executable = destination.join(host_name());
    if snapshot.version != 1
        || snapshot.engine.root != Path::new("engine")
        || snapshot.files.is_empty()
        || inventory(&engine)? != snapshot.files
        || hash_file(&executable)
            .map_err(|e| e.to_string())?
            .to_string()
            != snapshot.host_sha256
    {
        return Err("retained benchmark host or engine source changed".into());
    }
    capture::require_unchanged(&engine, &snapshot.engine.identity)?;
    Ok(executable)
}

pub(super) fn inventory(root: &Path) -> Result<BTreeMap<PathBuf, String>, String> {
    let mut paths = BTreeSet::new();
    if root.join(".git").exists() {
        let output = Command::new("git")
            .arg("-C")
            .arg(root)
            .args([
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ])
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_COMMON_DIR")
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        for path in output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            let relative = PathBuf::from(std::str::from_utf8(path).map_err(|e| e.to_string())?);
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
            let digest = hash_file(&root.join(&relative))
                .map_err(|e| e.to_string())?
                .to_string();
            Ok((relative, digest))
        })
        .collect()
}

fn collect(
    root: &Path,
    relative: &Path,
    paths: &mut BTreeSet<PathBuf>,
    ancestors: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    if !included(relative)? {
        return Ok(());
    }
    let path = root.join(relative);
    let canonical = path.canonicalize().map_err(|e| e.to_string())?;
    if !canonical.starts_with(root) {
        return Err(format!(
            "engine source symlink escapes checkout: {}",
            relative.display()
        ));
    }
    if path.is_file() {
        paths.insert(relative.to_path_buf());
    } else if path.is_dir() {
        if !ancestors.insert(canonical.clone()) {
            return Err("engine source contains a symlink cycle".into());
        }
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            collect(root, &relative.join(entry.file_name()), paths, ancestors)?;
        }
        ancestors.remove(&canonical);
    } else {
        return Err(format!(
            "unsupported engine source entry: {}",
            relative.display()
        ));
    }
    Ok(())
}

fn included(relative: &Path) -> Result<bool, String> {
    if relative.is_absolute()
        || relative.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("engine source inventory escaped the checkout".into());
    }
    Ok(!relative.components().any(|part| {
        matches!(
            part.as_os_str().to_str(),
            Some(
                "target"
                    | "worktree"
                    | ".git"
                    | "caches"
                    | ".cache"
                    | ".repos"
                    | ".staging"
                    | ".lock"
                    | ".codegraph"
            )
        )
    }))
}

fn host_name() -> String {
    format!("snapshot-host{}", env::consts::EXE_SUFFIX)
}

#[cfg(test)]
#[path = "../../../tests/native_plugins/play_image_snapshot.rs"]
mod tests;

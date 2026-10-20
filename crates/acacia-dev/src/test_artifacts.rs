use std::{
    collections::BTreeSet,
    fs,
    io::{self, BufRead as _, BufReader, Read as _, Seek as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde_json::Value;
use sha2::{Digest as _, Sha256};

pub(crate) struct CargoArtifactSelector<'a> {
    pub(crate) label: &'a str,
    /// Cargo target names, which use underscores even when the package name uses dashes.
    pub(crate) target_names: &'a [&'a str],
    pub(crate) target_kind: &'a str,
    pub(crate) test_profile: bool,
}

impl CargoArtifactSelector<'_> {
    fn matches(&self, message: &Value) -> bool {
        let target = message.get("target");
        target
            .and_then(|target| target.get("name"))
            .and_then(Value::as_str)
            .is_some_and(|name| self.target_names.contains(&name))
            && target
                .and_then(|target| target.get("kind"))
                .and_then(Value::as_array)
                .is_some_and(|kinds| {
                    kinds
                        .iter()
                        .any(|kind| kind.as_str() == Some(self.target_kind))
                })
            && message
                .get("profile")
                .and_then(|profile| profile.get("test"))
                .and_then(Value::as_bool)
                == Some(self.test_profile)
    }
}

pub(crate) fn capture_cargo_artifacts(
    build_label: &str,
    selector: &CargoArtifactSelector<'_>,
    command: &mut Command,
) -> Result<BTreeSet<PathBuf>, String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| format!("start {build_label} build: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("{build_label} build has no stdout pipe"))?;
    let mut artifacts = BTreeSet::new();
    let mut build_finished = None;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|error| format!("read {build_label} build output: {error}"))?;
        match serde_json::from_str::<Value>(&line) {
            Ok(message) => {
                observe_cargo_message(&message, selector, &mut artifacts, &mut build_finished)?;
            }
            Err(_) if !line.trim().is_empty() => eprintln!("{line}"),
            Err(_) => {}
        }
    }
    let status = child
        .wait()
        .map_err(|error| format!("wait for {build_label} build: {error}"))?;
    if !status.success() {
        return Err(format!("{build_label} build failed with {status}"));
    }
    if build_finished != Some(true) {
        return Err(format!(
            "{build_label} build omitted a successful build-finished message: {build_finished:?}"
        ));
    }
    Ok(artifacts)
}

fn observe_cargo_message(
    message: &Value,
    selector: &CargoArtifactSelector<'_>,
    artifacts: &mut BTreeSet<PathBuf>,
    build_finished: &mut Option<bool>,
) -> Result<(), String> {
    match message.get("reason").and_then(Value::as_str) {
        Some("compiler-artifact") if selector.matches(message) => {
            let executable = message
                .get("executable")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    format!(
                        "{} compiler artifact has no executable path",
                        selector.label
                    )
                })?;
            artifacts.insert(PathBuf::from(executable));
        }
        Some("compiler-message") => {
            if let Some(rendered) = message
                .get("message")
                .and_then(|value| value.get("rendered"))
                .and_then(Value::as_str)
            {
                eprint!("{rendered}");
            }
        }
        Some("build-finished") => {
            let success = message
                .get("success")
                .and_then(Value::as_bool)
                .ok_or_else(|| "Cargo build-finished message has no success value".to_owned())?;
            if build_finished.replace(success).is_some() {
                return Err("Cargo emitted more than one build-finished message".to_owned());
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn publish_executable(
    label: &str,
    source: &Path,
    destination: &Path,
) -> Result<(), String> {
    let mut input = fs::File::open(source)
        .map_err(|error| format!("open {label} {}: {error}", source.display()))?;
    let metadata = input
        .metadata()
        .map_err(|error| format!("inspect {label} {}: {error}", source.display()))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "{label} {} is not a nonempty regular file",
            source.display()
        ));
    }
    let parent = destination.parent().ok_or_else(|| {
        format!(
            "{label} destination {} has no parent",
            destination.display()
        )
    })?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create {label} destination {}: {error}", parent.display()))?;
    let expected = executable_digest(&mut input)
        .map_err(|error| format!("hash {label} source {}: {error}", source.display()))?;
    if published_executable_matches(destination, &metadata, &expected).map_err(|error| {
        format!(
            "verify published {label} {}: {error}",
            destination.display()
        )
    })? {
        return Ok(());
    }
    input
        .rewind()
        .map_err(|error| format!("rewind {label} source {}: {error}", source.display()))?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".acacia-test-artifact-")
        .tempfile_in(parent)
        .map_err(|error| format!("create {label} temporary in {}: {error}", parent.display()))?;
    let copied = io::copy(&mut input, temporary.as_file_mut()).map_err(|error| {
        format!(
            "copy {label} {} to {}: {error}",
            source.display(),
            temporary.path().display()
        )
    })?;
    if copied != metadata.len() {
        return Err(format!(
            "{label} {} changed size during staging",
            source.display()
        ));
    }
    let staged = executable_digest(temporary.as_file_mut()).map_err(|error| {
        format!(
            "hash staged {label} {}: {error}",
            temporary.path().display()
        )
    })?;
    if staged != expected {
        return Err(format!(
            "staged {label} does not match its source {}",
            source.display()
        ));
    }
    temporary
        .as_file()
        .set_permissions(metadata.permissions())
        .map_err(|error| {
            format!(
                "preserve {label} permissions at {}: {error}",
                temporary.path().display()
            )
        })?;
    temporary.as_file().sync_all().map_err(|error| {
        format!(
            "synchronize {label} {}: {error}",
            temporary.path().display()
        )
    })?;
    // Close the writer before the atomic rename makes this executable available.
    temporary
        .into_temp_path()
        .persist(destination)
        .map_err(|error| format!("publish {label} {}: {error}", destination.display()))
}

fn published_executable_matches(
    destination: &Path,
    source: &fs::Metadata,
    expected: &[u8; 32],
) -> io::Result<bool> {
    let mut file = match fs::File::open(destination) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let metadata = file.metadata()?;
    Ok(metadata.is_file()
        && metadata.len() == source.len()
        && metadata.permissions() == source.permissions()
        && executable_digest(&mut file)? == *expected)
}

fn executable_digest(file: &mut fs::File) -> io::Result<[u8; 32]> {
    file.rewind()?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().into())
}

/// The canonical `path`, when it lies inside `root`.
pub(crate) fn contained(path: &Path, root: &Path, label: &str) -> Result<PathBuf, String> {
    let path = fs::canonicalize(path)
        .map_err(|error| format!("canonicalize {label} {}: {error}", path.display()))?;
    let root = fs::canonicalize(root)
        .map_err(|error| format!("canonicalize {}: {error}", root.display()))?;
    if path.starts_with(&root) {
        Ok(path)
    } else {
        Err(format!(
            "{label} {} escapes {}",
            path.display(),
            root.display()
        ))
    }
}

#[cfg(test)]
#[path = "tests/test_artifacts/mod.rs"]
mod tests;

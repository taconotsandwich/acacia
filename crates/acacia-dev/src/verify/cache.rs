use std::{
    collections::BTreeSet,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};

pub(crate) fn working_tree_fingerprint(root: &Path) -> Option<String> {
    let head = git_output(root, &["rev-parse", "HEAD"])?;
    let diff = git_output(root, &["diff", "HEAD"])?;
    let untracked = git_output(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;

    let mut buffer = Vec::new();
    buffer.extend_from_slice(&head);
    buffer.push(0);
    buffer.extend_from_slice(&diff);
    buffer.push(0);

    let mut paths: Vec<&str> = Vec::new();
    for bytes in untracked.split(|byte| *byte == 0) {
        if bytes.is_empty() {
            continue;
        }
        paths.push(std::str::from_utf8(bytes).ok()?);
    }
    if !paths.is_empty() {
        let mut args = Vec::with_capacity(paths.len() + 1);
        args.push("hash-object");
        args.extend(paths.iter().copied());
        let hashes_raw = git_output(root, &args)?;
        let hashes: Vec<&str> = std::str::from_utf8(&hashes_raw).ok()?.lines().collect();
        // git hash-object emits one blob sha per input path, in order; pairing must hold.
        if hashes.len() != paths.len() {
            return None;
        }
        for (path, hash) in paths.iter().zip(hashes.iter()) {
            buffer.extend_from_slice(path.as_bytes());
            buffer.push(0);
            buffer.extend_from_slice(hash.as_bytes());
            buffer.push(0);
        }
    }

    git_hash_object_stdin(root, &buffer)
}

fn git_output(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if output.status.success() {
        Some(output.stdout)
    } else {
        None
    }
}

fn git_hash_object_stdin(root: &Path, data: &[u8]) -> Option<String> {
    let mut child = Command::new("git")
        .current_dir(root)
        .args(["hash-object", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(data).ok()?;
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&output.stdout).ok()?.trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StepCache {
    fingerprint: String,
    passed: BTreeSet<String>,
    #[serde(skip)]
    path: PathBuf,
}

impl StepCache {
    pub(crate) fn load(root: &Path, fingerprint: String) -> Self {
        let path = cache_path(root);
        match Self::read(&path) {
            Some(cache) if cache.fingerprint == fingerprint => Self { path, ..cache },
            _ => Self {
                fingerprint,
                passed: BTreeSet::new(),
                path,
            },
        }
    }

    fn read(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.passed.contains(name)
    }

    pub(crate) fn record(&mut self, name: &str) {
        self.passed.insert(name.to_string());
    }

    pub(crate) fn save(&self) {
        if let Err(err) = self.try_save() {
            eprintln!("acacia-dev: could not persist step cache: {err}");
        }
    }

    fn try_save(&self) -> std::io::Result<()> {
        let dir = self.path.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "step cache path has no parent",
            )
        })?;
        std::fs::create_dir_all(dir)?;
        let json = serde_json::to_vec(self).map_err(std::io::Error::other)?;
        let temp = dir.join(format!("step-cache.{}.tmp", std::process::id()));
        std::fs::write(&temp, &json)?;
        std::fs::rename(&temp, &self.path)?;
        Ok(())
    }
}

fn cache_path(root: &Path) -> PathBuf {
    root.join("target")
        .join("acacia-dev")
        .join("step-cache.json")
}

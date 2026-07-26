use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};

// Fingerprints are content-based on purpose: the HEAD commit sha never enters the
// hash, so a reword or a commit that leaves the pathspecs untouched keeps its hits.
#[derive(Debug, Default)]
pub(crate) struct FingerprintMemo {
    scopes: BTreeMap<Vec<String>, Option<String>>,
}

impl FingerprintMemo {
    pub(crate) fn fingerprint(
        &mut self,
        root: &Path,
        pathspecs: &[String],
        salt: &str,
    ) -> Option<String> {
        let scope = if let Some(scope) = self.scopes.get(pathspecs) {
            scope.clone()
        } else {
            let scope = scope_digest(root, pathspecs);
            self.scopes.insert(pathspecs.to_vec(), scope.clone());
            scope
        };
        let mut buffer = scope?.into_bytes();
        buffer.push(0);
        buffer.extend_from_slice(salt.as_bytes());
        git_hash_object_stdin(root, &buffer)
    }
}

fn scope_digest(root: &Path, pathspecs: &[String]) -> Option<String> {
    let tree = git_output(root, &scoped_args(&["ls-tree", "-r", "HEAD"], pathspecs))?;
    let diff = git_output(root, &scoped_args(&["diff", "HEAD"], pathspecs))?;
    let untracked = git_output(
        root,
        &scoped_args(
            &["ls-files", "--others", "--exclude-standard", "-z"],
            pathspecs,
        ),
    )?;

    let mut buffer = Vec::new();
    buffer.extend_from_slice(&tree);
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

fn scoped_args<'a>(args: &[&'a str], pathspecs: &'a [String]) -> Vec<&'a str> {
    let mut scoped = args.to_vec();
    scoped.push("--");
    scoped.extend(pathspecs.iter().map(String::as_str));
    scoped
}

#[derive(Debug, Default)]
pub(crate) struct ToolIdentityMemo {
    identities: BTreeMap<String, String>,
}

impl ToolIdentityMemo {
    pub(crate) fn identity(&mut self, program: &str) -> String {
        self.identities
            .entry(program.to_string())
            .or_insert_with(|| tool_identity(program))
            .clone()
    }
}

pub(crate) fn qualification_implementation_identity(root: &Path) -> Option<String> {
    const SOURCES: [(&str, &str); 6] = [
        ("artifact", include_str!("artifact.rs")),
        ("cache", include_str!("cache.rs")),
        ("evidence", include_str!("evidence.rs")),
        ("libtest", include_str!("evidence/libtest.rs")),
        ("runner", include_str!("runner.rs")),
        ("step", include_str!("step.rs")),
    ];
    let mut bytes = Vec::new();
    for (name, source) in SOURCES {
        bytes.extend_from_slice(&(name.len() as u64).to_be_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&(source.len() as u64).to_be_bytes());
        bytes.extend_from_slice(source.as_bytes());
    }
    git_hash_object_stdin(root, &bytes)
}

fn tool_identity(program: &str) -> String {
    let rustc = std::env::var_os("RUSTC");
    tool_identity_with(program, rustc.as_deref(), probe_version)
}

pub(crate) fn tool_identity_with(
    program: &str,
    rustc_override: Option<&OsStr>,
    mut probe: impl FnMut(&OsStr, &[&str]) -> String,
) -> String {
    let mut fields = vec![format!("invoked-program={program:?}")];
    match program {
        "cargo" => {
            fields.push(format!("cargo={}", probe(OsStr::new(program), &["-Vv"])));
            fields.push(format!(
                "rustc={}",
                probe(
                    rustc_override.unwrap_or_else(|| OsStr::new("rustc")),
                    &["-vV"]
                )
            ));
        }
        "dotnet" => fields.push(format!(
            "dotnet={}",
            probe(OsStr::new(program), &["--info"])
        )),
        _ => fields.push(format!(
            "program={}",
            probe(OsStr::new(program), &["--version"])
        )),
    }
    fields.join("\n")
}

fn probe_version(program: &OsStr, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output();
    match output {
        Ok(output) => format!(
            "executable={program:?};args={args:?};status={:?};stdout={:?};stderr={:?}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => {
            format!("executable={program:?};args={args:?};spawn-error={error}")
        }
    }
}

pub(crate) fn inherited_environment_identity(program: &str, overridden: &[&str]) -> String {
    inherited_environment_identity_from(program, overridden, std::env::vars_os())
}

pub(crate) fn inherited_environment_identity_from(
    program: &str,
    overridden: &[&str],
    variables: impl IntoIterator<Item = (OsString, OsString)>,
) -> String {
    let mut fields = variables
        .into_iter()
        .filter_map(|(key, value)| {
            let name = key.to_str()?;
            (!overridden.contains(&name) && is_behavior_environment(program, name))
                .then(|| format!("{name}={value:?}"))
        })
        .collect::<Vec<_>>();
    fields.sort();
    if fields.is_empty() {
        "inherited-environment=<empty>".to_string()
    } else {
        format!("inherited-environment={}", fields.join("\n"))
    }
}

fn is_behavior_environment(program: &str, name: &str) -> bool {
    const COMMON: &[&str] = &[
        "CI",
        "HOME",
        "USERPROFILE",
        "PATH",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "TZ",
        "LD_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
        "SDKROOT",
        "MACOSX_DEPLOYMENT_TARGET",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "XDG_SESSION_TYPE",
    ];
    if COMMON.contains(&name) || name.starts_with("ACACIA_") {
        return true;
    }
    match program {
        "cargo" => {
            name.starts_with("CARGO_")
                || name.starts_with("RUST")
                || matches!(
                    name,
                    "CC" | "CXX" | "AR" | "CFLAGS" | "CXXFLAGS" | "LLVM_CONFIG_PATH"
                )
        }
        "dotnet" => {
            name.starts_with("DOTNET_") || name.starts_with("NUGET_") || name.starts_with("MSBUILD")
        }
        _ => false,
    }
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

pub(crate) struct StepCacheEntry<'a> {
    pub(crate) cache: &'a mut StepCache,
    pub(crate) fingerprint: &'a str,
    // False under --all: recorded passes are ignored, fresh ones still recorded.
    pub(crate) reuse: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedStep {
    step_id: String,
    evidence_policy: String,
    fingerprint: String,
    artifact_digests: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StepCache {
    passed: BTreeMap<String, CachedStep>,
    #[serde(skip)]
    path: PathBuf,
}

impl StepCache {
    pub(crate) fn load(root: &Path) -> Self {
        let path = cache_path(root);
        match Self::read(&path) {
            // A file written by an older layout fails to deserialize and starts empty.
            Some(cache) => Self { path, ..cache },
            None => Self {
                passed: BTreeMap::new(),
                path,
            },
        }
    }

    fn read(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, step_id: &str, fingerprint: &str) -> bool {
        self.contains_with_artifacts(
            step_id,
            "maintenance-command",
            fingerprint,
            &BTreeMap::new(),
        )
    }

    pub(crate) fn contains_with_artifacts(
        &self,
        step_id: &str,
        evidence_policy: &str,
        fingerprint: &str,
        artifact_digests: &BTreeMap<String, String>,
    ) -> bool {
        self.passed.get(step_id).is_some_and(|passed| {
            passed.step_id == step_id
                && passed.evidence_policy == evidence_policy
                && passed.fingerprint == fingerprint
                && passed.artifact_digests == *artifact_digests
        })
    }

    #[cfg(test)]
    pub(crate) fn record(&mut self, step_id: &str, fingerprint: &str) {
        self.record_with_artifacts(step_id, "maintenance-command", fingerprint, BTreeMap::new());
    }

    pub(crate) fn record_with_artifacts(
        &mut self,
        step_id: &str,
        evidence_policy: &str,
        fingerprint: &str,
        artifact_digests: BTreeMap<String, String>,
    ) {
        self.passed.insert(
            step_id.to_string(),
            CachedStep {
                step_id: step_id.to_string(),
                evidence_policy: evidence_policy.to_string(),
                fingerprint: fingerprint.to_string(),
                artifact_digests,
            },
        );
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

pub(super) fn file_digest(root: &Path, path: &Path) -> Option<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["hash-object", "--no-filters"])
        .arg(path)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let digest = std::str::from_utf8(&output.stdout).ok()?.trim().to_string();
    (!digest.is_empty()).then_some(digest)
}

fn cache_path(root: &Path) -> PathBuf {
    root.join("target")
        .join("acacia-dev")
        .join("step-cache.json")
}

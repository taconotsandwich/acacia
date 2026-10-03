use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};

use super::identity::compiled_verifier_identity;
use crate::kani::source_identity;
use crate::process::{run_captured_command, VERIFIER_HELPER_TIMEOUT};

const ENVIRONMENT_FILE_INPUTS: &[(&str, &str)] = &[("cargo", "ACACIA_SHADER_LIBRARY_PATH")];

#[path = "cache/shared.rs"]
mod shared;
pub(crate) use shared::{SharedStepCache, SharedStepCacheEntry, StepCacheAccess};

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
    source_identity(root, pathspecs).ok()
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
    git_hash_object_stdin(root, compiled_verifier_identity().as_bytes())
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
    let mut command = Command::new(program);
    command.args(args);
    let output = run_captured_command(&mut command, None, VERIFIER_HELPER_TIMEOUT);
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
    _program: &str,
    overridden: &[&str],
    variables: impl IntoIterator<Item = (OsString, OsString)>,
) -> String {
    let mut fields = variables
        .into_iter()
        .filter_map(|(key, value)| {
            let is_overridden = key.to_str().is_some_and(|name| {
                overridden.iter().any(|overridden| {
                    if cfg!(windows) {
                        overridden.eq_ignore_ascii_case(name)
                    } else {
                        *overridden == name
                    }
                })
            });
            (!is_overridden).then(|| format!("{key:?}={value:?}"))
        })
        .collect::<Vec<_>>();
    fields.sort();
    if fields.is_empty() {
        "inherited-environment=<empty>".to_string()
    } else {
        format!("inherited-environment={}", fields.join("\n"))
    }
}

pub(crate) fn environment_file_identity(
    root: &Path,
    program: &str,
    env: &[(&str, &str)],
    workspace_env: &[(&str, &str)],
) -> Option<String> {
    environment_file_identity_from(root, program, env, workspace_env, std::env::vars_os())
}

pub(crate) fn environment_file_identity_from(
    root: &Path,
    program: &str,
    env: &[(&str, &str)],
    workspace_env: &[(&str, &str)],
    variables: impl IntoIterator<Item = (OsString, OsString)>,
) -> Option<String> {
    let variables = variables.into_iter().collect::<Vec<_>>();
    let mut fields = Vec::new();
    for (_, name) in ENVIRONMENT_FILE_INPUTS
        .iter()
        .copied()
        .filter(|(owner, _)| *owner == program)
    {
        let mut value = variables
            .iter()
            .find(|(key, _)| environment_key_matches(key, name))
            .map(|(_, value)| value.clone());
        for (key, explicit) in env.iter().copied() {
            if environment_key_matches(OsStr::new(key), name) {
                value = Some(OsString::from(explicit));
            }
        }
        for (key, relative_path) in workspace_env.iter().copied() {
            if environment_key_matches(OsStr::new(key), name) {
                value = Some(root.join(relative_path).into_os_string());
            }
        }
        let Some(value) = value else {
            continue;
        };
        let path = PathBuf::from(&value);
        let resolved = if path.is_absolute() {
            path
        } else {
            root.join(path)
        };
        let digest = file_digest(root, &resolved)?;
        fields.push(format!("{name}={value:?};content={digest}"));
    }
    if fields.is_empty() {
        Some("environment-file-inputs=<none>".to_string())
    } else {
        Some(format!("environment-file-inputs={}", fields.join("\n")))
    }
}

fn environment_key_matches(key: &OsStr, expected: &str) -> bool {
    key.to_str().is_some_and(|key| {
        if cfg!(windows) {
            key.eq_ignore_ascii_case(expected)
        } else {
            key == expected
        }
    })
}

/// Paths Git reports as moved, for the stability guard's error message.
///
/// The identity is one hash over every Git-visible file, so a mismatch alone
/// says nothing about which file moved. Asking Git costs one command and only
/// on the failure path, and it names the culprit instead of leaving the reader
/// to run `git status` themselves.
pub(crate) fn changed_source_paths(root: &Path) -> Vec<String> {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .args(["status", "--porcelain", "--untracked-files=all"])
        // A refreshed index would rerun acacia-engine-identity's build script.
        .env("GIT_OPTIONAL_LOCKS", "0");
    let Ok(output) = run_captured_command(&mut command, None, VERIFIER_HELPER_TIMEOUT) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let Ok(text) = String::from_utf8(output.stdout) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| line.get(3..))
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect()
}

fn git_hash_object_stdin(root: &Path, data: &[u8]) -> Option<String> {
    let mut command = Command::new("git");
    command.current_dir(root).args(["hash-object", "--stdin"]);
    let output = run_captured_command(&mut command, Some(data), VERIFIER_HELPER_TIMEOUT).ok()?;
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

#[cfg(test)]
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
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .args(["hash-object", "--no-filters"])
        .arg(path);
    let output = run_captured_command(&mut command, None, VERIFIER_HELPER_TIMEOUT).ok()?;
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

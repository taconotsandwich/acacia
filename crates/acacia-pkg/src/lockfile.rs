use serde::{Deserialize, Serialize};

use crate::error::PkgError;
use crate::manifest::{PackageNameError, validate_package_name};

pub const LOCKFILE_VERSION: u32 = 0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Lockfile {
    pub version: u32,
    #[serde(rename = "package", default)]
    pub packages: Vec<LockfileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LockfileEntry {
    pub name: String,
    pub version: String,
    pub source: String,
    pub commit: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

/// Why `Lockfile::from_toml` refused one entry.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum LockfileEntryError {
    #[error("name {0}")]
    Name(#[source] PackageNameError),
    #[error("dependency `{name}` {source}")]
    DependencyName {
        name: String,
        #[source]
        source: PackageNameError,
    },
    #[error("commit `{0}` is not a full SHA of 40 or 64 hex digits")]
    Commit(String),
}

impl LockfileEntry {
    fn validate(&self) -> Result<(), LockfileEntryError> {
        validate_package_name(&self.name).map_err(LockfileEntryError::Name)?;
        for dependency in &self.dependencies {
            validate_package_name(dependency).map_err(|source| LockfileEntryError::DependencyName {
                name: dependency.clone(),
                source,
            })?;
        }
        if !is_full_commit_sha(&self.commit) {
            return Err(LockfileEntryError::Commit(self.commit.clone()));
        }
        Ok(())
    }
}

/// Whether `commit` is a full git object name: 40 hex digits for SHA-1, 64
/// for SHA-256. It reaches `git archive` as a revision, so an abbreviation,
/// a ref name or an option must never pass.
pub(crate) fn is_full_commit_sha(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl Lockfile {
    pub fn new() -> Self {
        Self {
            version: LOCKFILE_VERSION,
            packages: Vec::new(),
        }
    }

    pub fn from_toml(s: &str) -> Result<Self, PkgError> {
        let lockfile: Self = toml::from_str(s).map_err(|e| PkgError::LockfileParseError(e.to_string()))?;
        lockfile.require_version()?;
        for entry in &lockfile.packages {
            entry.validate().map_err(|source| PkgError::InvalidLockfileEntry {
                name: entry.name.clone(),
                source,
            })?;
        }
        Ok(lockfile)
    }

    pub fn to_toml(&self) -> Result<String, PkgError> {
        self.require_version()?;
        let mut lockfile = self.clone();
        lockfile.packages.sort_by(|a, b| a.name.cmp(&b.name));
        for entry in &mut lockfile.packages {
            entry.dependencies.sort();
        }
        toml::to_string(&lockfile).map_err(|e| PkgError::LockfileParseError(e.to_string()))
    }

    pub fn find(&self, name: &str) -> Option<&LockfileEntry> {
        self.packages.iter().find(|e| e.name == name)
    }

    pub fn remove(&mut self, name: &str) {
        self.packages.retain(|e| e.name != name);
    }

    fn require_version(&self) -> Result<(), PkgError> {
        if self.version == LOCKFILE_VERSION {
            return Ok(());
        }
        Err(PkgError::LockfileParseError(format!(
            "lockfile version {} is unsupported; expected {LOCKFILE_VERSION}",
            self.version
        )))
    }
}

impl Default for Lockfile {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/lockfile/mod.rs"]
mod tests;

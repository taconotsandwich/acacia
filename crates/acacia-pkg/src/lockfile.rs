use serde::{Deserialize, Serialize};

use crate::error::PkgError;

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

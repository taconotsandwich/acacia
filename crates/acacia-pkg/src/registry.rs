//! Package registry: resolves package names to git URLs via a git-based index.
//!
//! A registry is a git repository containing a flat index of package names to
//! source URLs and version metadata. Index entries are stored as newline-delimited
//! JSON files, sharded by the first two characters of the package name.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use acacia_paths::AcaciaPaths;
use serde::{Deserialize, Serialize};

use crate::{dependency::PackageDependency, error::PkgError};

pub const REGISTRY_API_V1: u32 = 1;

/// Registry every project resolves against when its manifest names no other.
pub const DEFAULT_REGISTRY_URL: &str = "acacia://registry-v1";

/// A single entry in the registry index file for one version of a package.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryEntry {
    pub name: String,
    pub vers: String,
    pub git: String,
    pub tag: String,
    pub engine: String,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default)]
    pub yanked: bool,
}

/// Configuration from the registry's `config.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryConfig {
    pub registry: RegistryMeta,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryMeta {
    pub name: String,
    pub api_version: u32,
}

/// Resolves packages from a registry URL.
///
/// The registry is a git repository cloned into the platform cache directory.
/// Lookup is performed by reading index files from the local clone.
pub struct PackageRegistry {
    url: String,
    local_path: PathBuf,
}

impl PackageRegistry {
    /// Create a new registry handle. Does not fetch or clone on creation.
    pub fn new(url: &str) -> Result<Self, PkgError> {
        let cache_dir = AcaciaPaths::discover()?.package_registry_cache_dir();
        Ok(Self {
            url: url.to_string(),
            local_path: cache_dir,
        })
    }

    /// Create with an explicit local path (for testing).
    pub fn with_path(url: &str, local_path: PathBuf) -> Self {
        Self {
            url: url.to_string(),
            local_path,
        }
    }

    /// URL of the registry repository.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Local clone path.
    pub fn local_path(&self) -> &Path {
        &self.local_path
    }

    /// Compute the index file path for a package name.
    /// Sharded by first two characters: `index/pi/pixel-fx`.
    pub fn index_path(&self, name: &str) -> PathBuf {
        let prefix = if name.len() >= 2 { &name[..2] } else { name };
        self.local_path.join("index").join(prefix).join(name)
    }

    /// Read all index entries for a named package from the local clone.
    /// Returns an empty vec if the index file doesn't exist.
    pub fn lookup(&self, name: &str) -> Result<Vec<RegistryEntry>, PkgError> {
        let path = self.index_path(name);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let content = std::fs::read_to_string(&path)?;
        let mut entries = Vec::new();
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let entry: RegistryEntry =
                serde_json::from_str(line).map_err(|e| PkgError::ManifestParseError {
                    path: path.clone(),
                    reason: format!("invalid registry entry: {e}"),
                })?;
            if !entry.yanked {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    /// Resolve a package name + version requirement to the best matching entry.
    pub fn resolve(
        &self,
        name: &str,
        version_req: &str,
    ) -> Result<Option<RegistryEntry>, PkgError> {
        let entries = self.lookup(name)?;
        if entries.is_empty() {
            return Ok(None);
        }

        let req = match semver::VersionReq::parse(version_req) {
            Ok(r) => r,
            Err(e) => {
                return Err(PkgError::ManifestParseError {
                    path: self.index_path(name),
                    reason: format!("invalid version requirement: {e}"),
                });
            }
        };

        let mut best: Option<(semver::Version, RegistryEntry)> = None;
        for entry in entries {
            if let Ok(ver) = semver::Version::parse(&entry.vers)
                && req.matches(&ver)
                && best.as_ref().is_none_or(|(v, _)| &ver > v)
            {
                best = Some((ver, entry));
            }
        }

        Ok(best.map(|(_, entry)| entry))
    }

    pub fn preflight_cycles(
        &self,
        direct_deps: &HashMap<String, PackageDependency>,
    ) -> Result<(), PkgError> {
        let mut roots: Vec<(&str, &str)> = direct_deps
            .iter()
            .filter_map(|(name, dependency)| match dependency {
                PackageDependency::Registry { version } => Some((name.as_str(), version.as_str())),
                _ => None,
            })
            .collect();
        roots.sort_unstable();

        let mut active = HashMap::new();
        let mut complete = HashSet::new();
        let mut walk = Vec::new();
        for (name, version_req) in roots {
            if let Some(path) =
                self.find_registry_cycle(name, version_req, &mut active, &mut complete, &mut walk)?
            {
                return Err(PkgError::CircularDependency { path });
            }
        }
        Ok(())
    }

    fn find_registry_cycle(
        &self,
        name: &str,
        version_req: &str,
        active: &mut HashMap<String, usize>,
        complete: &mut HashSet<String>,
        walk: &mut Vec<String>,
    ) -> Result<Option<Vec<String>>, PkgError> {
        if let Some(&cycle_start) = active.get(name) {
            let mut path = walk[cycle_start..].to_vec();
            path.push(name.to_owned());
            return Ok(Some(path));
        }
        if complete.contains(name) {
            return Ok(None);
        }

        let entry = self
            .resolve(name, version_req)?
            .ok_or_else(|| PkgError::PackageNotFound(name.to_owned()))?;
        active.insert(name.to_owned(), walk.len());
        walk.push(name.to_owned());

        let mut dependencies = entry.deps;
        dependencies.sort_unstable();
        dependencies.dedup();
        for dependency in dependencies {
            if let Some(path) =
                self.find_registry_cycle(&dependency, "*", active, complete, walk)?
            {
                return Ok(Some(path));
            }
        }

        walk.pop();
        active.remove(name);
        complete.insert(name.to_owned());
        Ok(None)
    }

    /// Read the registry config.
    pub fn config(&self) -> Result<RegistryConfig, PkgError> {
        let path = self.local_path.join("config.toml");
        let content = std::fs::read_to_string(&path)?;
        let config: RegistryConfig =
            toml::from_str(&content).map_err(|e| PkgError::ManifestParseError {
                path: path.clone(),
                reason: e.to_string(),
            })?;
        if config.registry.api_version != REGISTRY_API_V1 {
            return Err(PkgError::ManifestParseError {
                path,
                reason: format!(
                    "registry API version {} is unsupported; expected v1",
                    config.registry.api_version
                ),
            });
        }
        Ok(config)
    }
}

/// Check if a package source should be considered untrusted and warn.
pub fn check_trust_warning(name: &str, source: &str) -> Option<String> {
    // Warn if source is not HTTPS (plain HTTP or unknown protocol)
    if source.starts_with("http://") {
        return Some(format!(
            "WARNING: Package '{name}' uses an insecure HTTP source: {source}. \
             Consider using HTTPS for secure transport."
        ));
    }

    // Warn if source contains a non-standard host (not github.com, gitlab.com, etc.)
    let known_hosts = ["github.com", "gitlab.com", "bitbucket.org"];
    let is_known = known_hosts.iter().any(|host| source.contains(host));
    if !is_known && !source.starts_with("path ") {
        return Some(format!(
            "WARNING: Package '{name}' comes from an unrecognized source: {source}. \
             Verify you trust this source before installing."
        ));
    }

    None
}

#[cfg(test)]
#[path = "tests/registry/mod.rs"]
mod tests;

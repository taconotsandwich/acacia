//! Package registry: resolves package names to git URLs via a git-based index.
//!
//! A registry is a git repository containing a flat index of package names to
//! source URLs and version metadata. Index entries are stored as newline-delimited
//! JSON files, sharded by the first two characters of the package name.

use std::path::{Path, PathBuf};

use acacia_paths::AcaciaPaths;
use serde::{Deserialize, Serialize};

use crate::error::PkgError;

pub const REGISTRY_API_V1: u32 = 1;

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
                })
            }
        };

        let mut best: Option<(semver::Version, RegistryEntry)> = None;
        for entry in entries {
            if let Ok(ver) = semver::Version::parse(&entry.vers) {
                if req.matches(&ver) && best.as_ref().is_none_or(|(v, _)| &ver > v) {
                    best = Some((ver, entry));
                }
            }
        }

        Ok(best.map(|(_, entry)| entry))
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
mod tests {
    use super::*;

    #[test]
    fn index_path_sharding() {
        let reg = PackageRegistry::with_path(
            "https://example.com/registry",
            PathBuf::from("/tmp/test-registry"),
        );
        let path = reg.index_path("pixel-fx");
        assert!(path.ends_with("index/pi/pixel-fx"));
    }

    #[test]
    fn index_path_short_name() {
        let reg = PackageRegistry::with_path(
            "https://example.com/registry",
            PathBuf::from("/tmp/test-registry"),
        );
        let path = reg.index_path("a");
        assert!(path.ends_with("index/a/a"));
    }

    #[test]
    fn lookup_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
        let entries = reg.lookup("nonexistent").unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn config_requires_v1_api() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[registry]\nname = \"Acacia\"\napi_version = 1\n",
        )
        .unwrap();
        let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
        assert_eq!(reg.config().unwrap().registry.api_version, REGISTRY_API_V1);

        std::fs::write(
            dir.path().join("config.toml"),
            format!(
                "[registry]\nname = \"Acacia\"\napi_version = {}\n",
                u32::MAX
            ),
        )
        .unwrap();
        let error = reg.config().unwrap_err();
        assert!(error.to_string().contains("expected v1"));
    }

    #[test]
    fn v1_readers_reject_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());

        std::fs::write(
            &config_path,
            "unexpected = true\n[registry]\nname = \"Acacia\"\napi_version = 1\n",
        )
        .unwrap();
        assert!(reg.config().is_err());

        std::fs::write(
            &config_path,
            "[registry]\nname = \"Acacia\"\napi_version = 1\nunexpected = true\n",
        )
        .unwrap();
        assert!(reg.config().is_err());

        let index_dir = dir.path().join("index/pi");
        std::fs::create_dir_all(&index_dir).unwrap();
        std::fs::write(
            index_dir.join("pixel-fx"),
            r#"{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","unexpected":true}"#,
        )
        .unwrap();
        assert!(reg.lookup("pixel-fx").is_err());
    }

    #[test]
    fn lookup_parses_ndjson() {
        let dir = tempfile::tempdir().unwrap();
        let index_dir = dir.path().join("index/pi");
        std::fs::create_dir_all(&index_dir).unwrap();
        std::fs::write(
            index_dir.join("pixel-fx"),
            r#"{"name":"pixel-fx","vers":"0.2.0","git":"https://github.com/foo/pixel-fx","tag":"v0.2.0","engine":">=0.1.0","deps":[]}
{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","deps":["shader-utils"]}
"#,
        )
        .unwrap();

        let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
        let entries = reg.lookup("pixel-fx").unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].vers, "0.2.0");
        assert_eq!(entries[1].vers, "0.3.0");
    }

    #[test]
    fn resolve_picks_highest_matching() {
        let dir = tempfile::tempdir().unwrap();
        let index_dir = dir.path().join("index/pi");
        std::fs::create_dir_all(&index_dir).unwrap();
        std::fs::write(
            index_dir.join("pixel-fx"),
            r#"{"name":"pixel-fx","vers":"0.2.0","git":"https://github.com/foo/pixel-fx","tag":"v0.2.0","engine":">=0.1.0","deps":[]}
{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","deps":[]}
{"name":"pixel-fx","vers":"1.0.0","git":"https://github.com/foo/pixel-fx","tag":"v1.0.0","engine":">=0.2.0","deps":[]}
"#,
        )
        .unwrap();

        let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
        let entry = reg.resolve("pixel-fx", ">=0.2.0, <1.0.0").unwrap();
        assert!(entry.is_some());
        assert_eq!(entry.unwrap().vers, "0.3.0");
    }

    #[test]
    fn yanked_entries_excluded() {
        let dir = tempfile::tempdir().unwrap();
        let index_dir = dir.path().join("index/pi");
        std::fs::create_dir_all(&index_dir).unwrap();
        std::fs::write(
            index_dir.join("pixel-fx"),
            r#"{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","deps":[],"yanked":true}
{"name":"pixel-fx","vers":"0.2.0","git":"https://github.com/foo/pixel-fx","tag":"v0.2.0","engine":">=0.1.0","deps":[]}
"#,
        )
        .unwrap();

        let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
        let entries = reg.lookup("pixel-fx").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].vers, "0.2.0");
    }

    #[test]
    fn trust_warning_http() {
        let w = check_trust_warning("foo", "http://evil.com/foo");
        assert!(w.is_some());
        assert!(w.unwrap().contains("insecure HTTP"));
    }

    #[test]
    fn trust_warning_unknown_host() {
        let w = check_trust_warning("foo", "https://unknown-host.com/foo");
        assert!(w.is_some());
        assert!(w.unwrap().contains("unrecognized source"));
    }

    #[test]
    fn no_warning_for_github() {
        let w = check_trust_warning("foo", "https://github.com/foo/bar");
        assert!(w.is_none());
    }

    #[test]
    fn no_warning_for_path() {
        let w = check_trust_warning("foo", "path ../foo");
        assert!(w.is_none());
    }
}

use std::collections::HashMap;

use semver::Version;

use crate::dependency::PackageDependency;
use crate::error::PkgError;
use crate::git_cache::GitCache;
use crate::manifest::PackageManifest;
use crate::registry::{PackageRegistry, RegistryEntry};
use crate::resolver::{AvailableVersion, VersionProvider};

/// Version provider backed by git operations via `GitCache`.
/// Parses tags as `v{semver}` and reads `package.toml` from the bare clone.
pub struct GitVersionProvider<'a> {
    cache: &'a GitCache,
}

impl<'a> GitVersionProvider<'a> {
    pub fn new(cache: &'a GitCache) -> Self {
        Self { cache }
    }

    fn git_url_from_dep(dep: &PackageDependency) -> Option<&str> {
        dep.git_url()
    }
}

impl VersionProvider for GitVersionProvider<'_> {
    fn available_versions(
        &self,
        name: &str,
        dep: &PackageDependency,
    ) -> Result<Vec<AvailableVersion>, PkgError> {
        let url = Self::git_url_from_dep(dep)
            .ok_or_else(|| PkgError::PackageNotFound(name.to_string()))?;

        let tags = self.cache.list_tags(name, url)?;
        let mut versions = Vec::new();

        for tag in &tags {
            let version_str = tag.strip_prefix('v').unwrap_or(tag);
            if let Ok(version) = Version::parse(version_str) {
                let commit = self.cache.resolve_ref(name, url, tag)?;
                versions.push(AvailableVersion {
                    version,
                    commit,
                    source: format!("git+{url}?tag={tag}"),
                });
            }
        }

        if versions.is_empty() {
            return Err(PkgError::PackageNotFound(format!(
                "no semver tags found for {name}"
            )));
        }

        Ok(versions)
    }

    fn package_dependencies(
        &self,
        name: &str,
        dep: &PackageDependency,
        version: &Version,
    ) -> Result<Vec<(String, PackageDependency)>, PkgError> {
        let url = Self::git_url_from_dep(dep)
            .ok_or_else(|| PkgError::PackageNotFound(name.to_string()))?;

        let tag = format!("v{version}");
        let commit = self.cache.resolve_ref(name, url, &tag)?;
        let content = self
            .cache
            .read_file_at_commit(name, url, &commit, "package.toml")?;
        let manifest = PackageManifest::from_toml(&content)?;

        Ok(manifest.dependencies.into_iter().collect())
    }

    fn engine_constraint(
        &self,
        name: &str,
        dep: &PackageDependency,
        version: &Version,
    ) -> Result<Option<String>, PkgError> {
        let url = Self::git_url_from_dep(dep)
            .ok_or_else(|| PkgError::PackageNotFound(name.to_string()))?;

        let tag = format!("v{version}");
        let commit = self.cache.resolve_ref(name, url, &tag)?;
        let content = self
            .cache
            .read_file_at_commit(name, url, &commit, "package.toml")?;
        let manifest = PackageManifest::from_toml(&content)?;

        Ok(manifest.engine.map(|e| e.acacia))
    }
}

pub struct RegistryVersionProvider<'a> {
    cache: &'a GitCache,
    registry: &'a PackageRegistry,
}

impl<'a> RegistryVersionProvider<'a> {
    pub fn new(cache: &'a GitCache, registry: &'a PackageRegistry) -> Self {
        Self { cache, registry }
    }

    fn registry_entry(&self, name: &str, version: &Version) -> Result<RegistryEntry, PkgError> {
        self.registry
            .lookup(name)?
            .into_iter()
            .find(|entry| {
                Version::parse(&entry.vers).is_ok_and(|entry_version| &entry_version == version)
            })
            .ok_or_else(|| PkgError::PackageNotFound(name.to_owned()))
    }

    fn registry_manifest(
        &self,
        name: &str,
        entry: &RegistryEntry,
    ) -> Result<PackageManifest, PkgError> {
        let commit = self.cache.resolve_ref(name, &entry.git, &entry.tag)?;
        let content = self
            .cache
            .read_file_at_commit(name, &entry.git, &commit, "package.toml")?;
        PackageManifest::from_toml(&content)
    }
}

impl VersionProvider for RegistryVersionProvider<'_> {
    fn preflight(&self, direct_deps: &HashMap<String, PackageDependency>) -> Result<(), PkgError> {
        self.registry.preflight_cycles(direct_deps)
    }

    fn available_versions(
        &self,
        name: &str,
        dep: &PackageDependency,
    ) -> Result<Vec<AvailableVersion>, PkgError> {
        if !matches!(dep, PackageDependency::Registry { .. }) {
            return GitVersionProvider::new(self.cache).available_versions(name, dep);
        }

        let entries = self.registry.lookup(name)?;
        if entries.is_empty() {
            return Err(PkgError::PackageNotFound(name.to_owned()));
        }

        entries
            .into_iter()
            .map(|entry| {
                let version =
                    Version::parse(&entry.vers).map_err(|error| PkgError::ManifestParseError {
                        path: self.registry.index_path(name),
                        reason: format!("invalid registry version: {error}"),
                    })?;
                let commit = self.cache.resolve_ref(name, &entry.git, &entry.tag)?;
                Ok(AvailableVersion {
                    version,
                    commit,
                    source: format!("git+{}?tag={}", entry.git, entry.tag),
                })
            })
            .collect()
    }

    fn package_dependencies(
        &self,
        name: &str,
        dep: &PackageDependency,
        version: &Version,
    ) -> Result<Vec<(String, PackageDependency)>, PkgError> {
        if !matches!(dep, PackageDependency::Registry { .. }) {
            return GitVersionProvider::new(self.cache).package_dependencies(name, dep, version);
        }

        let entry = self.registry_entry(name, version)?;
        Ok(self
            .registry_manifest(name, &entry)?
            .dependencies
            .into_iter()
            .collect())
    }

    fn engine_constraint(
        &self,
        name: &str,
        dep: &PackageDependency,
        version: &Version,
    ) -> Result<Option<String>, PkgError> {
        if !matches!(dep, PackageDependency::Registry { .. }) {
            return GitVersionProvider::new(self.cache).engine_constraint(name, dep, version);
        }

        Ok(Some(self.registry_entry(name, version)?.engine))
    }
}

#[cfg(test)]
#[path = "tests/git_version_provider/mod.rs"]
mod tests;

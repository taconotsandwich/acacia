use semver::Version;

use crate::dependency::PackageDependency;
use crate::error::PkgError;
use crate::git_cache::GitCache;
use crate::manifest::PackageManifest;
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

#[cfg(test)]
#[path = "tests/git_version_provider/mod.rs"]
mod tests;

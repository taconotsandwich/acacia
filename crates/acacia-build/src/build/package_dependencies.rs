use std::collections::HashMap;
use std::path::PathBuf;

use acacia_pkg::dependency::PackageDependency;
use semver::Version;

use super::BuildError;

pub(super) fn convert_raw_deps(
    raw: &HashMap<String, acacia_project::manifest::RawPackageDep>,
) -> Result<HashMap<String, PackageDependency>, BuildError> {
    let mut deps = HashMap::new();
    for (name, raw_dep) in raw {
        acacia_pkg::manifest::validate_package_name(name).map_err(|source| {
            crate::error::HostBuildError::InvalidPackageDependencyName {
                name: name.clone(),
                source,
            }
        })?;
        let source_count = usize::from(raw_dep.path.is_some())
            + usize::from(raw_dep.registry.is_some())
            + usize::from(raw_dep.git.is_some());
        if source_count != 1 {
            return Err(crate::error::HostBuildError::AmbiguousDependencySource { name: name.clone() }.into());
        }

        let dep = if let Some(path) = &raw_dep.path {
            reject_dep_field(name, raw_dep.tag.as_deref(), "`tag`", "path dependency")?;
            reject_dep_field(name, raw_dep.branch.as_deref(), "`branch`", "path dependency")?;
            reject_dep_field(name, raw_dep.rev.as_deref(), "`rev`", "path dependency")?;
            reject_dep_field(name, raw_dep.version.as_deref(), "`version`", "path dependency")?;
            require_dep_value(name, path, "`path`")?;
            PackageDependency::Path {
                path: PathBuf::from(path),
            }
        } else if let Some(registry) = raw_dep.registry {
            if !registry {
                return Err(crate::error::HostBuildError::DependencyRegistryFalse { name: name.clone() }.into());
            }
            reject_dep_field(name, raw_dep.tag.as_deref(), "`tag`", "registry dependency")?;
            reject_dep_field(name, raw_dep.branch.as_deref(), "`branch`", "registry dependency")?;
            reject_dep_field(name, raw_dep.rev.as_deref(), "`rev`", "registry dependency")?;
            let version = raw_dep
                .version
                .as_deref()
                .ok_or_else(|| crate::error::HostBuildError::RegistryDependencyMissingVersion { name: name.clone() })?
                .to_string();
            require_dep_value(name, &version, "`version`")?;
            semver::VersionReq::parse(&version).map_err(|source| {
                crate::error::HostBuildError::InvalidRegistryVersion {
                    name: name.clone(),
                    source,
                }
            })?;
            PackageDependency::Registry { version }
        } else if let Some(git) = &raw_dep.git {
            require_dep_value(name, git, "`git`")?;
            reject_dep_field(name, raw_dep.version.as_deref(), "`version`", "git dependency")?;
            let selector_count = usize::from(raw_dep.tag.is_some())
                + usize::from(raw_dep.branch.is_some())
                + usize::from(raw_dep.rev.is_some());
            if selector_count != 1 {
                return Err(crate::error::HostBuildError::AmbiguousGitDependencySelector { name: name.clone() }.into());
            }
            if let Some(tag) = &raw_dep.tag {
                require_dep_value(name, tag, "`tag`")?;
                PackageDependency::GitTag {
                    git: git.clone(),
                    tag: tag.clone(),
                }
            } else if let Some(branch) = &raw_dep.branch {
                require_dep_value(name, branch, "`branch`")?;
                PackageDependency::GitBranch {
                    git: git.clone(),
                    branch: branch.clone(),
                }
            } else if let Some(rev) = &raw_dep.rev {
                require_dep_value(name, rev, "`rev`")?;
                PackageDependency::GitRev {
                    git: git.clone(),
                    rev: rev.clone(),
                }
            } else {
                return Err(crate::error::HostBuildError::MissingGitDependencySelector { name: name.clone() }.into());
            }
        } else {
            return Err(crate::error::HostBuildError::MissingDependencySource { name: name.clone() }.into());
        };
        deps.insert(name.clone(), dep);
    }
    Ok(deps)
}

fn require_dep_value(name: &str, value: &str, field: &'static str) -> Result<(), BuildError> {
    if value.trim().is_empty() {
        return Err(crate::error::HostBuildError::EmptyDependencyField {
            name: name.to_owned(),
            field,
        }
        .into());
    }
    Ok(())
}

fn reject_dep_field(
    name: &str,
    value: Option<&str>,
    field: &'static str,
    owner: &'static str,
) -> Result<(), BuildError> {
    if value.is_some() {
        return Err(crate::error::HostBuildError::DisallowedDependencyField {
            name: name.to_owned(),
            owner,
            field,
        }
        .into());
    }
    Ok(())
}

pub(super) fn parse_engine_version(s: &str) -> Result<Version, BuildError> {
    Version::parse(s).map_err(|source| {
        crate::error::HostBuildError::InvalidEngineVersion {
            version: s.to_owned(),
            source,
        }
        .into()
    })
}

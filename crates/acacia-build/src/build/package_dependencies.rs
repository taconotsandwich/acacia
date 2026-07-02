use std::collections::HashMap;
use std::path::PathBuf;

use acacia_pkg::dependency::PackageDependency;
use semver::Version;

use super::CliError;

pub(super) fn convert_raw_deps(
    raw: &HashMap<String, acacia_project::manifest::RawPackageDep>,
) -> Result<HashMap<String, PackageDependency>, CliError> {
    let mut deps = HashMap::new();
    for (name, raw_dep) in raw {
        acacia_pkg::manifest::validate_package_name(name).map_err(|reason| {
            CliError::Other(format!(
                "invalid package dependency name '{name}': {reason}"
            ))
        })?;
        let source_count = usize::from(raw_dep.path.is_some())
            + usize::from(raw_dep.registry.is_some())
            + usize::from(raw_dep.git.is_some());
        if source_count != 1 {
            return Err(CliError::Other(format!(
                "dependency '{name}' must specify exactly one of `git`, `path`, or `registry`"
            )));
        }

        let dep = if let Some(path) = &raw_dep.path {
            reject_dep_field(name, raw_dep.tag.as_deref(), "`tag`", "path dependency")?;
            reject_dep_field(
                name,
                raw_dep.branch.as_deref(),
                "`branch`",
                "path dependency",
            )?;
            reject_dep_field(name, raw_dep.rev.as_deref(), "`rev`", "path dependency")?;
            reject_dep_field(
                name,
                raw_dep.version.as_deref(),
                "`version`",
                "path dependency",
            )?;
            require_dep_value(name, path, "`path`")?;
            PackageDependency::Path {
                path: PathBuf::from(path),
            }
        } else if let Some(registry) = raw_dep.registry {
            if !registry {
                return Err(CliError::Other(format!(
                    "dependency '{name}' has `registry = false`; omit `registry` or set it to true"
                )));
            }
            reject_dep_field(name, raw_dep.tag.as_deref(), "`tag`", "registry dependency")?;
            reject_dep_field(
                name,
                raw_dep.branch.as_deref(),
                "`branch`",
                "registry dependency",
            )?;
            reject_dep_field(name, raw_dep.rev.as_deref(), "`rev`", "registry dependency")?;
            let version = raw_dep
                .version
                .as_deref()
                .ok_or_else(|| {
                    CliError::Other(format!(
                        "registry dependency '{name}' requires a `version` field"
                    ))
                })?
                .to_string();
            require_dep_value(name, &version, "`version`")?;
            semver::VersionReq::parse(&version).map_err(|e| {
                CliError::Other(format!(
                    "registry dependency '{name}' has invalid `version`: {e}"
                ))
            })?;
            PackageDependency::Registry { version }
        } else if let Some(git) = &raw_dep.git {
            require_dep_value(name, git, "`git`")?;
            reject_dep_field(
                name,
                raw_dep.version.as_deref(),
                "`version`",
                "git dependency",
            )?;
            let selector_count = usize::from(raw_dep.tag.is_some())
                + usize::from(raw_dep.branch.is_some())
                + usize::from(raw_dep.rev.is_some());
            if selector_count != 1 {
                return Err(CliError::Other(format!(
                    "git dependency '{name}' requires exactly one of `tag`, `branch`, or `rev`"
                )));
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
                return Err(CliError::Other(format!(
                    "git dependency '{name}' requires `tag`, `branch`, or `rev`"
                )));
            }
        } else {
            return Err(CliError::Other(format!(
                "dependency '{name}' must specify `git`, `path`, or `registry`"
            )));
        };
        deps.insert(name.clone(), dep);
    }
    Ok(deps)
}

fn require_dep_value(name: &str, value: &str, field: &str) -> Result<(), CliError> {
    if value.trim().is_empty() {
        return Err(CliError::Other(format!(
            "dependency '{name}' {field} must not be empty"
        )));
    }
    Ok(())
}

fn reject_dep_field(
    name: &str,
    value: Option<&str>,
    field: &str,
    owner: &str,
) -> Result<(), CliError> {
    if value.is_some() {
        return Err(CliError::Other(format!(
            "dependency '{name}' {owner} cannot include {field}"
        )));
    }
    Ok(())
}

pub(super) fn parse_engine_version(s: &str) -> Result<Version, CliError> {
    Version::parse(s).map_err(|e| CliError::Other(format!("invalid engine version '{s}': {e}")))
}

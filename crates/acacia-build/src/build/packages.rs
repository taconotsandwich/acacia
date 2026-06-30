use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_pkg::checkout::Checkout;
use acacia_pkg::dependency::PackageDependency;
use acacia_pkg::error::PkgError;
use acacia_pkg::git_cache::GitCache;
use acacia_pkg::git_version_provider::GitVersionProvider;
use acacia_pkg::local_overrides::LocalOverrides;
use acacia_pkg::lockfile::{Lockfile, LockfileEntry};
use acacia_pkg::resolver::Resolver;
use acacia_project::manifest::ProjectManifest;
use semver::Version;

use super::{BuildContext, CliError};

pub(super) fn step_resolve_packages(ctx: &mut BuildContext) -> Result<(), CliError> {
    eprintln!("step 1/14: resolving packages...");

    if ctx.manifest.packages.is_empty() {
        eprintln!("  no packages declared, skipping");
        return Ok(());
    }

    install_project_packages(&ctx.project_dir)?;

    let lockfile_path = ctx.project_dir.join("packages.lock");
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let lockfile = Lockfile::from_toml(&content).map_err(pkg_err)?;
        for entry in &lockfile.packages {
            let checkout_dir = ctx.project_dir.join(".acacia-packages").join(&entry.name);
            if checkout_dir.exists() {
                ctx.package_dirs.push((entry.name.clone(), checkout_dir));
            }
        }
    }

    let overrides = LocalOverrides::load(&ctx.project_dir).map_err(pkg_err)?;
    for (name, raw_dep) in &ctx.manifest.packages {
        if let Some(path) = overrides.get(name) {
            let abs_path = if path.is_absolute() {
                path.to_path_buf()
            } else {
                ctx.project_dir.join(path)
            };
            if abs_path.exists() {
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        } else if let Some(path_str) = &raw_dep.path {
            let abs_path = if Path::new(path_str).is_absolute() {
                PathBuf::from(path_str)
            } else {
                ctx.project_dir.join(path_str)
            };
            if abs_path.exists() {
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        }
    }

    eprintln!("  resolved {} packages", ctx.package_dirs.len());
    Ok(())
}

fn install_project_packages(project_dir: &Path) -> Result<(), CliError> {
    let manifest = ProjectManifest::load(project_dir)?;
    let overrides = LocalOverrides::load(project_dir).map_err(pkg_err)?;

    let lockfile_path = project_dir.join("packages.lock");
    let lockfile = if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        Lockfile::from_toml(&content).map_err(pkg_err)?
    } else if manifest.packages.is_empty() {
        eprintln!("no packages declared, nothing to install");
        return Ok(());
    } else {
        let deps = convert_raw_deps(&manifest.packages)?;
        let engine_version = parse_engine_version(&manifest.engine.version)?;
        let cache = GitCache::new().map_err(pkg_err)?;
        let provider = GitVersionProvider::new(&cache);
        let resolver = Resolver::new(&provider, engine_version, &overrides);
        let graph = resolver.resolve(&deps).map_err(pkg_err)?;
        let lockfile = graph_to_lockfile(&graph);
        let toml_str = lockfile.to_toml().map_err(pkg_err)?;
        std::fs::write(&lockfile_path, &toml_str)?;
        eprintln!("created packages.lock");
        lockfile
    };

    let cache = GitCache::new().map_err(pkg_err)?;
    let checkout = Checkout::new(project_dir);

    for entry in &lockfile.packages {
        if overrides.get(&entry.name).is_some() {
            eprintln!("  {} (local override, skipping)", entry.name);
            continue;
        }
        if let Some(warning) = acacia_pkg::registry::check_trust_warning(&entry.name, &entry.source)
        {
            eprintln!("  {warning}");
        }

        let url = parse_source_url(&entry.source);
        checkout
            .checkout(&cache, &entry.name, &url, &entry.commit)
            .map_err(pkg_err)?;
        eprintln!(
            "  {} {} ({})",
            entry.name,
            entry.version,
            &entry.commit[..7.min(entry.commit.len())]
        );
    }

    eprintln!("installed {} packages", lockfile.packages.len());
    Ok(())
}

fn convert_raw_deps(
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

fn parse_engine_version(s: &str) -> Result<Version, CliError> {
    Version::parse(s).map_err(|e| CliError::Other(format!("invalid engine version '{s}': {e}")))
}

fn parse_source_url(source: &str) -> String {
    if let Some(rest) = source.strip_prefix("git+") {
        if let Some(idx) = rest.find('?') {
            rest[..idx].to_string()
        } else {
            rest.to_string()
        }
    } else {
        source.to_string()
    }
}

fn graph_to_lockfile(graph: &acacia_pkg::resolved::ResolvedGraph) -> Lockfile {
    let mut lockfile = Lockfile::new();
    for entry in &graph.entries {
        if entry.is_local {
            continue;
        }
        lockfile.packages.push(LockfileEntry {
            name: entry.name.clone(),
            version: entry.version.to_string(),
            source: entry.source.clone(),
            commit: entry.commit.clone(),
            dependencies: entry.dependencies.clone(),
        });
    }
    lockfile
}

fn pkg_err(e: PkgError) -> CliError {
    CliError::Other(e.to_string())
}

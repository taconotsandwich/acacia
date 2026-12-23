use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_pkg::checkout::Checkout;
use acacia_pkg::dependency::PackageDependency;
use acacia_pkg::error::PkgError;
use acacia_pkg::git_cache::GitCache;
use acacia_pkg::git_version_provider::RegistryVersionProvider;
use acacia_pkg::local_overrides::LocalOverrides;
use acacia_pkg::lockfile::{Lockfile, LockfileEntry};
use acacia_pkg::manifest::PackageManifest;
use acacia_pkg::registry::{DEFAULT_REGISTRY_URL, PackageRegistry};
use acacia_pkg::resolver::Resolver;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::{error::CliError, routes::RouteCall};

mod override_path;
mod route;

pub use route::{
    cmd_pkg_add, cmd_pkg_install, cmd_pkg_list, cmd_pkg_new, cmd_pkg_override_path, cmd_pkg_publish, cmd_pkg_remove,
    cmd_pkg_update,
};
pub(crate) use route::{
    run_add, run_install, run_list, run_new, run_override_path, run_publish, run_remove, run_update,
};

/// One package of a project's `packages.lock`.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageEntry {
    pub name: String,
    pub version: String,
    pub source: String,
    pub commit: String,
    pub local_override: bool,
}

impl PackageEntry {
    fn of(entry: &LockfileEntry, overrides: &LocalOverrides) -> Self {
        Self {
            name: entry.name.clone(),
            version: entry.version.clone(),
            source: entry.source.clone(),
            commit: entry.commit.clone(),
            local_override: overrides.get(&entry.name).is_some(),
        }
    }
}

fn install(call: &RouteCall, project_dir: &Path) -> Result<Vec<PackageEntry>, CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "pkg_install").entered();
    let manifest = acacia_project::manifest::ProjectManifest::load(project_dir)?;
    let overrides = LocalOverrides::load(project_dir)?;

    let lockfile_path = project_dir.join("packages.lock");
    let lockfile = if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        Lockfile::from_toml(&content)?
    } else if manifest.packages.is_empty() {
        eprintln!("no packages declared, nothing to install");
        return Ok(Vec::new());
    } else {
        // No lockfile -- resolve from scratch
        let deps = convert_raw_deps(&manifest.packages)?;
        let engine_version = parse_engine_version(&manifest.engine.version)?;
        let registry = PackageRegistry::new(DEFAULT_REGISTRY_URL)?;
        let cache = GitCache::new()?;
        let provider = RegistryVersionProvider::new(&cache, &registry);
        let resolver = Resolver::new(&provider, engine_version, &overrides);
        let graph = resolver.resolve(&deps)?;
        let lockfile = graph_to_lockfile(&graph);
        let toml_str = lockfile.to_toml()?;
        std::fs::write(&lockfile_path, &toml_str)?;
        eprintln!("created packages.lock");
        lockfile
    };

    let cache = GitCache::new()?;
    let checkout = Checkout::new(project_dir);

    for entry in &lockfile.packages {
        call.ensure_running()?;
        if overrides.get(&entry.name).is_some() {
            eprintln!("  {} (local override, skipping)", entry.name);
            continue;
        }
        // Security: warn about untrusted sources
        if let Some(warning) = acacia_pkg::registry::check_trust_warning(&entry.name, &entry.source) {
            eprintln!("  {warning}");
        }

        let url = parse_source_url(&entry.source);
        checkout.checkout(&cache, &entry.name, &url, &entry.commit)?;
        eprintln!(
            "  {} {} ({})",
            entry.name,
            entry.version,
            &entry.commit[..7.min(entry.commit.len())]
        );
    }

    eprintln!("installed {} packages", lockfile.packages.len());
    Ok(lockfile
        .packages
        .iter()
        .map(|entry| PackageEntry::of(entry, &overrides))
        .collect())
}

fn add(
    call: &RouteCall,
    project_dir: &Path,
    name_or_url: &str,
    tag: Option<&str>,
    branch: Option<&str>,
    is_path: bool,
) -> Result<(String, Vec<PackageEntry>), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "pkg_add", package = name_or_url).entered();
    let dep = if is_path {
        PackageDependency::Path {
            path: PathBuf::from(name_or_url),
        }
    } else if let Some(tag) = tag {
        PackageDependency::GitTag {
            git: name_or_url.to_string(),
            tag: tag.to_string(),
        }
    } else if let Some(branch) = branch {
        PackageDependency::GitBranch {
            git: name_or_url.to_string(),
            branch: branch.to_string(),
        }
    } else {
        PackageDependency::GitBranch {
            git: name_or_url.to_string(),
            branch: "main".to_string(),
        }
    };

    // Determine package name: for path deps, read package.toml; for git, clone first
    let pkg_name = if is_path {
        let path = PathBuf::from(name_or_url);
        let manifest = PackageManifest::load(&path)?;
        manifest.package.name
    } else {
        let cache = GitCache::new()?;
        let url = dep.git_url().ok_or(CliError::MissingGitUrl)?;
        cache.ensure_cloned("_temp", url)?;

        // Try to read package.toml from HEAD
        let sha = cache.resolve_ref("_temp", url, "HEAD")?;
        let content = cache
            .read_file_at_commit("_temp", url, &sha, "package.toml")
            .map_err(|_| PkgError::NotAPackage(PathBuf::from(url)))?;
        let manifest = PackageManifest::from_toml(&content)?;
        manifest.package.name
    };

    // Write to acacia.toml using toml_edit for format preservation
    let acacia_toml_path = project_dir.join("acacia.toml");
    let content = std::fs::read_to_string(&acacia_toml_path)?;
    let mut doc: toml_edit::DocumentMut = content.parse()?;

    if doc.get("packages").is_none() {
        doc["packages"] = toml_edit::Item::Table(toml_edit::Table::new());
    }

    let packages_table = doc["packages"].as_table_mut().ok_or(CliError::InvalidPackagesTable)?;

    let mut inline = toml_edit::InlineTable::new();
    match &dep {
        PackageDependency::GitTag { git, tag } => {
            inline.insert("git", git.as_str().into());
            inline.insert("tag", tag.as_str().into());
        }
        PackageDependency::GitBranch { git, branch } => {
            inline.insert("git", git.as_str().into());
            inline.insert("branch", branch.as_str().into());
        }
        PackageDependency::GitRev { git, rev } => {
            inline.insert("git", git.as_str().into());
            inline.insert("rev", rev.as_str().into());
        }
        PackageDependency::Path { path } => {
            inline.insert("path", path.to_string_lossy().as_ref().into());
        }
        PackageDependency::Registry { version } => {
            inline.insert("registry", toml_edit::Value::from(true));
            inline.insert("version", version.as_str().into());
        }
    }

    packages_table.insert(&pkg_name, toml_edit::Item::Value(inline.into()));
    std::fs::write(&acacia_toml_path, doc.to_string())?;
    eprintln!("added {pkg_name} to acacia.toml");

    // Resolve and install
    let packages = install(call, project_dir)?;
    Ok((pkg_name, packages))
}

fn remove(project_dir: &Path, name: &str) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "pkg_remove", package = name).entered();
    // The name comes from the route's caller: refuse one that is no package
    // name before either file is rewritten.
    acacia_pkg::manifest::validate_package_name(name).map_err(|source| CliError::InvalidPackageName {
        kind: "package name",
        name: name.to_string(),
        source,
    })?;
    // Check if any other package depends on this one
    let lockfile_path = project_dir.join("packages.lock");
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let lockfile = Lockfile::from_toml(&content)?;
        for entry in &lockfile.packages {
            if entry.dependencies.iter().any(|i: &String| i == name) {
                return Err(PkgError::DependencyRequired {
                    name: name.to_string(),
                    dependent: entry.name.clone(),
                }
                .into());
            }
        }
    }

    // Remove from acacia.toml
    let acacia_toml_path = project_dir.join("acacia.toml");
    let content = std::fs::read_to_string(&acacia_toml_path)?;
    let mut doc: toml_edit::DocumentMut = content.parse()?;

    if let Some(packages) = doc.get_mut("packages").and_then(|p| p.as_table_mut()) {
        packages.remove(name);
    }

    std::fs::write(&acacia_toml_path, doc.to_string())?;

    // Remove from lockfile
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let mut lockfile = Lockfile::from_toml(&content)?;
        lockfile.remove(name);
        let toml_str = lockfile.to_toml()?;
        std::fs::write(&lockfile_path, &toml_str)?;
    }

    // Remove checkout
    let checkout = Checkout::new(project_dir);
    checkout.remove(name)?;

    eprintln!("removed {name}");
    Ok(())
}

fn update(call: &RouteCall, project_dir: &Path, name: Option<&str>) -> Result<Vec<PackageEntry>, CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "pkg_update").entered();
    let manifest = acacia_project::manifest::ProjectManifest::load(project_dir)?;
    let overrides = LocalOverrides::load(project_dir)?;
    let deps = convert_raw_deps(&manifest.packages)?;
    let engine_version = parse_engine_version(&manifest.engine.version)?;

    let registry = PackageRegistry::new(DEFAULT_REGISTRY_URL)?;
    let cache = GitCache::new()?;
    let provider = RegistryVersionProvider::new(&cache, &registry);
    let resolver = Resolver::new(&provider, engine_version, &overrides);

    let lockfile_path = project_dir.join("packages.lock");

    if let Some(name) = name {
        // Partial update: re-resolve only the named package
        let mut lockfile = if lockfile_path.exists() {
            let content = std::fs::read_to_string(&lockfile_path)?;
            Lockfile::from_toml(&content)?
        } else {
            Lockfile::new()
        };

        // Re-resolve all deps (the resolver is flat, so we need full context)
        let graph = resolver.resolve(&deps)?;
        // Update only the named entry
        if let Some(entry) = graph.find(name) {
            lockfile.remove(name);
            lockfile.packages.push(LockfileEntry {
                name: entry.name.clone(),
                version: entry.version.to_string(),
                source: entry.source.clone(),
                commit: entry.commit.clone(),
                dependencies: entry.dependencies.clone(),
            });
        }

        let toml_str = lockfile.to_toml()?;
        std::fs::write(&lockfile_path, &toml_str)?;
        eprintln!("updated {name}");
    } else {
        // Full update
        let graph = resolver.resolve(&deps)?;
        let lockfile = graph_to_lockfile(&graph);
        let toml_str = lockfile.to_toml()?;
        std::fs::write(&lockfile_path, &toml_str)?;
        eprintln!("updated all packages");
    }

    install(call, project_dir)
}

/// The packages of the project's lock, or `None` when it has none.
fn list(project_dir: &Path) -> Result<Option<Vec<PackageEntry>>, CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "pkg_list").entered();
    let lockfile_path = project_dir.join("packages.lock");
    if !lockfile_path.exists() {
        return Ok(None);
    }

    let content = std::fs::read_to_string(&lockfile_path)?;
    let lockfile = Lockfile::from_toml(&content)?;
    let overrides = LocalOverrides::load(project_dir)?;

    Ok(Some(
        lockfile
            .packages
            .iter()
            .map(|entry| PackageEntry::of(entry, &overrides))
            .collect(),
    ))
}

fn new_package(name: &str) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "pkg_new", package = name).entered();
    let dir = Path::new(name);
    if dir.exists() {
        return Err(CliError::DirectoryAlreadyExists {
            path: dir.to_path_buf(),
        });
    }

    let pkg_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or(name);
    acacia_pkg::manifest::validate_package_name(pkg_name).map_err(|source| CliError::InvalidPackageName {
        kind: "package name",
        name: pkg_name.to_string(),
        source,
    })?;
    let pascal_name = to_pascal_case(pkg_name);

    std::fs::create_dir_all(dir.join("assets"))?;
    std::fs::create_dir_all(dir.join("node_assets"))?;
    std::fs::create_dir_all(dir.join(format!("dotnet/{pascal_name}")))?;

    std::fs::write(
        dir.join("package.toml"),
        format!(
            r#"[package]
name = "{pkg_name}"
version = "0.1.0"
description = ""
authors = []
license = ""

[engine]
acacia = ">=0.1.0"

[exports]
assets = ["assets/**"]
worlds = ["node_assets/**/*.acacia"]
scripts = ["dotnet/{pascal_name}/**/*.cs"]
"#
        ),
    )?;

    std::fs::write(
        dir.join(format!("dotnet/{pascal_name}/{pascal_name}.csproj")),
        format!(
            r#"<Project Sdk="Acacia.Sdk">
  <PropertyGroup>
    <AssemblyName>{pascal_name}</AssemblyName>
    <RootNamespace>{pascal_name}</RootNamespace>
  </PropertyGroup>
</Project>
"#
        ),
    )?;
    acacia_project::scaffold::write_dotnet_global_json(dir)?;

    std::fs::write(dir.join(".gitignore"), "bin/\nobj/\n")?;

    // Initialize the package's own repository: an inherited `GIT_DIR`,
    // `GIT_WORK_TREE` or `GIT_INDEX_FILE` would reinitialize another one instead.
    let _ = std::process::Command::new("git")
        .arg("init")
        .arg(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    eprintln!("created package '{pkg_name}' at {}", dir.display());
    Ok(())
}

/// Run one `git` step inside `package_dir`, inheriting stdio.
///
/// Returns the exit status rather than erroring on a non-zero exit, because the
/// publish sequence treats a failed step differently depending on which one it
/// is: the commit steps abort, the push only warns. `label` names the step when
/// the process cannot be spawned at all.
fn run_git(package_dir: &Path, args: &[&str], label: &'static str) -> Result<std::process::ExitStatus, CliError> {
    std::process::Command::new("git")
        .args(args)
        .current_dir(package_dir)
        .status()
        .map_err(|source| CliError::GitSpawn { command: label, source })
}

/// Publish the package in `package_dir`; whether the push reached its remote.
fn publish(package_dir: &Path, version: &str) -> Result<(String, bool), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "pkg_publish", version).entered();
    // 1. Validate package.toml
    let manifest = PackageManifest::load(package_dir)?;
    eprintln!(
        "publishing {} v{} -> v{version}",
        manifest.package.name, manifest.package.version
    );

    // Validate version is valid semver
    let _ver = Version::parse(version).map_err(|source| CliError::InvalidVersion {
        kind: "version",
        value: version.to_string(),
        source,
    })?;

    // Validate exports exist
    if manifest.exports.assets.is_empty() && manifest.exports.worlds.is_empty() && manifest.exports.scripts.is_empty() {
        eprintln!(
            "WARNING: package has no exports defined. \
             Consider adding [exports] to package.toml."
        );
    }

    // 2. Update version in package.toml using toml_edit for format preservation
    let toml_path = package_dir.join("package.toml");
    let content = std::fs::read_to_string(&toml_path)?;
    let mut doc: toml_edit::DocumentMut = content.parse()?;

    doc["package"]["version"] = toml_edit::value(version);
    std::fs::write(&toml_path, doc.to_string())?;

    // 3. Commit the version bump
    let status = run_git(package_dir, &["add", "package.toml"], "git add")?;
    if !status.success() {
        return Err(CliError::GitNonZeroExit {
            command: "git add package.toml",
            status,
        });
    }

    let commit_msg = format!("Release v{version}");
    let status = run_git(package_dir, &["commit", "-m", &commit_msg], "git commit")?;
    if !status.success() {
        return Err(CliError::GitNonZeroExit {
            command: "git commit",
            status,
        });
    }

    // 4. Create git tag
    let tag_name = format!("v{version}");
    let status = run_git(package_dir, &["tag", &tag_name], "git tag")?;
    if !status.success() {
        return Err(CliError::GitTagNonZeroExit { tag: tag_name, status });
    }

    // 5. Push commit + tag to origin
    let pushed = run_git(package_dir, &["push", "origin", "HEAD", "--tags"], "git push")?.success();
    if !pushed {
        eprintln!("WARNING: git push failed. Tag {tag_name} created locally but not pushed.");
    }

    eprintln!("published {} v{version}", manifest.package.name);
    Ok((manifest.package.name, pushed))
}

fn convert_raw_deps(
    raw: &HashMap<String, acacia_project::manifest::RawPackageDep>,
) -> Result<HashMap<String, PackageDependency>, CliError> {
    let mut deps = HashMap::new();
    for (name, raw_dep) in raw {
        acacia_pkg::manifest::validate_package_name(name).map_err(|source| CliError::InvalidPackageName {
            kind: "package dependency name",
            name: name.clone(),
            source,
        })?;
        let source_count = usize::from(raw_dep.path.is_some())
            + usize::from(raw_dep.registry.is_some())
            + usize::from(raw_dep.git.is_some());
        if source_count != 1 {
            return Err(CliError::DependencySourceCount { name: name.clone() });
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
                return Err(CliError::DependencyRegistryDisabled { name: name.clone() });
            }
            reject_dep_field(name, raw_dep.tag.as_deref(), "`tag`", "registry dependency")?;
            reject_dep_field(name, raw_dep.branch.as_deref(), "`branch`", "registry dependency")?;
            reject_dep_field(name, raw_dep.rev.as_deref(), "`rev`", "registry dependency")?;
            let version = raw_dep
                .version
                .as_deref()
                .ok_or_else(|| CliError::RegistryDependencyMissingVersion { name: name.clone() })?
                .to_string();
            require_dep_value(name, &version, "`version`")?;
            semver::VersionReq::parse(&version).map_err(|source| CliError::RegistryDependencyInvalidVersion {
                name: name.clone(),
                source,
            })?;
            PackageDependency::Registry { version }
        } else if let Some(git) = &raw_dep.git {
            require_dep_value(name, git, "`git`")?;
            reject_dep_field(name, raw_dep.version.as_deref(), "`version`", "git dependency")?;
            let selector_count = usize::from(raw_dep.tag.is_some())
                + usize::from(raw_dep.branch.is_some())
                + usize::from(raw_dep.rev.is_some());
            if selector_count != 1 {
                return Err(CliError::GitDependencySelectorCount { name: name.clone() });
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
                return Err(CliError::GitDependencyMissingSelector { name: name.clone() });
            }
        } else {
            return Err(CliError::DependencyMissingSource { name: name.clone() });
        };
        deps.insert(name.clone(), dep);
    }
    Ok(deps)
}

fn require_dep_value(name: &str, value: &str, field: &'static str) -> Result<(), CliError> {
    if value.trim().is_empty() {
        return Err(CliError::DependencyEmptyField {
            name: name.to_string(),
            field,
        });
    }
    Ok(())
}

fn reject_dep_field(name: &str, value: Option<&str>, field: &'static str, owner: &'static str) -> Result<(), CliError> {
    if value.is_some() {
        return Err(CliError::DependencyForbiddenField {
            name: name.to_string(),
            owner,
            field,
        });
    }
    Ok(())
}

mod util;
use util::*;

#[cfg(test)]
#[path = "tests/pkg/mod.rs"]
mod tests;

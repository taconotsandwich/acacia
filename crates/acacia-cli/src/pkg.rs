use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_pkg::checkout::Checkout;
use acacia_pkg::dependency::PackageDependency;
use acacia_pkg::error::PkgError;
use acacia_pkg::git_cache::GitCache;
use acacia_pkg::git_version_provider::GitVersionProvider;
use acacia_pkg::local_overrides::LocalOverrides;
use acacia_pkg::lockfile::{Lockfile, LockfileEntry};
use acacia_pkg::manifest::PackageManifest;
use acacia_pkg::resolver::Resolver;
use semver::Version;

use crate::error::CliError;

pub fn cmd_pkg_install(project_dir: &Path) -> Result<(), CliError> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_dir)?;
    let overrides = LocalOverrides::load(project_dir).map_err(pkg_err)?;

    let lockfile_path = project_dir.join("packages.lock");
    let lockfile = if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        Lockfile::from_toml(&content).map_err(pkg_err)?
    } else if manifest.packages.is_empty() {
        eprintln!("no packages declared, nothing to install");
        return Ok(());
    } else {
        // No lockfile -- resolve from scratch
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
        // Security: warn about untrusted sources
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

pub fn cmd_pkg_add(
    project_dir: &Path,
    name_or_url: &str,
    tag: Option<&str>,
    branch: Option<&str>,
    is_path: bool,
) -> Result<(), CliError> {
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
        let manifest = PackageManifest::load(&path).map_err(pkg_err)?;
        manifest.package.name
    } else {
        let cache = GitCache::new().map_err(pkg_err)?;
        let url = dep
            .git_url()
            .ok_or_else(|| CliError::Other("cannot determine git URL".to_string()))?;
        cache.ensure_cloned("_temp", url).map_err(pkg_err)?;

        // Try to read package.toml from HEAD
        let sha = cache.resolve_ref("_temp", url, "HEAD").map_err(pkg_err)?;
        let content = cache
            .read_file_at_commit("_temp", url, &sha, "package.toml")
            .map_err(|_| PkgError::NotAPackage(PathBuf::from(url)))
            .map_err(pkg_err)?;
        let manifest = PackageManifest::from_toml(&content).map_err(pkg_err)?;
        manifest.package.name
    };

    // Write to acacia.toml using toml_edit for format preservation
    let acacia_toml_path = project_dir.join("acacia.toml");
    let content = std::fs::read_to_string(&acacia_toml_path)?;
    let mut doc: toml_edit::DocumentMut = content
        .parse()
        .map_err(|e: toml_edit::TomlError| CliError::Other(e.to_string()))?;

    if doc.get("packages").is_none() {
        doc["packages"] = toml_edit::Item::Table(toml_edit::Table::new());
    }

    let packages_table = doc["packages"]
        .as_table_mut()
        .ok_or_else(|| CliError::Other("[packages] is not a table".to_string()))?;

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
    cmd_pkg_install(project_dir)?;
    Ok(())
}

pub fn cmd_pkg_remove(project_dir: &Path, name: &str) -> Result<(), CliError> {
    // Check if any other package depends on this one
    let lockfile_path = project_dir.join("packages.lock");
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let lockfile = Lockfile::from_toml(&content).map_err(pkg_err)?;
        for entry in &lockfile.packages {
            if entry.dependencies.contains(&name.to_string()) {
                return Err(pkg_err(PkgError::DependencyRequired {
                    name: name.to_string(),
                    dependent: entry.name.clone(),
                }));
            }
        }
    }

    // Remove from acacia.toml
    let acacia_toml_path = project_dir.join("acacia.toml");
    let content = std::fs::read_to_string(&acacia_toml_path)?;
    let mut doc: toml_edit::DocumentMut = content
        .parse()
        .map_err(|e: toml_edit::TomlError| CliError::Other(e.to_string()))?;

    if let Some(packages) = doc.get_mut("packages").and_then(|p| p.as_table_mut()) {
        packages.remove(name);
    }

    std::fs::write(&acacia_toml_path, doc.to_string())?;

    // Remove from lockfile
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let mut lockfile = Lockfile::from_toml(&content).map_err(pkg_err)?;
        lockfile.remove(name);
        let toml_str = lockfile.to_toml().map_err(pkg_err)?;
        std::fs::write(&lockfile_path, &toml_str)?;
    }

    // Remove checkout
    let checkout = Checkout::new(project_dir);
    checkout.remove(name).map_err(pkg_err)?;

    eprintln!("removed {name}");
    Ok(())
}

pub fn cmd_pkg_update(project_dir: &Path, name: Option<&str>) -> Result<(), CliError> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_dir)?;
    let overrides = LocalOverrides::load(project_dir).map_err(pkg_err)?;
    let deps = convert_raw_deps(&manifest.packages)?;
    let engine_version = parse_engine_version(&manifest.engine.version)?;

    let cache = GitCache::new().map_err(pkg_err)?;
    let provider = GitVersionProvider::new(&cache);
    let resolver = Resolver::new(&provider, engine_version, &overrides);

    let lockfile_path = project_dir.join("packages.lock");

    if let Some(name) = name {
        // Partial update: re-resolve only the named package
        let mut lockfile = if lockfile_path.exists() {
            let content = std::fs::read_to_string(&lockfile_path)?;
            Lockfile::from_toml(&content).map_err(pkg_err)?
        } else {
            Lockfile::new()
        };

        // Re-resolve all deps (the resolver is flat, so we need full context)
        let graph = resolver.resolve(&deps).map_err(pkg_err)?;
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

        let toml_str = lockfile.to_toml().map_err(pkg_err)?;
        std::fs::write(&lockfile_path, &toml_str)?;
        eprintln!("updated {name}");
    } else {
        // Full update
        let graph = resolver.resolve(&deps).map_err(pkg_err)?;
        let lockfile = graph_to_lockfile(&graph);
        let toml_str = lockfile.to_toml().map_err(pkg_err)?;
        std::fs::write(&lockfile_path, &toml_str)?;
        eprintln!("updated all packages");
    }

    cmd_pkg_install(project_dir)?;
    Ok(())
}

pub fn cmd_pkg_list(project_dir: &Path) -> Result<(), CliError> {
    let lockfile_path = project_dir.join("packages.lock");
    if !lockfile_path.exists() {
        eprintln!("no packages.lock found");
        return Ok(());
    }

    let content = std::fs::read_to_string(&lockfile_path)?;
    let lockfile = Lockfile::from_toml(&content).map_err(pkg_err)?;
    let overrides = LocalOverrides::load(project_dir).map_err(pkg_err)?;

    for entry in &lockfile.packages {
        let commit_short = if entry.commit.len() >= 7 {
            &entry.commit[..7]
        } else {
            &entry.commit
        };
        let local_marker = if overrides.get(&entry.name).is_some() {
            " (local override)"
        } else {
            ""
        };
        println!(
            "{:<20} {:<10} {} ({}){}",
            entry.name, entry.version, entry.source, commit_short, local_marker
        );
    }

    Ok(())
}

pub fn cmd_pkg_new(name: &str) -> Result<(), CliError> {
    let dir = Path::new(name);
    if dir.exists() {
        return Err(CliError::Other(format!(
            "directory '{}' already exists",
            dir.display()
        )));
    }

    let pkg_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or(name);
    acacia_pkg::manifest::validate_package_name(pkg_name).map_err(|reason| {
        CliError::Other(format!("invalid package name '{pkg_name}': {reason}"))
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
            r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
    <AssemblyName>{pascal_name}</AssemblyName>
    <RootNamespace>{pascal_name}</RootNamespace>
    <Nullable>enable</Nullable>
    <ImplicitUsings>enable</ImplicitUsings>
  </PropertyGroup>
</Project>
"#
        ),
    )?;

    std::fs::write(dir.join(".gitignore"), "bin/\nobj/\n")?;

    // Initialize git repo
    let _ = std::process::Command::new("git")
        .arg("init")
        .arg(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    eprintln!("created package '{pkg_name}' at {}", dir.display());
    Ok(())
}

pub fn cmd_pkg_publish(package_dir: &Path, version: &str) -> Result<(), CliError> {
    // 1. Validate package.toml
    let manifest = PackageManifest::load(package_dir).map_err(pkg_err)?;
    eprintln!(
        "publishing {} v{} -> v{version}",
        manifest.package.name, manifest.package.version
    );

    // Validate version is valid semver
    let _ver = Version::parse(version)
        .map_err(|e| CliError::Other(format!("invalid version '{version}': {e}")))?;

    // Validate exports exist
    if manifest.exports.assets.is_empty()
        && manifest.exports.worlds.is_empty()
        && manifest.exports.scripts.is_empty()
    {
        eprintln!(
            "WARNING: package has no exports defined. \
             Consider adding [exports] to package.toml."
        );
    }

    // 2. Update version in package.toml using toml_edit for format preservation
    let toml_path = package_dir.join("package.toml");
    let content = std::fs::read_to_string(&toml_path)?;
    let mut doc: toml_edit::DocumentMut = content
        .parse()
        .map_err(|e: toml_edit::TomlError| CliError::Other(e.to_string()))?;

    doc["package"]["version"] = toml_edit::value(version);
    std::fs::write(&toml_path, doc.to_string())?;

    // 3. Commit the version bump
    let status = std::process::Command::new("git")
        .args(["add", "package.toml"])
        .current_dir(package_dir)
        .status()
        .map_err(|e| CliError::Other(format!("git add failed: {e}")))?;
    if !status.success() {
        return Err(CliError::Other("git add package.toml failed".to_string()));
    }

    let commit_msg = format!("Release v{version}");
    let status = std::process::Command::new("git")
        .args(["commit", "-m", &commit_msg])
        .current_dir(package_dir)
        .status()
        .map_err(|e| CliError::Other(format!("git commit failed: {e}")))?;
    if !status.success() {
        return Err(CliError::Other("git commit failed".to_string()));
    }

    // 4. Create git tag
    let tag_name = format!("v{version}");
    let status = std::process::Command::new("git")
        .args(["tag", &tag_name])
        .current_dir(package_dir)
        .status()
        .map_err(|e| CliError::Other(format!("git tag failed: {e}")))?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "git tag {tag_name} failed (tag may already exist)"
        )));
    }

    // 5. Push commit + tag to origin
    let status = std::process::Command::new("git")
        .args(["push", "origin", "HEAD", "--tags"])
        .current_dir(package_dir)
        .status()
        .map_err(|e| CliError::Other(format!("git push failed: {e}")))?;
    if !status.success() {
        eprintln!("WARNING: git push failed. Tag {tag_name} created locally but not pushed.");
    }

    eprintln!("published {} v{version}", manifest.package.name);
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
    // Source format: "git+URL?tag=..." or "git+URL?branch=..." etc.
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

fn to_pascal_case(s: &str) -> String {
    s.split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    upper + chars.as_str()
                }
            }
        })
        .collect()
}

fn pkg_err(e: PkgError) -> CliError {
    CliError::Other(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn create_test_project(dir: &Path, packages_toml: &str) -> PathBuf {
        let project_dir = dir.join("test-project");
        std::fs::create_dir_all(&project_dir).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"[project]
name = "test-game"

[engine]
version = "0.1.0"

{packages_toml}
"#
            ),
        )
        .unwrap();
        project_dir
    }

    #[test]
    fn cmd_pkg_new_creates_scaffold() {
        let dir = tempfile::tempdir().unwrap();
        let pkg_path = dir.path().join("my-package");

        cmd_pkg_new(pkg_path.to_str().unwrap()).unwrap();

        assert!(pkg_path.join("package.toml").exists());
        assert!(pkg_path.join("assets").is_dir());
        assert!(pkg_path.join("node_assets").is_dir());
        assert!(pkg_path.join("dotnet/MyPackage/MyPackage.csproj").exists());
        assert!(pkg_path.join(".gitignore").exists());

        let manifest_str = std::fs::read_to_string(pkg_path.join("package.toml")).unwrap();
        let manifest = PackageManifest::from_toml(&manifest_str).unwrap();
        assert_eq!(manifest.package.name, "my-package");
    }

    #[test]
    fn cmd_pkg_new_rejects_invalid_package_name() {
        let dir = tempfile::tempdir().unwrap();
        let pkg_path = dir.path().join("bad package");

        let result = cmd_pkg_new(pkg_path.to_str().unwrap());
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("invalid package name"),
            "expected invalid package name error"
        );
    }

    #[test]
    fn cmd_pkg_list_no_lockfile() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = create_test_project(dir.path(), "");
        cmd_pkg_list(&project_dir).unwrap();
    }

    #[test]
    fn cmd_pkg_list_with_lockfile() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = create_test_project(dir.path(), "");
        std::fs::write(
            project_dir.join("packages.lock"),
            r#"version = 1

[[package]]
name = "test-pkg"
version = "1.0.0"
source = "git+https://example.com/test-pkg?tag=v1.0.0"
commit = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0"
dependencies = []
"#,
        )
        .unwrap();

        cmd_pkg_list(&project_dir).unwrap();
    }

    #[test]
    fn cmd_pkg_remove_of_required_dep_fails() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = create_test_project(dir.path(), "");
        std::fs::write(
            project_dir.join("packages.lock"),
            r#"version = 1

[[package]]
name = "base"
version = "1.0.0"
source = "src"
commit = "aaa"
dependencies = ["utils"]

[[package]]
name = "utils"
version = "1.0.0"
source = "src"
commit = "bbb"
dependencies = []
"#,
        )
        .unwrap();

        let result = cmd_pkg_remove(&project_dir, "utils");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("required by") && err.contains("base"),
            "error should mention dependent: {err}"
        );
    }

    #[test]
    fn cmd_pkg_remove_leaf_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = create_test_project(
            dir.path(),
            r#"[packages]
leaf = { path = "../leaf" }
"#,
        );
        std::fs::write(
            project_dir.join("packages.lock"),
            r#"version = 1

[[package]]
name = "leaf"
version = "1.0.0"
source = "src"
commit = "aaa"
dependencies = []
"#,
        )
        .unwrap();

        cmd_pkg_remove(&project_dir, "leaf").unwrap();

        let content = std::fs::read_to_string(project_dir.join("acacia.toml")).unwrap();
        assert!(
            !content.contains("leaf"),
            "leaf should be removed from acacia.toml"
        );

        let lockfile_content = std::fs::read_to_string(project_dir.join("packages.lock")).unwrap();
        assert!(
            !lockfile_content.contains("leaf"),
            "leaf should be removed from lockfile"
        );
    }

    #[test]
    fn scaffold_gitignore_includes_packages() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("gitignore-test");
        acacia_project::scaffold::create_project(
            &project_path,
            "test",
            acacia_project::scaffold::ScaffoldOptions::default(),
        )
        .unwrap();

        let content = std::fs::read_to_string(project_path.join(".gitignore")).unwrap();
        assert!(
            content.contains(".acacia-packages/"),
            "gitignore should include .acacia-packages/"
        );
        assert!(
            content.contains("acacia.local.toml"),
            "gitignore should include acacia.local.toml"
        );
    }

    #[test]
    fn cmd_pkg_add_with_non_package_path_fails() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = create_test_project(dir.path(), "");
        let empty_dir = dir.path().join("not-a-package");
        std::fs::create_dir_all(&empty_dir).unwrap();

        let result = cmd_pkg_add(&project_dir, empty_dir.to_str().unwrap(), None, None, true);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("not a package") || err.contains("package.toml"),
            "error should mention missing package.toml: {err}"
        );
    }

    #[test]
    fn convert_raw_deps_rejects_multiple_sources() {
        let mut raw = HashMap::new();
        raw.insert(
            "pixel-fx".to_string(),
            acacia_project::manifest::RawPackageDep {
                git: Some("https://example.com/pixel-fx".to_string()),
                tag: Some("v1.0.0".to_string()),
                branch: None,
                rev: None,
                path: Some("../pixel-fx".to_string()),
                registry: None,
                version: None,
            },
        );

        let err = convert_raw_deps(&raw).unwrap_err().to_string();
        assert!(err.contains("exactly one"), "error: {err}");
    }

    #[test]
    fn convert_raw_deps_rejects_multiple_git_selectors() {
        let mut raw = HashMap::new();
        raw.insert(
            "pixel-fx".to_string(),
            acacia_project::manifest::RawPackageDep {
                git: Some("https://example.com/pixel-fx".to_string()),
                tag: Some("v1.0.0".to_string()),
                branch: Some("main".to_string()),
                rev: None,
                path: None,
                registry: None,
                version: None,
            },
        );

        let err = convert_raw_deps(&raw).unwrap_err().to_string();
        assert!(err.contains("exactly one"), "error: {err}");
    }

    #[test]
    fn convert_raw_deps_rejects_invalid_registry_range() {
        let mut raw = HashMap::new();
        raw.insert(
            "pixel-fx".to_string(),
            acacia_project::manifest::RawPackageDep {
                git: None,
                tag: None,
                branch: None,
                rev: None,
                path: None,
                registry: Some(true),
                version: Some("latest".to_string()),
            },
        );

        let err = convert_raw_deps(&raw).unwrap_err().to_string();
        assert!(err.contains("invalid `version`"), "error: {err}");
    }

    #[test]
    fn to_pascal_case_converts() {
        assert_eq!(to_pascal_case("pixel-fx"), "PixelFx");
        assert_eq!(to_pascal_case("ui-toolkit"), "UiToolkit");
        assert_eq!(to_pascal_case("simple"), "Simple");
        assert_eq!(to_pascal_case("my_cool_package"), "MyCoolPackage");
    }

    #[test]
    fn parse_source_url_extracts_git_url() {
        assert_eq!(
            parse_source_url("git+https://github.com/foo/bar?tag=v1.0.0"),
            "https://github.com/foo/bar"
        );
        assert_eq!(
            parse_source_url("git+git@github.com:foo/bar.git?branch=main"),
            "git@github.com:foo/bar.git"
        );
    }
}

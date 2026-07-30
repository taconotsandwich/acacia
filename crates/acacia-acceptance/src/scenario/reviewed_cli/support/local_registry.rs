use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

use acacia_pkg::{
    dependency::PackageDependency,
    error::PkgError,
    resolver::{AvailableVersion, VersionProvider},
};
use semver::{Version, VersionReq};
use serde::Deserialize;

use super::git_process::{
    create_isolated_git_config, read_file_at_commit, run_git_bytes_with_environment, run_git_text,
};
use super::inventory::read_bounded_artifact_file;

const REGISTRY_SCHEMA: &str = "acacia-acceptance-local-registry";
const REGISTRY_VERSION: u32 = 1;
const REPOSITORY_ROOT: &str = ".c11-local-registry";
const GIT_CONFIG: &str = ".c11-gitconfig";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct LocalRegistry {
    schema: String,
    version: u32,
    projects: Vec<LocalProject>,
    packages: Vec<LocalPackageVersion>,
    #[serde(skip)]
    realizations: BTreeMap<(String, Version), PackageRealization>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalProject {
    id: String,
    engine_version: String,
    dependencies: Vec<LocalDependency>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct LocalDependency {
    pub(in crate::scenario) name: String,
    pub(in crate::scenario) requirement: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalPackageVersion {
    name: String,
    version: String,
    commit: String,
    #[serde(default)]
    engine: Option<String>,
    dependencies: Vec<LocalDependency>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) struct PackageRealization {
    pub(in crate::scenario) name: String,
    pub(in crate::scenario) version: Version,
    pub(in crate::scenario) commit: String,
    pub(in crate::scenario) source: String,
    pub(in crate::scenario) repository: PathBuf,
    pub(in crate::scenario) dependencies: Vec<LocalDependency>,
}

pub(in crate::scenario) struct LocalProjectRequest {
    pub(in crate::scenario) engine_version: Version,
    pub(in crate::scenario) dependencies: HashMap<String, PackageDependency>,
}

struct RepositorySetup {
    root: PathBuf,
    retained: bool,
}

impl RepositorySetup {
    fn create(root: PathBuf) -> Result<Self, String> {
        fs::create_dir(&root)
            .map_err(|error| format!("create local registry repository root: {error}"))?;
        let setup = Self {
            root,
            retained: false,
        };
        match create_isolated_git_config(&setup.root.join(GIT_CONFIG)) {
            Ok(_) => Ok(setup),
            Err(error) => Err(setup.cleanup_failure(error)),
        }
    }

    fn retain(&mut self) {
        self.retained = true;
    }

    fn cleanup_failure(mut self, failure: String) -> String {
        match fs::remove_dir_all(&self.root) {
            Ok(()) => {
                self.retained = true;
                failure
            }
            Err(error) => format!(
                "{failure}; remove partial local registry root {}: {error}",
                self.root.display()
            ),
        }
    }
}

impl Drop for RepositorySetup {
    fn drop(&mut self) {
        if !self.retained {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

impl LocalRegistry {
    pub(in crate::scenario) fn load(path: &Path) -> Result<Self, String> {
        let bytes = read_bounded_artifact_file(path, None)
            .map_err(|error| format!("read immutable local registry: {error}"))?;
        let registry = serde_json::from_slice::<Self>(&bytes)
            .map_err(|error| format!("parse immutable local registry: {error}"))?;
        registry.validate()?;
        Ok(registry)
    }

    pub(in crate::scenario) fn materialize_repositories(
        &mut self,
        workspace_root: &Path,
    ) -> Result<PathBuf, String> {
        if !self.realizations.is_empty() {
            return Err("local registry repositories were already materialized".to_owned());
        }
        let repository_root = workspace_root.join(REPOSITORY_ROOT);
        if repository_root.exists() {
            return Err(format!(
                "local registry repository root already exists at {}",
                repository_root.display()
            ));
        }
        let mut setup = RepositorySetup::create(repository_root.clone())?;
        let materialization = (|| {
            let mut realizations = BTreeMap::new();
            let mut packages_by_name = BTreeMap::<String, Vec<&LocalPackageVersion>>::new();
            for package in &self.packages {
                packages_by_name
                    .entry(package.name.clone())
                    .or_default()
                    .push(package);
            }

            for (name, mut versions) in packages_by_name {
                versions.sort_by_key(|package| {
                    Version::parse(&package.version).expect("validated local package version")
                });
                let repository = repository_root.join(&name);
                initialize_repository(&repository)?;
                for (release_index, package) in versions.into_iter().enumerate() {
                    let version =
                        Version::parse(&package.version).expect("validated local package version");
                    write_release_files(&repository, package)?;
                    let commit = commit_release(&repository, &version, release_index)?;
                    if commit != package.commit {
                        return Err(format!(
                            "local registry package `{name}` v{version} materialized commit {commit} instead of reviewed {}",
                            package.commit
                        ));
                    }
                    let tag = format!("v{version}");
                    run_git(&repository, &["tag", &tag])?;
                    let tagged_commit =
                        run_git(&repository, &["rev-parse", &format!("{tag}^{{commit}}")])?;
                    if commit != tagged_commit {
                        return Err(format!(
                            "local registry tag `{tag}` resolves to {tagged_commit} instead of {commit}"
                        ));
                    }
                    let source = format!("git+{}?tag={tag}", repository.display());
                    realizations.insert(
                        (name.clone(), version.clone()),
                        PackageRealization {
                            name: name.clone(),
                            version,
                            commit,
                            source,
                            repository: repository.clone(),
                            dependencies: package.dependencies.clone(),
                        },
                    );
                }
                let status = run_git(&repository, &["status", "--porcelain"])?;
                if !status.is_empty() {
                    return Err(format!(
                        "materialized local registry repository `{name}` is dirty: {status}"
                    ));
                }
            }
            Ok(realizations)
        })();

        match materialization {
            Ok(realizations) => {
                self.realizations = realizations;
                setup.retain();
                Ok(repository_root)
            }
            Err(error) => Err(setup.cleanup_failure(error)),
        }
    }

    pub(in crate::scenario) fn project(&self, id: &str) -> Result<LocalProjectRequest, String> {
        self.require_materialized()?;
        let project = self
            .projects
            .iter()
            .find(|project| project.id == id)
            .ok_or_else(|| format!("local registry has no project `{id}`"))?;
        let engine_version = Version::parse(&project.engine_version)
            .map_err(|error| format!("project `{id}` engine version is invalid: {error}"))?;
        let dependencies = project
            .dependencies
            .iter()
            .map(|dependency| {
                (
                    dependency.name.clone(),
                    PackageDependency::Registry {
                        version: dependency.requirement.clone(),
                    },
                )
            })
            .collect();
        Ok(LocalProjectRequest {
            engine_version,
            dependencies,
        })
    }

    pub(in crate::scenario) fn realization(
        &self,
        name: &str,
        version: &Version,
    ) -> Result<&PackageRealization, String> {
        self.realizations
            .get(&(name.to_owned(), version.clone()))
            .ok_or_else(|| format!("local registry has no realized package `{name}` v{version}"))
    }

    pub(in crate::scenario) fn verify_repositories_unchanged(&self) -> Result<(), String> {
        self.require_materialized()?;
        let mut repositories = BTreeSet::new();
        for realization in self.realizations.values() {
            let tag = format!("v{}", realization.version);
            let commit = run_git(
                &realization.repository,
                &["rev-parse", &format!("{tag}^{{commit}}")],
            )?;
            if commit != realization.commit {
                return Err(format!(
                    "local registry source `{}` moved from {} to {commit}",
                    realization.source, realization.commit
                ));
            }
            repositories.insert(realization.repository.as_path());
        }
        for repository in repositories {
            let status = run_git(repository, &["status", "--porcelain"])?;
            if !status.is_empty() {
                return Err(format!(
                    "local registry repository {} changed: {status}",
                    repository.display()
                ));
            }
        }
        Ok(())
    }

    fn require_materialized(&self) -> Result<(), String> {
        if self.realizations.len() != self.packages.len() {
            return Err(format!(
                "local registry materialized {} of {} package versions",
                self.realizations.len(),
                self.packages.len()
            ));
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema != REGISTRY_SCHEMA || self.version != REGISTRY_VERSION {
            return Err(format!(
                "local registry identifies `{}` v{} instead of `{REGISTRY_SCHEMA}` v{REGISTRY_VERSION}",
                self.schema, self.version
            ));
        }
        let mut project_ids = BTreeSet::new();
        for project in &self.projects {
            if project.id.is_empty() || !project_ids.insert(project.id.as_str()) {
                return Err(format!(
                    "local registry project identity `{}` is empty or duplicated",
                    project.id
                ));
            }
            Version::parse(&project.engine_version).map_err(|error| {
                format!(
                    "local registry project `{}` has invalid engine version: {error}",
                    project.id
                )
            })?;
            validate_dependencies(&project.dependencies)?;
        }
        let reviewed_projects = BTreeSet::from(["cycle", "diamond"]);
        if project_ids != reviewed_projects {
            return Err(format!(
                "local registry projects differ from the reviewed identities: {project_ids:?}"
            ));
        }

        let mut package_versions = BTreeSet::new();
        for package in &self.packages {
            acacia_pkg::manifest::validate_package_name(&package.name).map_err(|reason| {
                format!(
                    "local registry package name `{}` is invalid: {reason}",
                    package.name
                )
            })?;
            let version = Version::parse(&package.version).map_err(|error| {
                format!(
                    "local registry package `{}` has invalid version: {error}",
                    package.name
                )
            })?;
            if !package_versions.insert((package.name.as_str(), version)) {
                return Err(format!(
                    "local registry package `{}` v{} is duplicated",
                    package.name, package.version
                ));
            }
            if package.commit.len() != 40
                || !package
                    .commit
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            {
                return Err(format!(
                    "local registry package `{}` has invalid reviewed SHA-1 `{}`",
                    package.name, package.commit
                ));
            }
            if let Some(engine) = &package.engine {
                VersionReq::parse(engine).map_err(|error| {
                    format!(
                        "local registry package `{}` engine constraint is invalid: {error}",
                        package.name
                    )
                })?;
            }
            validate_dependencies(&package.dependencies)?;
        }
        let package_names = package_versions
            .iter()
            .map(|(name, _)| *name)
            .collect::<BTreeSet<_>>();
        for (owner, dependencies) in self
            .projects
            .iter()
            .map(|project| (project.id.as_str(), project.dependencies.as_slice()))
            .chain(
                self.packages
                    .iter()
                    .map(|package| (package.name.as_str(), package.dependencies.as_slice())),
            )
        {
            for dependency in dependencies {
                if !package_names.contains(dependency.name.as_str()) {
                    return Err(format!(
                        "local registry `{owner}` references unknown package `{}`",
                        dependency.name
                    ));
                }
            }
        }
        Ok(())
    }

    fn versions_for(&self, name: &str) -> Vec<&PackageRealization> {
        self.realizations
            .values()
            .filter(|package| package.name == name)
            .collect()
    }
}

impl VersionProvider for LocalRegistry {
    fn available_versions(
        &self,
        name: &str,
        _dependency: &PackageDependency,
    ) -> Result<Vec<AvailableVersion>, PkgError> {
        let versions = self
            .versions_for(name)
            .into_iter()
            .map(|package| AvailableVersion {
                version: package.version.clone(),
                commit: package.commit.clone(),
                source: package.source.clone(),
            })
            .collect::<Vec<_>>();
        if versions.is_empty() {
            Err(PkgError::PackageNotFound(name.to_owned()))
        } else {
            Ok(versions)
        }
    }

    fn package_dependencies(
        &self,
        name: &str,
        _dependency: &PackageDependency,
        version: &Version,
    ) -> Result<Vec<(String, PackageDependency)>, PkgError> {
        let package = self
            .realizations
            .get(&(name.to_owned(), version.clone()))
            .ok_or_else(|| PkgError::PackageNotFound(format!("{name} {version}")))?;
        Ok(package
            .dependencies
            .iter()
            .map(|dependency| {
                (
                    dependency.name.clone(),
                    PackageDependency::Registry {
                        version: dependency.requirement.clone(),
                    },
                )
            })
            .collect())
    }

    fn engine_constraint(
        &self,
        name: &str,
        _dependency: &PackageDependency,
        version: &Version,
    ) -> Result<Option<String>, PkgError> {
        self.packages
            .iter()
            .find(|package| {
                package.name == name
                    && Version::parse(&package.version).ok().as_ref() == Some(version)
            })
            .map(|package| package.engine.clone())
            .ok_or_else(|| PkgError::PackageNotFound(format!("{name} {version}")))
    }
}

fn initialize_repository(repository: &Path) -> Result<(), String> {
    fs::create_dir(repository).map_err(|error| {
        format!(
            "create local package repository {}: {error}",
            repository.display()
        )
    })?;
    run_git(repository, &["init", "--quiet", "--object-format=sha1"])?;
    run_git(
        repository,
        &["config", "user.email", "c11-package-fixture@invalid"],
    )?;
    run_git(repository, &["config", "user.name", "C11 Package Fixture"])?;
    run_git(repository, &["config", "commit.gpgSign", "false"])?;
    run_git(repository, &["config", "tag.gpgSign", "false"])?;
    run_git(repository, &["config", "core.autocrlf", "false"])?;
    run_git(repository, &["config", "core.eol", "lf"])?;
    run_git(
        repository,
        &["config", "core.hooksPath", ".git/c11-disabled-hooks"],
    )?;
    Ok(())
}

fn write_release_files(repository: &Path, package: &LocalPackageVersion) -> Result<(), String> {
    let mut manifest = format!(
        "[package]\nname = \"{}\"\nversion = \"{}\"\n\n",
        package.name, package.version
    );
    if let Some(engine) = &package.engine {
        manifest.push_str(&format!("[engine]\nacacia = \"{engine}\"\n\n"));
    }
    if !package.dependencies.is_empty() {
        manifest.push_str("[dependencies]\n");
        for dependency in &package.dependencies {
            manifest.push_str(&format!(
                "{} = {{ registry = true, version = \"{}\" }}\n",
                dependency.name, dependency.requirement
            ));
        }
        manifest.push('\n');
    }
    manifest.push_str("[exports]\nassets = [\"package-release.txt\"]\n");
    fs::write(repository.join("package.toml"), manifest)
        .map_err(|error| format!("write local package manifest: {error}"))?;
    fs::write(
        repository.join("package-release.txt"),
        format!("{} {}\n", package.name, package.version),
    )
    .map_err(|error| format!("write local package release marker: {error}"))?;
    Ok(())
}

fn commit_release(
    repository: &Path,
    version: &Version,
    release_index: usize,
) -> Result<String, String> {
    run_git(repository, &["add", "package.toml", "package-release.txt"])?;
    let timestamp = format!("2001-01-01T00:{:02}:00Z", release_index.min(59));
    let description = format!("git commit in {}", repository.display());
    let git_config = registry_git_config(repository)?;
    let message = format!("Release v{version}");
    run_git_bytes_with_environment(
        repository,
        &git_config,
        &["commit", "--quiet", "-m", &message],
        &description,
        &[
            ("GIT_AUTHOR_NAME", "C11 Package Fixture"),
            ("GIT_AUTHOR_EMAIL", "c11-package-fixture@invalid"),
            ("GIT_COMMITTER_NAME", "C11 Package Fixture"),
            ("GIT_COMMITTER_EMAIL", "c11-package-fixture@invalid"),
            ("GIT_AUTHOR_DATE", &timestamp),
            ("GIT_COMMITTER_DATE", &timestamp),
        ],
    )?;
    run_git(repository, &["rev-parse", "HEAD^{commit}"])
}

fn run_git(repository: &Path, arguments: &[&str]) -> Result<String, String> {
    let description = format!("git {} in {}", arguments.join(" "), repository.display());
    run_git_text(
        repository,
        &registry_git_config(repository)?,
        arguments,
        &description,
    )
}

pub(in crate::scenario) fn read_registry_file_at_commit(
    repository: &Path,
    commit: &str,
    file: &str,
) -> Result<Vec<u8>, String> {
    read_file_at_commit(repository, &registry_git_config(repository)?, commit, file)
}

pub(in crate::scenario) fn registry_git_config(repository: &Path) -> Result<PathBuf, String> {
    let root = repository.parent().ok_or_else(|| {
        format!(
            "local registry repository {} has no registry root",
            repository.display()
        )
    })?;
    let config = root.join(GIT_CONFIG);
    let metadata = fs::symlink_metadata(&config)
        .map_err(|error| format!("inspect isolated local-registry Git config: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() != 0 {
        return Err(format!(
            "isolated local-registry Git config {} is not one empty regular file",
            config.display()
        ));
    }
    Ok(config)
}

fn validate_dependencies(dependencies: &[LocalDependency]) -> Result<(), String> {
    let mut names = BTreeSet::new();
    for dependency in dependencies {
        acacia_pkg::manifest::validate_package_name(&dependency.name).map_err(|reason| {
            format!(
                "local registry dependency `{}` is invalid: {reason}",
                dependency.name
            )
        })?;
        if !names.insert(dependency.name.as_str()) {
            return Err(format!(
                "local registry dependency `{}` is duplicated",
                dependency.name
            ));
        }
        VersionReq::parse(&dependency.requirement).map_err(|error| {
            format!(
                "local registry dependency `{}` has invalid requirement: {error}",
                dependency.name
            )
        })?;
    }
    Ok(())
}

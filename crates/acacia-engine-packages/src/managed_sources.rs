mod props_check;

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{feature_sync::EnginePackageSyncReport, managed_engine_package_define, package_spec};
use props_check::props_condition_mismatches;

#[derive(Debug, thiserror::Error)]
pub enum ManagedSourceError {
    #[error("read {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("write {}: {source}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{source}")]
    ReadDirEntry {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("parse managed source catalog: {source}")]
    Parse {
        #[source]
        source: toml::de::Error,
    },
    #[error("invalid generated type ownership {name}")]
    InvalidGeneratedTypeOwnership { name: String },
    #[error("invalid generated type requirements for {name}")]
    InvalidGeneratedTypeRequirements { name: String },
    #[error("unknown or repeated managed project {project}")]
    InvalidManagedProject { project: String },
    #[error("invalid excluded directory {directory}")]
    InvalidExcludedDirectory { directory: String },
    #[error("empty source group in {project}")]
    EmptySourceGroup { project: String },
    #[error("empty package requirement in {project}")]
    EmptyPackageRequirement { project: String },
    #[error("unknown or repeated managed package {package}")]
    InvalidManagedPackage { package: String },
    #[error("invalid managed source {file} in {project}")]
    InvalidManagedSource { file: String, project: String },
    #[error("conflicting source ownership: {project}: {file}")]
    ConflictingSourceOwnership { project: String, file: String },
    #[error("managed source catalog must cover every managed project")]
    IncompleteProjectCoverage,
    #[error("managed source inventory cannot follow symlink {}", path.display())]
    SymlinkNotAllowed { path: PathBuf },
}

pub const CATALOG_PATH: &str = "crates/acacia-engine-packages/catalog/managed-sources.toml";
pub(crate) const CATALOG_TEXT: &str = include_str!("../catalog/managed-sources.toml");
pub const PROJECTS: [&str; 2] = [
    "dotnet/Acacia/Engine/Acacia.Engine.csproj",
    "dotnet/Acacia/Editor/Acacia.Editor.csproj",
];
/// Every project the catalog splits by package, with the name of its sync
/// report: the assemblies in [`PROJECTS`], then the test projects built
/// against them, which a narrowed engine build compiles only the tests of
/// its packages from.
const MANAGED_PROJECTS: [(&str, &str); 6] = [
    (PROJECTS[0], "managed-engine-sources"),
    (PROJECTS[1], "managed-editor-sources"),
    (
        "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
        "managed-engine-test-sources",
    ),
    (
        "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
        "managed-editor-test-sources",
    ),
    (
        "dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj",
        "managed-testing-test-sources",
    ),
    (
        "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj",
        "managed-weaver-test-sources",
    ),
];
/// Compile item metadata naming the engine packages that own a source's
/// editor surfaces; the editor's source generator reads it.
const EDITOR_OWNER_METADATA: &str = "AcaciaEnginePackages";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedSourceCatalog {
    #[serde(default)]
    pub generated_types: Vec<ManagedGeneratedType>,
    pub projects: Vec<ManagedProjectSources>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedGeneratedType {
    pub name: String,
    pub requirements: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedProjectSources {
    pub project: String,
    pub excluded_directories: Vec<String>,
    pub groups: Vec<ManagedSourceGroup>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedSourceGroup {
    /// Every clause requires at least one of its packages. No clauses means common source.
    pub requirements: Vec<Vec<String>>,
    pub files: Vec<String>,
}

impl ManagedSourceGroup {
    pub fn enabled(&self, packages: &BTreeSet<String>) -> bool {
        self.requirements
            .iter()
            .all(|clause| clause.iter().any(|package| packages.contains(package)))
    }

    /// The engine packages that own this group's editor surfaces: the
    /// clauses the managed editor's own `packages` do not satisfy, `,`
    /// between clauses and `|` between a clause's packages. Empty for
    /// editor core sources, whose surfaces every project shows.
    pub fn editor_owner(&self, packages: &BTreeSet<String>) -> String {
        self.requirements
            .iter()
            .filter(|clause| !clause.iter().any(|package| packages.contains(package)))
            .map(|clause| clause.join("|"))
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// The packages every managed editor runs with: `acacia-editor` and the
/// packages it requires.
fn editor_packages() -> BTreeSet<String> {
    crate::resolve_engine_packages([crate::EDITOR_CORE_PACKAGE])
        .expect("the catalog resolves the editor package")
        .enabled()
        .iter()
        .cloned()
        .collect()
}

impl ManagedSourceCatalog {
    pub fn load(root: &Path) -> Result<Self, ManagedSourceError> {
        let path = root.join(CATALOG_PATH);
        let text = std::fs::read_to_string(&path).map_err(|source| ManagedSourceError::Read { path, source })?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, ManagedSourceError> {
        let catalog: Self = toml::from_str(text).map_err(|source| ManagedSourceError::Parse { source })?;
        let mut projects = BTreeSet::new();
        let mut generated = BTreeSet::new();
        for item in &catalog.generated_types {
            if item.name.is_empty() || !generated.insert(&item.name) {
                return Err(ManagedSourceError::InvalidGeneratedTypeOwnership {
                    name: item.name.clone(),
                });
            }
            for clause in &item.requirements {
                if clause.is_empty() || clause.iter().any(|package| package_spec(package).is_none()) {
                    return Err(ManagedSourceError::InvalidGeneratedTypeRequirements {
                        name: item.name.clone(),
                    });
                }
            }
        }
        for project in &catalog.projects {
            if !MANAGED_PROJECTS.iter().any(|(known, _)| *known == project.project)
                || !projects.insert(project.project.as_str())
            {
                return Err(ManagedSourceError::InvalidManagedProject {
                    project: project.project.clone(),
                });
            }
            let mut files = BTreeSet::new();
            for directory in &project.excluded_directories {
                if !valid_path(directory) || directory.contains('/') {
                    return Err(ManagedSourceError::InvalidExcludedDirectory {
                        directory: directory.clone(),
                    });
                }
            }
            for group in &project.groups {
                if group.files.is_empty() {
                    return Err(ManagedSourceError::EmptySourceGroup {
                        project: project.project.clone(),
                    });
                }
                for clause in &group.requirements {
                    if clause.is_empty() {
                        return Err(ManagedSourceError::EmptyPackageRequirement {
                            project: project.project.clone(),
                        });
                    }
                    let mut seen = BTreeSet::new();
                    for package in clause {
                        if package_spec(package).is_none() || !seen.insert(package) {
                            return Err(ManagedSourceError::InvalidManagedPackage {
                                package: package.clone(),
                            });
                        }
                    }
                }
                for file in &group.files {
                    if !valid_managed_path(file) || !file.ends_with(".cs") || project.excluded(file) {
                        return Err(ManagedSourceError::InvalidManagedSource {
                            file: file.clone(),
                            project: project.project.clone(),
                        });
                    }
                    if !files.insert(file) {
                        return Err(ManagedSourceError::ConflictingSourceOwnership {
                            project: project.project.clone(),
                            file: file.clone(),
                        });
                    }
                }
            }
        }
        if projects != MANAGED_PROJECTS.iter().map(|(project, _)| *project).collect() {
            return Err(ManagedSourceError::IncompleteProjectCoverage);
        }
        Ok(catalog)
    }

    pub fn inventory_mismatches(&self, root: &Path) -> Result<Vec<String>, ManagedSourceError> {
        let mut mismatches = Vec::new();
        for project in &self.projects {
            let directory = root.join(&project.project).parent().unwrap().to_path_buf();
            let mut actual = BTreeSet::new();
            inventory(&directory, &directory, project, &mut actual)?;
            let mut expected = BTreeSet::new();
            for file in project.all_files() {
                if file.starts_with(SHARED_PREFIX) {
                    if !directory.join(&file).is_file() {
                        mismatches.push(format!("{}: missing owned source {file}", project.project));
                    }
                } else {
                    expected.insert(file);
                }
            }
            for file in actual.difference(&expected) {
                mismatches.push(format!("{}: unclassified source {file}", project.project));
            }
            for file in expected.difference(&actual) {
                mismatches.push(format!("{}: missing owned source {file}", project.project));
            }
        }
        Ok(mismatches)
    }
}

impl ManagedProjectSources {
    pub fn all_files(&self) -> BTreeSet<String> {
        self.groups
            .iter()
            .flat_map(|group| group.files.iter().cloned())
            .collect()
    }

    pub fn selected_files(&self, packages: &BTreeSet<String>) -> BTreeSet<String> {
        self.groups
            .iter()
            .filter(|group| group.enabled(packages))
            .flat_map(|group| group.files.iter().cloned())
            .collect()
    }

    pub fn props_path(&self) -> String {
        self.project.replace(".csproj", ".PackageSources.props")
    }

    pub fn generated_props(&self) -> String {
        let mut text = String::from(
            "<Project>\n  <!-- Generated from catalog/managed-sources.toml by the package sync command. -->\n  <PropertyGroup>\n    <EnableDefaultCompileItems>false</EnableDefaultCompileItems>\n  </PropertyGroup>\n",
        );
        // The editor build compiles every package's sources; the metadata
        // tells its startup session which surfaces a project's packages own.
        let editor = (self.project == PROJECTS[1]).then(editor_packages);
        if editor.is_some() {
            text.push_str(&format!(
                "  <ItemGroup>\n    <CompilerVisibleItemMetadata Include=\"Compile\" MetadataName=\"{EDITOR_OWNER_METADATA}\" />\n  </ItemGroup>\n"
            ));
        }
        for group in &self.groups {
            text.push_str("  <ItemGroup");
            if !group.requirements.is_empty() {
                let clauses = group
                    .requirements
                    .iter()
                    .map(|clause| {
                        let terms = clause
                            .iter()
                            .map(|package| {
                                let define = managed_engine_package_define(package);
                                format!(
                                    "$([System.String]::Concat(';', \
                                     '$(AcaciaEnginePackageDefines)', ';').Contains(';{};'))",
                                    define,
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" Or ");
                        format!("({terms})")
                    })
                    .collect::<Vec<_>>()
                    .join(" And ");
                text.push_str(&format!(
                    " Condition=\"'$(AcaciaEnginePackageDefines)' == '' Or ({clauses})\""
                ));
            }
            text.push_str(">\n");
            let owner = editor
                .as_ref()
                .map(|packages| group.editor_owner(packages))
                .unwrap_or_default();
            for file in &group.files {
                let link = file
                    .strip_prefix(SHARED_PREFIX)
                    .map(|name| format!(" Link=\"Shared/{name}\""))
                    .unwrap_or_default();
                if owner.is_empty() {
                    text.push_str(&format!("    <Compile Include=\"{file}\"{link} />\n"));
                } else {
                    text.push_str(&format!(
                        "    <Compile Include=\"{file}\"{link} {EDITOR_OWNER_METADATA}=\"{owner}\" />\n"
                    ));
                }
            }
            text.push_str("  </ItemGroup>\n");
        }
        text.push_str("</Project>\n");
        text
    }

    fn excluded(&self, file: &str) -> bool {
        file.split('/')
            .any(|part| self.excluded_directories.iter().any(|dir| dir == part))
    }
}

const SHARED_PREFIX: &str = "../Shared/";

fn valid_managed_path(path: &str) -> bool {
    valid_path(path.strip_prefix(SHARED_PREFIX).unwrap_or(path))
}

fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn inventory(
    root: &Path,
    directory: &Path,
    project: &ManagedProjectSources,
    output: &mut BTreeSet<String>,
) -> Result<(), ManagedSourceError> {
    for entry in std::fs::read_dir(directory).map_err(|source| ManagedSourceError::Read {
        path: directory.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| ManagedSourceError::ReadDirEntry {
            path: directory.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        if project.excluded(&relative) {
            continue;
        }
        let kind = entry.file_type().map_err(|source| ManagedSourceError::ReadDirEntry {
            path: path.clone(),
            source,
        })?;
        if kind.is_symlink() {
            return Err(ManagedSourceError::SymlinkNotAllowed { path });
        }
        if kind.is_dir() {
            inventory(root, &path, project, output)?;
        } else if path.extension().is_some_and(|extension| extension == "cs") {
            output.insert(relative);
        }
    }
    Ok(())
}

pub fn sync_reports(root: &Path, write: bool) -> Result<Vec<EnginePackageSyncReport>, ManagedSourceError> {
    let catalog = ManagedSourceCatalog::load(root)?;
    let inventory = catalog.inventory_mismatches(root)?;
    let mut reports = Vec::new();
    for project in &catalog.projects {
        let path = root.join(project.props_path());
        let expected = project.generated_props();
        let actual = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(source) => return Err(ManagedSourceError::Read { path, source }),
        };
        let drift = actual != expected;
        if write && drift {
            std::fs::write(&path, &expected).map_err(|source| ManagedSourceError::Write {
                path: path.clone(),
                source,
            })?;
        }
        let mut mismatches = inventory
            .iter()
            .filter(|message| message.starts_with(&project.project))
            .cloned()
            .collect::<Vec<_>>();
        mismatches.extend(props_condition_mismatches(root, project, &expected));
        if drift && !write {
            mismatches.push("managed source rules differ; run just packages sync --write".into());
        }
        let name = MANAGED_PROJECTS
            .iter()
            .find(|(known, _)| *known == project.project)
            .map(|(_, name)| *name)
            .expect("the catalog parse admits only managed projects");
        reports.push(EnginePackageSyncReport {
            name,
            manifest: path,
            mismatches,
            updated: write && drift,
        });
    }
    Ok(reports)
}

#[cfg(test)]
#[path = "tests/managed_sources.rs"]
mod tests;

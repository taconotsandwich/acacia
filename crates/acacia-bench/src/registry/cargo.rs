use super::{BenchmarkTarget, Runner};
use acacia_dev_support::WorkspaceMetadataError;
use cargo_metadata::{Package, Target, TargetKind};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs, io,
    path::{Path, PathBuf, StripPrefixError},
};

#[derive(Debug)]
pub enum CargoRegistryError {
    WorkspaceMetadata {
        manifest: PathBuf,
        source: WorkspaceMetadataError,
    },
    DuplicatePackage {
        name: String,
        first: PathBuf,
        second: PathBuf,
    },
    UnknownPackage {
        package: String,
        manifest: PathBuf,
    },
    MissingTarget {
        label: &'static str,
        name: String,
        manifest: PathBuf,
    },
    MissingTargetPackage {
        target_id: String,
    },
    MissingTargetWorkload {
        target_id: String,
    },
    ResolveTarget {
        target_id: String,
        source: Box<CargoRegistryError>,
    },
    CanonicalizeWorkspace {
        target_id: String,
        root: PathBuf,
        source: io::Error,
    },
    CanonicalizeManifest {
        target_id: String,
        manifest: PathBuf,
        source: io::Error,
    },
    ManifestOutsideWorkspace {
        target_id: String,
        manifest: PathBuf,
        root: PathBuf,
        source: StripPrefixError,
    },
    NonUnicodeManifestPath {
        target_id: String,
        manifest: PathBuf,
    },
    DuplicateRequiredFeature {
        target_id: String,
        workload: String,
        feature: String,
        manifest: PathBuf,
    },
    UnknownRequiredFeature {
        target_id: String,
        workload: String,
        feature: String,
        manifest: PathBuf,
    },
}

impl fmt::Display for CargoRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceMetadata { manifest, source } => {
                write!(f, "Cargo workspace {}: {source}", manifest.display())
            }
            Self::DuplicatePackage { name, first, second } => {
                write!(
                    f,
                    "Cargo package {name} is declared by both {} and {}",
                    first.display(),
                    second.display()
                )
            }
            Self::UnknownPackage { package, manifest } => {
                write!(f, "Cargo package {package} is not a member of {}", manifest.display())
            }
            Self::MissingTarget { label, name, manifest } => {
                write!(f, "Cargo {label} {name} is missing from {}", manifest.display())
            }
            Self::MissingTargetPackage { target_id } => write!(f, "{target_id}: Cargo benchmark package is missing"),
            Self::MissingTargetWorkload { target_id } => write!(f, "{target_id}: Cargo workload name is missing"),
            Self::ResolveTarget { target_id, source } => write!(f, "{target_id}: {source}"),
            Self::CanonicalizeWorkspace {
                target_id,
                root,
                source,
            } => write!(f, "{target_id}: resolve Cargo workspace {}: {source}", root.display()),
            Self::CanonicalizeManifest {
                target_id,
                manifest,
                source,
            } => write!(
                f,
                "{target_id}: resolve Cargo manifest {}: {source}",
                manifest.display()
            ),
            Self::ManifestOutsideWorkspace {
                target_id,
                manifest,
                root,
                source,
            } => write!(
                f,
                "{target_id}: Cargo manifest {} is outside workspace {}: {source}",
                manifest.display(),
                root.display()
            ),
            Self::NonUnicodeManifestPath { target_id, manifest } => {
                write!(
                    f,
                    "{target_id}: Cargo manifest path is not Unicode: {}",
                    manifest.display()
                )
            }
            Self::DuplicateRequiredFeature {
                target_id,
                workload,
                feature,
                manifest,
            } => write!(
                f,
                "{target_id}: Cargo target {workload} repeats required feature {feature} in {}",
                manifest.display()
            ),
            Self::UnknownRequiredFeature {
                target_id,
                workload,
                feature,
                manifest,
            } => write!(
                f,
                "{target_id}: Cargo target {workload} requires unknown feature {feature} in {}",
                manifest.display()
            ),
        }
    }
}

impl std::error::Error for CargoRegistryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceMetadata { source, .. } => Some(source),
            Self::ResolveTarget { source, .. } => Some(source.as_ref()),
            Self::CanonicalizeWorkspace { source, .. } | Self::CanonicalizeManifest { source, .. } => Some(source),
            Self::ManifestOutsideWorkspace { source, .. } => Some(source),
            Self::DuplicatePackage { .. }
            | Self::UnknownPackage { .. }
            | Self::MissingTarget { .. }
            | Self::MissingTargetPackage { .. }
            | Self::MissingTargetWorkload { .. }
            | Self::NonUnicodeManifestPath { .. }
            | Self::DuplicateRequiredFeature { .. }
            | Self::UnknownRequiredFeature { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CargoWorkspace {
    pub packages: BTreeMap<String, Package>,
    pub manifest: PathBuf,
}

impl CargoWorkspace {
    pub fn load(root: &Path) -> Result<Self, CargoRegistryError> {
        let metadata =
            acacia_dev_support::workspace_metadata(root).map_err(|source| CargoRegistryError::WorkspaceMetadata {
                manifest: root.join("Cargo.toml"),
                source,
            })?;
        let mut packages = BTreeMap::new();
        for package in metadata.packages {
            if !metadata.workspace_members.contains(&package.id) {
                continue;
            }
            let name = package.name.to_string();
            let second = package.manifest_path.as_std_path().to_path_buf();
            if let Some(previous) = packages.insert(name.clone(), package) {
                return Err(CargoRegistryError::DuplicatePackage {
                    name,
                    first: previous.manifest_path.into_std_path_buf(),
                    second,
                });
            }
        }
        Ok(Self {
            packages,
            manifest: metadata.workspace_root.join("Cargo.toml").into_std_path_buf(),
        })
    }

    pub fn resolve(
        &self,
        package: &str,
        name: &str,
        kind: TargetKind,
    ) -> Result<(&Package, &Target), CargoRegistryError> {
        let package = self
            .packages
            .get(package)
            .ok_or_else(|| CargoRegistryError::UnknownPackage {
                package: package.to_owned(),
                manifest: self.manifest.clone(),
            })?;
        let label = match kind {
            TargetKind::Bench => "bench",
            TargetKind::Example => "example",
            _ => "target",
        };
        let target = package
            .targets
            .iter()
            .find(|target| target.name == name && target.kind.contains(&kind))
            .ok_or_else(|| CargoRegistryError::MissingTarget {
                label,
                name: name.to_owned(),
                manifest: package.manifest_path.as_std_path().to_path_buf(),
            })?;
        Ok((package, target))
    }
}

pub(super) fn hydrate(
    root: &Path,
    workspace: &CargoWorkspace,
    targets: &mut BTreeMap<String, BenchmarkTarget>,
) -> Result<(), CargoRegistryError> {
    for target in targets.values_mut() {
        let Some(kind) = cargo_kind(target.runner) else {
            continue;
        };
        let package_name = target
            .package
            .as_deref()
            .ok_or_else(|| CargoRegistryError::MissingTargetPackage {
                target_id: target.id.clone(),
            })?;
        let name = if kind == TargetKind::Bench {
            target.bench.as_deref()
        } else {
            target.example.as_deref()
        }
        .ok_or_else(|| CargoRegistryError::MissingTargetWorkload {
            target_id: target.id.clone(),
        })?;
        let (package, cargo_target) =
            workspace
                .resolve(package_name, name, kind)
                .map_err(|source| CargoRegistryError::ResolveTarget {
                    target_id: target.id.clone(),
                    source: Box::new(source),
                })?;
        let root = fs::canonicalize(root).map_err(|source| CargoRegistryError::CanonicalizeWorkspace {
            target_id: target.id.clone(),
            root: root.to_path_buf(),
            source,
        })?;
        // Cargo reports paths as reached, so a root behind a symlink, like
        // macOS's /var in front of /private/var, only matches once both
        // sides are resolved.
        let manifest =
            fs::canonicalize(&package.manifest_path).map_err(|source| CargoRegistryError::CanonicalizeManifest {
                target_id: target.id.clone(),
                manifest: package.manifest_path.as_std_path().to_path_buf(),
                source,
            })?;
        let relative = manifest
            .strip_prefix(&root)
            .map_err(|source| CargoRegistryError::ManifestOutsideWorkspace {
                target_id: target.id.clone(),
                manifest: manifest.clone(),
                root: root.clone(),
                source,
            })?;
        target.project = Some(
            relative
                .to_str()
                .ok_or_else(|| CargoRegistryError::NonUnicodeManifestPath {
                    target_id: target.id.clone(),
                    manifest: manifest.clone(),
                })?
                .to_owned(),
        );
        let mut features = BTreeSet::new();
        for feature in &cargo_target.required_features {
            if !features.insert(feature) {
                return Err(CargoRegistryError::DuplicateRequiredFeature {
                    target_id: target.id.clone(),
                    workload: name.to_owned(),
                    feature: feature.clone(),
                    manifest: manifest.clone(),
                });
            }
            if !package.features.contains_key(feature) {
                return Err(CargoRegistryError::UnknownRequiredFeature {
                    target_id: target.id.clone(),
                    workload: name.to_owned(),
                    feature: feature.clone(),
                    manifest: manifest.clone(),
                });
            }
        }
        target.features = cargo_target.required_features.clone();
        target.package_features = package.features.clone();
    }
    Ok(())
}

fn cargo_kind(runner: Runner) -> Option<TargetKind> {
    match runner {
        Runner::CargoCriterion | Runner::CargoInstructions | Runner::CargoCallgrind | Runner::CargoCounter => {
            Some(TargetKind::Bench)
        }
        Runner::CargoExample => Some(TargetKind::Example),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/registry/cargo.rs"]
mod tests;

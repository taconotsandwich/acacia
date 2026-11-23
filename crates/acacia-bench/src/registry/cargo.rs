use super::{BenchmarkTarget, Runner};
use cargo_metadata::{Package, Target, TargetKind};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default)]
pub struct CargoWorkspace {
    pub packages: BTreeMap<String, Package>,
    pub manifest: PathBuf,
}

impl CargoWorkspace {
    pub fn load(root: &Path) -> Result<Self, String> {
        let metadata = acacia_dev_support::workspace_metadata(root).map_err(|error| {
            format!(
                "Cargo workspace {}: {error}",
                root.join("Cargo.toml").display()
            )
        })?;
        let mut packages = BTreeMap::new();
        for package in metadata.packages {
            if !metadata.workspace_members.contains(&package.id) {
                continue;
            }
            let name = package.name.to_string();
            if let Some(previous) = packages.insert(name.clone(), package) {
                return Err(format!(
                    "Cargo package {name} is declared by both {} and {}",
                    previous.manifest_path, packages[&name].manifest_path
                ));
            }
        }
        Ok(Self {
            packages,
            manifest: metadata
                .workspace_root
                .join("Cargo.toml")
                .into_std_path_buf(),
        })
    }

    pub fn resolve(
        &self,
        package: &str,
        name: &str,
        kind: TargetKind,
    ) -> Result<(&Package, &Target), String> {
        let package = self.packages.get(package).ok_or_else(|| {
            format!(
                "Cargo package {package} is not a member of {}",
                self.manifest.display()
            )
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
            .ok_or_else(|| {
                format!(
                    "Cargo {label} {name} is missing from {}",
                    package.manifest_path
                )
            })?;
        Ok((package, target))
    }
}

pub(super) fn hydrate(
    root: &Path,
    workspace: &CargoWorkspace,
    targets: &mut BTreeMap<String, BenchmarkTarget>,
) -> Result<(), String> {
    for target in targets.values_mut() {
        let Some(kind) = cargo_kind(target.runner) else {
            continue;
        };
        let package_name = target
            .package
            .as_deref()
            .ok_or_else(|| format!("{}: Cargo benchmark package is missing", target.id))?;
        let name = if kind == TargetKind::Bench {
            target.bench.as_deref()
        } else {
            target.example.as_deref()
        }
        .ok_or_else(|| format!("{}: Cargo workload name is missing", target.id))?;
        let (package, cargo_target) = workspace
            .resolve(package_name, name, kind)
            .map_err(|error| format!("{}: {error}", target.id))?;
        let root = fs::canonicalize(root).map_err(|error| {
            format!(
                "{}: resolve Cargo workspace {}: {error}",
                target.id,
                root.display()
            )
        })?;
        // Cargo reports paths as reached, so a root behind a symlink, like
        // macOS's /var in front of /private/var, only matches once both
        // sides are resolved.
        let manifest = fs::canonicalize(&package.manifest_path).map_err(|error| {
            format!(
                "{}: resolve Cargo manifest {}: {error}",
                target.id, package.manifest_path
            )
        })?;
        let relative = manifest.strip_prefix(&root).map_err(|error| {
            format!(
                "{}: Cargo manifest {} is outside workspace {}: {error}",
                target.id,
                manifest.display(),
                root.display()
            )
        })?;
        target.project = Some(
            relative
                .to_str()
                .ok_or_else(|| {
                    format!(
                        "{}: Cargo manifest path is not Unicode: {}",
                        target.id,
                        manifest.display()
                    )
                })?
                .to_owned(),
        );
        let mut features = BTreeSet::new();
        for feature in &cargo_target.required_features {
            if !features.insert(feature) {
                return Err(format!(
                    "{}: Cargo target {name} repeats required feature {feature} in {manifest}",
                    target.id,
                    manifest = manifest.display()
                ));
            }
            if !package.features.contains_key(feature) {
                return Err(format!(
                    "{}: Cargo target {name} requires unknown feature {feature} in {manifest}",
                    target.id,
                    manifest = manifest.display()
                ));
            }
        }
        target.features = cargo_target.required_features.clone();
    }
    Ok(())
}

fn cargo_kind(runner: Runner) -> Option<TargetKind> {
    match runner {
        Runner::CargoCriterion
        | Runner::CargoInstructions
        | Runner::CargoCallgrind
        | Runner::CargoCounter => Some(TargetKind::Bench),
        Runner::CargoExample => Some(TargetKind::Example),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/registry/cargo.rs"]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use cargo_metadata::{Package, Target, TargetKind};

use acacia_dev_support::workspace_metadata;

#[path = "cargo_inventory/error.rs"]
mod error;
pub use error::{CargoInventoryError, ItemMacroRuleError, ManifestTargetSettingError, SourceModelError};

#[path = "cargo_inventory/feature_gate.rs"]
mod feature_gate;
pub use feature_gate::{FeaturePredicate, GatedModule, MacroLibraries, ModuleTest, first_test, possibly_contains_test};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum InventoryKind {
    Library,
    Binary,
    IntegrationTest,
    CustomHarness,
    Example,
    Bench,
    CustomBuild,
    Unsupported(String),
}

#[derive(Clone, Debug)]
pub struct InventoryTarget {
    pub name: String,
    pub target_kind: String,
    pub kind: InventoryKind,
    pub required_features: BTreeSet<String>,
    pub source_feature_gate: Option<FeaturePredicate>,
    /// The top-level modules its crate root declares, by name, with the
    /// feature predicate of their outer `cfg`s; a module whose `cfg`s cannot
    /// be projected is absent.
    pub modules: BTreeMap<String, Option<FeaturePredicate>>,
    /// The feature-gated top-level modules of a libtest integration test,
    /// with their tests, by module name; empty for every other kind.
    pub module_feature_gates: BTreeMap<String, GatedModule>,
    /// The tests of a libtest integration test outside its feature-gated
    /// top-level modules; empty for every other kind.
    pub ungated_tests: Vec<ModuleTest>,
    pub tested_by_default: bool,
    pub benched_by_default: bool,
    pub uses_libtest_harness: bool,
    pub doctest: bool,
}

impl InventoryTarget {
    pub fn feature_configuration_matches(&self, enabled: &BTreeSet<String>) -> bool {
        self.required_features.is_subset(enabled)
            && self
                .source_feature_gate
                .as_ref()
                .is_none_or(|predicate| predicate.matches(enabled))
    }
}

#[derive(Clone, Debug)]
pub struct InventoryPackage {
    pub features: BTreeMap<String, Vec<String>>,
    pub dependency_features: BTreeMap<String, bool>,
    pub dependency_available_features: BTreeMap<String, BTreeSet<String>>,
    pub targets: Vec<InventoryTarget>,
}

#[derive(Clone, Debug, Default)]
pub struct CargoInventory {
    pub packages: BTreeMap<String, InventoryPackage>,
}

static WORKSPACE_INVENTORY: Mutex<BTreeMap<PathBuf, CargoInventory>> = Mutex::new(BTreeMap::new());

impl CargoInventory {
    pub fn workspace(root: &Path) -> Result<Self, CargoInventoryError> {
        if let Some(inventory) = WORKSPACE_INVENTORY
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(root)
            .cloned()
        {
            return Ok(inventory);
        }
        let inventory = Self::load_workspace(root)?;
        WORKSPACE_INVENTORY
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(root.to_path_buf(), inventory.clone());
        Ok(inventory)
    }

    fn load_workspace(root: &Path) -> Result<Self, CargoInventoryError> {
        let metadata = workspace_metadata(root)?;
        let workspace_packages = metadata
            .packages
            .iter()
            .filter(|package| metadata.workspace_members.contains(&package.id))
            .collect::<Vec<_>>();
        let workspace_features = workspace_packages
            .iter()
            .map(|package| {
                (
                    package.name.to_string(),
                    WorkspacePackageFeatures {
                        root: package
                            .manifest_path
                            .parent()
                            .expect("Cargo package manifest has a parent")
                            .as_std_path()
                            .to_path_buf(),
                        features: package.features.keys().cloned().collect(),
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        let libraries = MacroLibraries::from_metadata(&metadata);
        let mut inventory = Self::default();
        for package in workspace_packages {
            inventory.insert_package(package, &workspace_features, &libraries)?;
        }
        Ok(inventory)
    }

    #[cfg(test)]
    pub fn workspace_source_cfg_roots(
        root: &Path,
    ) -> Result<Vec<(String, String, Option<FeaturePredicate>)>, CargoInventoryError> {
        let metadata = workspace_metadata(root)?;
        let mut roots = Vec::new();
        for package in metadata
            .packages
            .iter()
            .filter(|package| metadata.workspace_members.contains(&package.id))
        {
            let features = package.features.keys().cloned().collect::<BTreeSet<_>>();
            for target in &package.targets {
                let parsed = FeaturePredicate::load(target.src_path.as_std_path(), &features)?;
                if parsed.has_crate_cfg {
                    roots.push((package.name.to_string(), target.name.clone(), parsed.predicate));
                }
            }
        }
        roots.sort();
        Ok(roots)
    }

    /// The workspace's member packages, as Cargo metadata describes them.
    #[cfg(test)]
    pub fn workspace_members(root: &Path) -> Result<Vec<Package>, CargoInventoryError> {
        let metadata = workspace_metadata(root)?;
        let members = metadata.workspace_members;
        Ok(metadata
            .packages
            .into_iter()
            .filter(|package| members.contains(&package.id))
            .collect())
    }

    fn insert_package(
        &mut self,
        package: &Package,
        workspace_features: &BTreeMap<String, WorkspacePackageFeatures>,
        libraries: &MacroLibraries,
    ) -> Result<(), CargoInventoryError> {
        let settings = ManifestTargetSettings::load(package)?;
        let package_features = package.features.keys().cloned().collect::<BTreeSet<_>>();
        let targets = package
            .targets
            .iter()
            .map(|target| inventory_target(target, &settings, &package_features, libraries))
            .collect::<Result<Vec<_>, _>>()?;
        for custom in &settings.custom_test_harnesses {
            if !targets
                .iter()
                .any(|target| target.name == *custom && target.kind == InventoryKind::CustomHarness)
            {
                return Err(CargoInventoryError::MissingCustomTestHarness {
                    package: package.name.to_string(),
                    harness: custom.clone(),
                });
            }
        }
        if self
            .packages
            .insert(
                package.name.to_string(),
                InventoryPackage {
                    features: package.features.clone(),
                    dependency_features: dependency_features(package),
                    dependency_available_features: dependency_available_features(package, workspace_features),
                    targets,
                },
            )
            .is_some()
        {
            return Err(CargoInventoryError::DuplicateWorkspacePackage {
                package: package.name.to_string(),
            });
        }
        Ok(())
    }
}

struct WorkspacePackageFeatures {
    root: PathBuf,
    features: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum ManifestTargetKind {
    Binary,
    IntegrationTest,
    Example,
    Bench,
}

#[derive(Debug, Default)]
struct ManifestTargetSettings {
    library_bench: Option<bool>,
    library_harness: Option<bool>,
    bench_overrides: BTreeMap<(ManifestTargetKind, String), bool>,
    harness_overrides: BTreeMap<(ManifestTargetKind, String), bool>,
    custom_test_harnesses: BTreeSet<String>,
}

impl ManifestTargetSettings {
    fn load(package: &Package) -> Result<Self, CargoInventoryError> {
        let path = package.manifest_path.as_std_path();
        let text = std::fs::read_to_string(path).map_err(|source| CargoInventoryError::ReadManifest {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(path, &text)
    }

    fn parse(path: &Path, text: &str) -> Result<Self, CargoInventoryError> {
        let manifest = toml::from_str::<toml::Value>(text).map_err(|source| CargoInventoryError::ParseManifest {
            path: path.to_path_buf(),
            source,
        })?;
        let mut settings = Self::default();
        if let Some(library) = manifest.get("lib") {
            let library = library
                .as_table()
                .ok_or_else(|| invalid_manifest(path, ManifestTargetSettingError::LibNotTable))?;
            settings.library_bench = optional_bool(library, "bench", "[lib]", path)?;
            settings.library_harness = optional_bool(library, "harness", "[lib]", path)?;
        }
        for (section, target, kind) in [
            ("bin", "[[bin]]", ManifestTargetKind::Binary),
            ("test", "[[test]]", ManifestTargetKind::IntegrationTest),
            ("example", "[[example]]", ManifestTargetKind::Example),
            ("bench", "[[bench]]", ManifestTargetKind::Bench),
        ] {
            settings.collect_array(&manifest, section, target, kind, path)?;
        }
        Ok(settings)
    }

    fn collect_array(
        &mut self,
        manifest: &toml::Value,
        section: &'static str,
        target: &'static str,
        kind: ManifestTargetKind,
        path: &Path,
    ) -> Result<(), CargoInventoryError> {
        let Some(value) = manifest.get(section) else {
            return Ok(());
        };
        let targets = value
            .as_array()
            .ok_or_else(|| invalid_manifest(path, ManifestTargetSettingError::SectionNotArray { section }))?;
        for entry in targets {
            let table = entry
                .as_table()
                .ok_or_else(|| invalid_manifest(path, ManifestTargetSettingError::SectionEntryNotTable { section }))?;
            let bench = optional_bool(table, "bench", target, path)?;
            let harness = optional_bool(table, "harness", target, path)?;
            if bench.is_none() && harness.is_none() {
                continue;
            }
            let name = table
                .get("name")
                .and_then(toml::Value::as_str)
                .filter(|name| !name.is_empty())
                .ok_or_else(|| invalid_manifest(path, ManifestTargetSettingError::MissingTargetName { section }))?;
            if let Some(bench) = bench {
                let key = (kind, name.to_owned());
                if self.bench_overrides.insert(key, bench).is_some() {
                    return Err(invalid_manifest(
                        path,
                        ManifestTargetSettingError::DuplicateBenchSetting {
                            section,
                            name: name.to_owned(),
                        },
                    ));
                }
            }
            if let Some(harness) = harness {
                let key = (kind, name.to_owned());
                if self.harness_overrides.insert(key, harness).is_some() {
                    return Err(invalid_manifest(
                        path,
                        ManifestTargetSettingError::DuplicateHarnessSetting {
                            section,
                            name: name.to_owned(),
                        },
                    ));
                }
            }
            if section == "test" && harness == Some(false) {
                self.custom_test_harnesses.insert(name.to_owned());
            }
        }
        Ok(())
    }

    fn benched_by_default(&self, kind: &InventoryKind, name: &str) -> bool {
        let (key, default) = match kind {
            InventoryKind::Library => return self.library_bench.unwrap_or(true),
            InventoryKind::Binary => (Some(ManifestTargetKind::Binary), true),
            InventoryKind::IntegrationTest | InventoryKind::CustomHarness => {
                (Some(ManifestTargetKind::IntegrationTest), false)
            }
            InventoryKind::Example => (Some(ManifestTargetKind::Example), false),
            InventoryKind::Bench => (Some(ManifestTargetKind::Bench), true),
            InventoryKind::CustomBuild | InventoryKind::Unsupported(_) => (None, false),
        };
        key.and_then(|kind| self.bench_overrides.get(&(kind, name.to_owned())).copied())
            .unwrap_or(default)
    }

    fn uses_libtest_harness(&self, kind: &InventoryKind, name: &str) -> bool {
        let key = match kind {
            InventoryKind::Library => return self.library_harness.unwrap_or(true),
            InventoryKind::Binary => ManifestTargetKind::Binary,
            InventoryKind::IntegrationTest | InventoryKind::CustomHarness => ManifestTargetKind::IntegrationTest,
            InventoryKind::Example => ManifestTargetKind::Example,
            InventoryKind::Bench => ManifestTargetKind::Bench,
            InventoryKind::CustomBuild | InventoryKind::Unsupported(_) => return false,
        };
        self.harness_overrides
            .get(&(key, name.to_owned()))
            .copied()
            .unwrap_or(true)
    }
}

fn invalid_manifest(path: &Path, source: ManifestTargetSettingError) -> CargoInventoryError {
    CargoInventoryError::InvalidManifest {
        path: path.to_path_buf(),
        source,
    }
}

fn optional_bool(
    table: &toml::value::Table,
    key: &'static str,
    target: &'static str,
    path: &Path,
) -> Result<Option<bool>, CargoInventoryError> {
    table
        .get(key)
        .map(|value| {
            value
                .as_bool()
                .ok_or_else(|| invalid_manifest(path, ManifestTargetSettingError::NonBooleanSetting { target, key }))
        })
        .transpose()
}

fn dependency_features(package: &Package) -> BTreeMap<String, bool> {
    let mut dependencies = BTreeMap::new();
    for dependency in &package.dependencies {
        let name = dependency
            .rename
            .as_deref()
            .unwrap_or(dependency.name.as_str())
            .to_owned();
        dependencies
            .entry(name)
            .and_modify(|optional| *optional |= dependency.optional)
            .or_insert(dependency.optional);
    }
    dependencies
}

fn dependency_available_features(
    package: &Package,
    workspace_features: &BTreeMap<String, WorkspacePackageFeatures>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut dependencies = BTreeMap::new();
    let mut unresolved = BTreeSet::new();
    for dependency in &package.dependencies {
        let alias = dependency
            .rename
            .as_deref()
            .unwrap_or(dependency.name.as_str())
            .to_owned();
        if unresolved.contains(&alias) {
            continue;
        }
        let workspace_package = workspace_features
            .get(dependency.name.as_str())
            .filter(|workspace_package| {
                dependency.path.as_ref().map(|path| path.as_std_path()) == Some(workspace_package.root.as_path())
            });
        let Some(workspace_package) = workspace_package else {
            dependencies.remove(&alias);
            unresolved.insert(alias);
            continue;
        };
        dependencies
            .entry(alias)
            .and_modify(|features: &mut BTreeSet<String>| {
                features.retain(|feature| workspace_package.features.contains(feature));
            })
            .or_insert_with(|| workspace_package.features.clone());
    }
    dependencies
}

fn inventory_target(
    target: &Target,
    settings: &ManifestTargetSettings,
    package_features: &BTreeSet<String>,
    libraries: &MacroLibraries,
) -> Result<InventoryTarget, CargoInventoryError> {
    let mut target_kinds = target.kind.iter().map(ToString::to_string).collect::<Vec<_>>();
    target_kinds.sort();
    target_kinds.dedup();
    let target_kind = target_kinds.join("+");
    let kind = if target.is_test() {
        if settings.custom_test_harnesses.contains(&target.name) {
            InventoryKind::CustomHarness
        } else {
            InventoryKind::IntegrationTest
        }
    } else if target.is_bin() {
        InventoryKind::Binary
    } else if target.is_example() {
        InventoryKind::Example
    } else if target.is_bench() {
        InventoryKind::Bench
    } else if target.is_custom_build() {
        InventoryKind::CustomBuild
    } else if target.kind.iter().any(is_library_kind) {
        InventoryKind::Library
    } else {
        InventoryKind::Unsupported(target_kind.clone())
    };
    let benched_by_default = settings.benched_by_default(&kind, &target.name);
    let uses_libtest_harness = settings.uses_libtest_harness(&kind, &target.name);
    let source_gate = FeaturePredicate::load(target.src_path.as_std_path(), package_features)?;
    let (module_feature_gates, ungated_tests) = if kind == InventoryKind::IntegrationTest {
        FeaturePredicate::load_module_gates(target.src_path.as_std_path(), package_features, libraries)?
    } else {
        (BTreeMap::new(), Vec::new())
    };
    Ok(InventoryTarget {
        name: target.name.clone(),
        target_kind,
        kind,
        required_features: target.required_features.iter().cloned().collect(),
        source_feature_gate: source_gate.predicate,
        modules: source_gate.modules,
        module_feature_gates,
        ungated_tests,
        tested_by_default: target.test,
        benched_by_default,
        uses_libtest_harness,
        doctest: target.doctest,
    })
}

pub(crate) fn is_library_kind(kind: &TargetKind) -> bool {
    matches!(
        kind,
        TargetKind::Lib
            | TargetKind::RLib
            | TargetKind::DyLib
            | TargetKind::CDyLib
            | TargetKind::StaticLib
            | TargetKind::ProcMacro
    )
}

#[cfg(test)]
#[path = "tests/cargo_inventory/mod.rs"]
mod tests;

#[cfg(test)]
pub use feature_gate::attribute_gate;

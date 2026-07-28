use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use cargo_metadata::{Metadata, MetadataCommand, Package, Target, TargetKind};

use crate::verify::process::{run_captured_command, VERIFIER_HELPER_TIMEOUT};

#[path = "model/feature_gate.rs"]
mod feature_gate;
pub(crate) use feature_gate::FeaturePredicate;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum InventoryKind {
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
pub(crate) struct InventoryTarget {
    pub(crate) name: String,
    pub(crate) target_kind: String,
    pub(crate) kind: InventoryKind,
    pub(crate) required_features: BTreeSet<String>,
    pub(crate) source_feature_gate: Option<FeaturePredicate>,
    pub(crate) tested_by_default: bool,
    pub(crate) benched_by_default: bool,
    pub(crate) uses_libtest_harness: bool,
    pub(crate) doctest: bool,
}

impl InventoryTarget {
    pub(crate) fn feature_configuration_matches(&self, enabled: &BTreeSet<String>) -> bool {
        self.required_features.is_subset(enabled)
            && self
                .source_feature_gate
                .as_ref()
                .is_none_or(|predicate| predicate.matches(enabled))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct InventoryPackage {
    pub(crate) features: BTreeMap<String, Vec<String>>,
    pub(crate) dependency_features: BTreeMap<String, bool>,
    pub(crate) dependency_available_features: BTreeMap<String, BTreeSet<String>>,
    pub(crate) targets: Vec<InventoryTarget>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CargoInventory {
    pub(crate) packages: BTreeMap<String, InventoryPackage>,
}

impl CargoInventory {
    pub(crate) fn workspace(root: &Path) -> Result<Self, String> {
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
        let mut inventory = Self::default();
        for package in workspace_packages {
            inventory.insert_package(package, &workspace_features)?;
        }
        Ok(inventory)
    }

    #[cfg(test)]
    pub(crate) fn workspace_source_cfg_roots(
        root: &Path,
    ) -> Result<Vec<(String, String, Option<FeaturePredicate>)>, String> {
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
                    roots.push((
                        package.name.to_string(),
                        target.name.clone(),
                        parsed.predicate,
                    ));
                }
            }
        }
        roots.sort();
        Ok(roots)
    }

    fn insert_package(
        &mut self,
        package: &Package,
        workspace_features: &BTreeMap<String, WorkspacePackageFeatures>,
    ) -> Result<(), String> {
        let settings = ManifestTargetSettings::load(package)?;
        let package_features = package.features.keys().cloned().collect::<BTreeSet<_>>();
        let targets = package
            .targets
            .iter()
            .map(|target| inventory_target(target, &settings, &package_features))
            .collect::<Result<Vec<_>, _>>()?;
        for custom in &settings.custom_test_harnesses {
            if !targets
                .iter()
                .any(|target| target.name == *custom && target.kind == InventoryKind::CustomHarness)
            {
                return Err(format!(
                    "{} declares custom test harness `{custom}` but Cargo metadata omits it",
                    package.name
                ));
            }
        }
        if self
            .packages
            .insert(
                package.name.to_string(),
                InventoryPackage {
                    features: package.features.clone(),
                    dependency_features: dependency_features(package),
                    dependency_available_features: dependency_available_features(
                        package,
                        workspace_features,
                    ),
                    targets,
                },
            )
            .is_some()
        {
            return Err(format!(
                "Cargo metadata contains duplicate workspace package `{}`",
                package.name
            ));
        }
        Ok(())
    }
}

fn workspace_metadata(root: &Path) -> Result<Metadata, String> {
    let mut metadata_command = MetadataCommand::new();
    metadata_command.manifest_path(root.join("Cargo.toml"));
    metadata_command.no_deps();
    let mut command = metadata_command.cargo_command();
    let output = run_captured_command(&mut command, None, VERIFIER_HELPER_TIMEOUT)
        .map_err(|error| format!("read Cargo workspace metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "read Cargo workspace metadata: cargo metadata failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = std::str::from_utf8(&output.stdout)
        .map_err(|error| format!("read Cargo workspace metadata as UTF-8: {error}"))?;
    let json = stdout
        .lines()
        .find(|line| line.starts_with('{'))
        .ok_or_else(|| "read Cargo workspace metadata: output contained no JSON".to_owned())?;
    MetadataCommand::parse(json).map_err(|error| format!("read Cargo workspace metadata: {error}"))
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
    fn load(package: &Package) -> Result<Self, String> {
        let path = package.manifest_path.as_std_path();
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        Self::parse(path, &text)
    }

    fn parse(path: &Path, text: &str) -> Result<Self, String> {
        let manifest = text
            .parse::<toml::Value>()
            .map_err(|error| format!("parse {}: {error}", path.display()))?;
        let mut settings = Self::default();
        if let Some(library) = manifest.get("lib") {
            let library = library
                .as_table()
                .ok_or_else(|| format!("parse {}: `[lib]` must be a table", path.display()))?;
            settings.library_bench = optional_bool(library, "bench", "[lib]", path)?;
            settings.library_harness = optional_bool(library, "harness", "[lib]", path)?;
        }
        for (section, kind) in [
            ("bin", ManifestTargetKind::Binary),
            ("test", ManifestTargetKind::IntegrationTest),
            ("example", ManifestTargetKind::Example),
            ("bench", ManifestTargetKind::Bench),
        ] {
            settings.collect_array(&manifest, section, kind, path)?;
        }
        Ok(settings)
    }

    fn collect_array(
        &mut self,
        manifest: &toml::Value,
        section: &str,
        kind: ManifestTargetKind,
        path: &Path,
    ) -> Result<(), String> {
        let Some(value) = manifest.get(section) else {
            return Ok(());
        };
        let targets = value.as_array().ok_or_else(|| {
            format!(
                "parse {}: `[[{section}]]` must be an array of tables",
                path.display()
            )
        })?;
        for target in targets {
            let table = target.as_table().ok_or_else(|| {
                format!(
                    "parse {}: `[[{section}]]` entry must be a table",
                    path.display()
                )
            })?;
            let bench = optional_bool(table, "bench", &format!("[[{section}]]"), path)?;
            let harness = optional_bool(table, "harness", &format!("[[{section}]]"), path)?;
            if bench.is_none() && harness.is_none() {
                continue;
            }
            let name = table
                .get("name")
                .and_then(toml::Value::as_str)
                .filter(|name| !name.is_empty())
                .ok_or_else(|| {
                    format!(
                        "parse {}: `[[{section}]]` target settings require a nonempty name",
                        path.display()
                    )
                })?;
            if let Some(bench) = bench {
                let key = (kind, name.to_owned());
                if self.bench_overrides.insert(key, bench).is_some() {
                    return Err(format!(
                        "parse {}: duplicate `[[{section}]]` bench setting for `{name}`",
                        path.display()
                    ));
                }
            }
            if let Some(harness) = harness {
                let key = (kind, name.to_owned());
                if self.harness_overrides.insert(key, harness).is_some() {
                    return Err(format!(
                        "parse {}: duplicate `[[{section}]]` harness setting for `{name}`",
                        path.display()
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
            InventoryKind::IntegrationTest | InventoryKind::CustomHarness => {
                ManifestTargetKind::IntegrationTest
            }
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

fn optional_bool(
    table: &toml::value::Table,
    key: &str,
    target: &str,
    path: &Path,
) -> Result<Option<bool>, String> {
    table
        .get(key)
        .map(|value| {
            value.as_bool().ok_or_else(|| {
                format!(
                    "parse {}: `{target}.{key}` must be a boolean",
                    path.display()
                )
            })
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
        let workspace_package =
            workspace_features
                .get(dependency.name.as_str())
                .filter(|workspace_package| {
                    dependency.path.as_ref().map(|path| path.as_std_path())
                        == Some(workspace_package.root.as_path())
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
) -> Result<InventoryTarget, String> {
    let mut target_kinds = target
        .kind
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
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
    Ok(InventoryTarget {
        name: target.name.clone(),
        target_kind,
        kind,
        required_features: target.required_features.iter().cloned().collect(),
        source_feature_gate: source_gate.predicate,
        tested_by_default: target.test,
        benched_by_default,
        uses_libtest_harness,
        doctest: target.doctest,
    })
}

fn is_library_kind(kind: &TargetKind) -> bool {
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
mod tests {
    use super::*;

    #[test]
    fn manifest_bench_settings_apply_exact_defaults_and_overrides() {
        let settings = ManifestTargetSettings::parse(
            Path::new("fixture/Cargo.toml"),
            r#"
[lib]
bench = false
harness = false

[[bin]]
name = "disabled-bin"
bench = false
harness = false

[[example]]
name = "enabled-example"
bench = true
harness = false

[[test]]
name = "enabled-test"
bench = true
harness = false

[[bench]]
name = "disabled-bench"
bench = false
harness = false
"#,
        )
        .unwrap();

        for (kind, name, expected) in [
            (InventoryKind::Library, "fixture", false),
            (InventoryKind::Binary, "disabled-bin", false),
            (InventoryKind::Binary, "default-bin", true),
            (InventoryKind::IntegrationTest, "enabled-test", true),
            (InventoryKind::IntegrationTest, "default-test", false),
            (InventoryKind::CustomHarness, "enabled-test", true),
            (InventoryKind::Example, "enabled-example", true),
            (InventoryKind::Example, "default-example", false),
            (InventoryKind::Bench, "disabled-bench", false),
            (InventoryKind::Bench, "default-bench", true),
            (InventoryKind::CustomBuild, "build-script-build", false),
            (
                InventoryKind::Unsupported("future".to_owned()),
                "future",
                false,
            ),
        ] {
            assert_eq!(
                settings.benched_by_default(&kind, name),
                expected,
                "{kind:?}/{name}"
            );
        }
        assert_eq!(
            settings.custom_test_harnesses,
            BTreeSet::from(["enabled-test".to_owned()])
        );
        for (kind, name, expected) in [
            (InventoryKind::Library, "fixture", false),
            (InventoryKind::Binary, "disabled-bin", false),
            (InventoryKind::Binary, "default-bin", true),
            (InventoryKind::IntegrationTest, "enabled-test", false),
            (InventoryKind::IntegrationTest, "default-test", true),
            (InventoryKind::CustomHarness, "enabled-test", false),
            (InventoryKind::Example, "enabled-example", false),
            (InventoryKind::Example, "default-example", true),
            (InventoryKind::Bench, "disabled-bench", false),
            (InventoryKind::Bench, "default-bench", true),
            (InventoryKind::CustomBuild, "build-script-build", false),
            (
                InventoryKind::Unsupported("future".to_owned()),
                "future",
                false,
            ),
        ] {
            assert_eq!(
                settings.uses_libtest_harness(&kind, name),
                expected,
                "{kind:?}/{name}"
            );
        }
    }

    #[test]
    fn malformed_and_duplicate_manifest_target_settings_fail_closed() {
        let invalid = ManifestTargetSettings::parse(
            Path::new("invalid/Cargo.toml"),
            "[lib]\nbench = \"yes\"\n",
        )
        .unwrap_err();
        assert!(invalid.contains("must be a boolean"), "{invalid}");

        let invalid_harness = ManifestTargetSettings::parse(
            Path::new("invalid-harness/Cargo.toml"),
            "[[bench]]\nname = \"benchmark\"\nharness = \"yes\"\n",
        )
        .unwrap_err();
        assert!(
            invalid_harness.contains("must be a boolean"),
            "{invalid_harness}"
        );

        let duplicate = ManifestTargetSettings::parse(
            Path::new("duplicate/Cargo.toml"),
            r#"
[[bin]]
name = "duplicate"
bench = true

[[bin]]
name = "duplicate"
bench = false
"#,
        )
        .unwrap_err();
        assert!(duplicate.contains("duplicate `[[bin]]`"), "{duplicate}");

        let duplicate_harness = ManifestTargetSettings::parse(
            Path::new("duplicate-harness/Cargo.toml"),
            r#"
[[bench]]
name = "duplicate"
harness = true

[[bench]]
name = "duplicate"
harness = false
"#,
        )
        .unwrap_err();
        assert!(
            duplicate_harness.contains("duplicate `[[bench]]` harness"),
            "{duplicate_harness}"
        );
    }
}

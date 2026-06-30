use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use toml_edit::{Array, DocumentMut, Item, Value as TomlEditValue};

use crate::{
    catalog, catalog_hash, editor_build_profile_root, editor_cargo_features_for_packages,
    generated_cargo_features_for_context, generated_default_cargo_features_for_context,
    list_editor_build_profiles, managed_engine_package_define, managed_engine_package_defines,
    package_spec, resolve_custom_editor_build_packages, resolve_editor_build_profile,
    CargoFeatureContext, EditorPackageBuildManifest, EnginePackageSpec, ResolvedEnginePackages,
};

#[derive(Debug)]
pub struct EnginePackageContextReport {
    pub name: &'static str,
    pub manifest: PathBuf,
    pub mismatches: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct EnginePackageFeatureContext {
    pub name: &'static str,
    pub context: CargoFeatureContext,
    manifest: &'static str,
}

#[derive(Debug)]
pub struct EnginePackageSyncReport {
    pub name: &'static str,
    pub manifest: PathBuf,
    pub mismatches: Vec<String>,
    pub updated: bool,
}

pub const ENGINE_PACKAGE_FEATURE_CONTEXTS: &[EnginePackageFeatureContext] = &[
    EnginePackageFeatureContext {
        name: "runtime",
        context: CargoFeatureContext::Runtime,
        manifest: "crates/acacia-runtime/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "import",
        context: CargoFeatureContext::Import,
        manifest: "crates/acacia-import/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "scripting",
        context: CargoFeatureContext::Scripting,
        manifest: "crates/acacia-scripting/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "scripting-ffi",
        context: CargoFeatureContext::ScriptingFfi,
        manifest: "crates/acacia-scripting-ffi/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor",
        context: CargoFeatureContext::Editor,
        manifest: "crates/acacia-editor/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor-manifest",
        context: CargoFeatureContext::EditorManifest,
        manifest: "crates/acacia-editor-manifest/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor-runtime",
        context: CargoFeatureContext::EditorRuntime,
        manifest: "crates/acacia-editor-runtime/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor-shell",
        context: CargoFeatureContext::EditorShell,
        manifest: "crates/acacia-editor-shell/Cargo.toml",
    },
];

pub fn engine_package_contract_report(
    root: &Path,
) -> Result<Vec<EnginePackageContextReport>, String> {
    let mut reports = engine_package_sync_reports(root, false)?
        .into_iter()
        .map(|report| {
            Ok(EnginePackageContextReport {
                name: report.name,
                manifest: report.manifest,
                mismatches: report.mismatches,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    reports.push(editor_build_profile_contract_report(root)?);
    reports.push(managed_define_contract_report(root)?);
    reports.push(cargo_dependency_entry_contract_report(root)?);
    reports.push(engine_dependency_model_contract_report(root)?);
    Ok(reports)
}

#[derive(Debug)]
struct CargoDependencyInfo {
    optional: bool,
    path: Option<PathBuf>,
}

#[derive(Debug)]
struct CargoManifestInfo {
    features: BTreeMap<String, Vec<String>>,
    dependencies: BTreeMap<String, CargoDependencyInfo>,
}

fn cargo_dependency_entry_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let mut target_feature_cache = BTreeMap::<PathBuf, BTreeSet<String>>::new();

    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let manifest_path = root.join(context.manifest);
        let manifest = read_cargo_manifest_info(&manifest_path)?;
        for generated in generated_cargo_features_for_context(context.context) {
            for entry in &generated.entries {
                validate_generated_feature_entry(
                    &manifest_path,
                    &manifest,
                    &generated.name,
                    entry,
                    &mut target_feature_cache,
                    &mut mismatches,
                )?;
            }
        }
    }

    Ok(EnginePackageContextReport {
        name: "cargo-dependency-entries",
        manifest: root.join("crates"),
        mismatches,
    })
}

fn read_cargo_manifest_info(path: &Path) -> Result<CargoManifestInfo, String> {
    let text =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    Ok(CargoManifestInfo {
        features: read_cargo_features_from_text(path, &text)?,
        dependencies: read_cargo_dependencies(path, &manifest)?,
    })
}

fn read_cargo_manifest_info_optional_features(path: &Path) -> Result<CargoManifestInfo, String> {
    let text =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    let features = if manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .is_some()
    {
        read_cargo_features_from_text(path, &text)?
    } else {
        BTreeMap::new()
    };
    Ok(CargoManifestInfo {
        features,
        dependencies: read_cargo_dependencies(path, &manifest)?,
    })
}

fn read_cargo_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, String> {
    let mut dependencies = BTreeMap::new();
    let Some(table) = manifest.get("dependencies").and_then(toml::Value::as_table) else {
        return Ok(dependencies);
    };
    for (name, value) in table {
        let info = match value {
            toml::Value::String(_) => CargoDependencyInfo {
                optional: false,
                path: None,
            },
            toml::Value::Table(table) => CargoDependencyInfo {
                optional: table
                    .get("optional")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(false),
                path: table
                    .get("path")
                    .and_then(toml::Value::as_str)
                    .map(|value| {
                        path.parent()
                            .unwrap_or_else(|| Path::new(""))
                            .join(value)
                            .join("Cargo.toml")
                    }),
            },
            other => {
                return Err(format!(
                    "dependency {name} in {} has unsupported TOML value {other:?}",
                    path.display()
                ))
            }
        };
        dependencies.insert(name.clone(), info);
    }
    Ok(dependencies)
}

fn validate_generated_feature_entry(
    source_manifest: &Path,
    manifest: &CargoManifestInfo,
    feature: &str,
    entry: &str,
    target_feature_cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    if let Some(dep) = entry.strip_prefix("dep:") {
        match manifest.dependencies.get(dep) {
            Some(info) if info.optional => {}
            Some(_) => mismatches.push(format!(
                "{} feature {feature} uses {entry}, but dependency {dep} is not optional",
                source_manifest.display()
            )),
            None => mismatches.push(format!(
                "{} feature {feature} uses {entry}, but dependency {dep} is not declared",
                source_manifest.display()
            )),
        }
        return Ok(());
    }

    if let Some((dep, dep_feature)) = entry.split_once('/') {
        let (dep, weak) = dep
            .strip_suffix('?')
            .map_or((dep, false), |dep| (dep, true));
        match manifest.dependencies.get(dep) {
            Some(info) => {
                if weak && !info.optional {
                    mismatches.push(format!(
                        "{} feature {feature} weak-forwards {entry}, but dependency {dep} is not optional",
                        source_manifest.display()
                    ));
                }
                if dep == "acacia-editor" && !weak && feature != "editor-package-acacia-editor" {
                    mismatches.push(format!(
                        "{} feature {feature} strongly enables acacia-editor through {entry}; use acacia-editor?/feature so the editor package remains optional",
                        source_manifest.display()
                    ));
                }
                if let Some(target_manifest) = &info.path {
                    let target_features =
                        read_target_feature_names(target_manifest, target_feature_cache)?;
                    if !target_features.contains(dep_feature) {
                        mismatches.push(format!(
                            "{} feature {feature} forwards {entry}, but {} has no feature {dep_feature}",
                            source_manifest.display(),
                            target_manifest.display()
                        ));
                    }
                }
            }
            None => mismatches.push(format!(
                "{} feature {feature} forwards {entry}, but dependency {dep} is not declared",
                source_manifest.display()
            )),
        }
        return Ok(());
    }

    if !manifest.features.contains_key(entry) {
        mismatches.push(format!(
            "{} feature {feature} includes local feature {entry}, but it is not declared",
            source_manifest.display()
        ));
    }
    Ok(())
}

fn read_target_feature_names(
    target_manifest: &Path,
    cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
) -> Result<BTreeSet<String>, String> {
    let target_manifest = target_manifest
        .canonicalize()
        .unwrap_or_else(|_| target_manifest.to_path_buf());
    if let Some(features) = cache.get(&target_manifest) {
        return Ok(features.clone());
    }
    let text = std::fs::read_to_string(&target_manifest)
        .map_err(|err| format!("read {}: {err}", target_manifest.display()))?;
    let features = read_cargo_features_from_text(&target_manifest, &text)?
        .into_keys()
        .collect::<BTreeSet<_>>();
    cache.insert(target_manifest, features.clone());
    Ok(features)
}

fn engine_dependency_model_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let package_ids = catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<BTreeSet<_>>();

    validate_catalog_requires_in_generated_features(&mut mismatches);
    validate_source_crate_dependencies_match_catalog(root, &package_ids, &mut mismatches)?;

    Ok(EnginePackageContextReport {
        name: "engine-dependency-model",
        manifest: root.join("crates/acacia-engine-packages/catalog/packages.toml"),
        mismatches,
    })
}

fn validate_catalog_requires_in_generated_features(mismatches: &mut Vec<String>) {
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let generated = generated_cargo_features_for_context(context.context)
            .into_iter()
            .map(|feature| {
                (
                    feature.name.to_string(),
                    feature.entries.iter().cloned().collect::<BTreeSet<_>>(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        for spec in catalog() {
            for feature in package_features_for_context(spec, context.context) {
                let Some(entries) = generated.get(*feature) else {
                    continue;
                };
                for required in spec.requires {
                    let Some(required_spec) = package_spec(required) else {
                        continue;
                    };
                    for required_feature in
                        package_features_for_context(required_spec, context.context)
                    {
                        if !entries.contains(*required_feature) {
                            mismatches.push(format!(
                                "{} feature {feature} does not enable required package feature {required_feature}",
                                context.name
                            ));
                        }
                    }
                }
            }
        }
    }
}

fn validate_source_crate_dependencies_match_catalog(
    root: &Path,
    package_ids: &BTreeSet<&'static str>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    for spec in catalog() {
        let manifest_path = root.join("crates").join(spec.id).join("Cargo.toml");
        if !manifest_path.exists() {
            continue;
        }
        let manifest = read_cargo_manifest_info_optional_features(&manifest_path)?;
        let allowed = package_dependency_closure(spec.id);
        let mut source_edges = BTreeSet::<String>::new();
        for (dependency, info) in &manifest.dependencies {
            if package_ids.contains(dependency.as_str()) && !info.optional {
                source_edges.insert(dependency.clone());
            }
        }
        if spec.id != "acacia-editor" {
            collect_default_activated_engine_dependencies(
                &manifest,
                package_ids,
                &mut source_edges,
            );
        }
        for dependency in source_edges {
            if dependency == spec.id {
                continue;
            }
            if !allowed.contains(dependency.as_str()) {
                mismatches.push(format!(
                    "source crate {} depends on engine package {dependency}, but {dependency} is not in the catalog requires closure for {}",
                    spec.id, spec.id
                ));
            }
        }
    }
    Ok(())
}

fn collect_default_activated_engine_dependencies(
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    output: &mut BTreeSet<String>,
) {
    let mut seen = BTreeSet::new();
    collect_feature_activated_engine_dependencies(
        "default",
        manifest,
        package_ids,
        &mut seen,
        output,
    );
}

fn collect_feature_activated_engine_dependencies(
    feature: &str,
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    seen: &mut BTreeSet<String>,
    output: &mut BTreeSet<String>,
) {
    if !seen.insert(feature.to_string()) {
        return;
    }
    let Some(entries) = manifest.features.get(feature) else {
        return;
    };
    for entry in entries {
        if let Some(dependency) = entry.strip_prefix("dep:") {
            if package_ids.contains(dependency) {
                output.insert(dependency.to_string());
            }
            continue;
        }
        if let Some((dependency, _)) = entry.split_once('/') {
            let dependency = dependency.strip_suffix('?').unwrap_or(dependency);
            if package_ids.contains(dependency) {
                output.insert(dependency.to_string());
            }
            continue;
        }
        collect_feature_activated_engine_dependencies(entry, manifest, package_ids, seen, output);
    }
}

fn package_dependency_closure(package_id: &str) -> BTreeSet<&'static str> {
    let mut visited = BTreeSet::new();
    let mut stack = package_spec(package_id)
        .map(|spec| spec.requires.to_vec())
        .unwrap_or_default();
    while let Some(required) = stack.pop() {
        if !visited.insert(required) {
            continue;
        }
        if let Some(spec) = package_spec(required) {
            stack.extend(spec.requires.iter().copied());
        }
    }
    visited
}

fn package_features_for_context(
    spec: &EnginePackageSpec,
    context: CargoFeatureContext,
) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Runtime => spec.runtime_features,
        CargoFeatureContext::Import => spec.import_features,
        CargoFeatureContext::Scripting => spec.scripting_features,
        CargoFeatureContext::ScriptingFfi => spec.scripting_ffi_features,
        CargoFeatureContext::Editor => spec.editor_features,
        CargoFeatureContext::EditorManifest => spec.editor_manifest_features,
        CargoFeatureContext::EditorRuntime => spec.editor_runtime_features,
        CargoFeatureContext::EditorShell => spec.editor_shell_features,
    }
}

fn editor_build_profile_contract_report(root: &Path) -> Result<EnginePackageContextReport, String> {
    let profile_root = editor_build_profile_root(root);
    let mut mismatches = Vec::new();
    let profiles = list_editor_build_profiles(&profile_root).map_err(|err| err.to_string())?;
    for profile in profiles {
        let plan = resolve_editor_build_plan(&profile_root, &profile.id)?;
        let expected_features = editor_cargo_features_for_packages(&plan.packages);
        let shell_features = generated_cargo_features_for_context(CargoFeatureContext::EditorShell)
            .into_iter()
            .map(|feature| feature.name)
            .collect::<BTreeSet<_>>();
        for feature in &expected_features {
            if !shell_features.contains(feature) {
                mismatches.push(format!(
                    "profile {} selects undeclared editor-shell feature {feature}",
                    profile.id
                ));
            }
        }
        if plan.manifest.enabled.as_slice() != plan.packages.enabled() {
            mismatches.push(format!(
                "profile {} manifest enabled package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.requested.as_slice() != plan.packages.requested() {
            mismatches.push(format!(
                "profile {} manifest requested package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "profile {} manifest managed defines do not match enabled packages",
                profile.id
            ));
        }
        if plan.manifest.catalog_hash != catalog_hash() {
            mismatches.push(format!(
                "profile {} manifest catalog hash does not match current catalog",
                profile.id
            ));
        }
    }

    for selection in [
        "acacia-ui",
        "acacia-render2d,acacia-ui",
        "acacia-render3d,acacia-animation",
        "acacia-video",
    ] {
        let plan = resolve_editor_build_plan(&profile_root, selection)?;
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "custom selection {selection} managed defines do not match enabled packages"
            ));
        }
    }

    Ok(EnginePackageContextReport {
        name: "editor-build-profiles",
        manifest: profile_root,
        mismatches,
    })
}

fn managed_define_contract_report(root: &Path) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let full = resolve_editor_build_plan(&editor_build_profile_root(root), "full")?;
    let defines = full
        .manifest
        .managed_defines
        .split(';')
        .collect::<BTreeSet<_>>();
    if !defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED") {
        mismatches.push("managed defines must include ACACIA_ENGINE_PACKAGE_FILTERED".to_string());
    }
    for package in full.packages.enabled() {
        let define = managed_engine_package_define(package);
        if !defines.contains(define.as_str()) {
            mismatches.push(format!("full profile is missing managed define {define}"));
        }
    }

    for path in [
        "crates/acacia-dev/src/main.rs",
        "crates/acacia-launcher/src/lib.rs",
        "crates/acacia-editor-shell/src/app.rs",
        "dotnet/Acacia/Engine/Acacia.Engine.csproj",
        "dotnet/Acacia/Editor/Acacia.Editor.csproj",
    ] {
        let full_path = root.join(path);
        let text = std::fs::read_to_string(&full_path)
            .map_err(|err| format!("read {}: {err}", full_path.display()))?;
        if !text.contains("AcaciaEnginePackageDefines")
            && !text.contains("managed_defines")
            && !text.contains("managedDefines")
            && !text.contains("EditorPackageBuildManifest")
        {
            mismatches.push(format!(
                "{path} is not wired to editor package managed defines"
            ));
        }
    }

    Ok(EnginePackageContextReport {
        name: "managed-defines",
        manifest: root.join("crates/acacia-dev/src/main.rs"),
        mismatches,
    })
}

pub fn engine_package_sync_reports(
    root: &Path,
    write: bool,
) -> Result<Vec<EnginePackageSyncReport>, String> {
    ENGINE_PACKAGE_FEATURE_CONTEXTS
        .iter()
        .map(|context| engine_package_sync_report(root, *context, write))
        .collect()
}

fn engine_package_sync_report(
    root: &Path,
    context: EnginePackageFeatureContext,
    write: bool,
) -> Result<EnginePackageSyncReport, String> {
    let manifest = root.join(context.manifest);
    let mut text = std::fs::read_to_string(&manifest)
        .map_err(|err| format!("read {}: {err}", manifest.display()))?;
    let mut updated = false;
    if write {
        updated = write_generated_cargo_features(&manifest, &text, context.context)?;
        if updated {
            text = std::fs::read_to_string(&manifest)
                .map_err(|err| format!("read {}: {err}", manifest.display()))?;
        }
    }

    let features = read_cargo_features_from_text(&manifest, &text)?;
    let mut mismatches = Vec::new();
    if let Some(expected_default) = generated_default_cargo_features_for_context(context.context) {
        match features.get("default") {
            Some(actual_default) => compare_feature_entries(
                "default",
                actual_default,
                &expected_default,
                &mut mismatches,
            ),
            None => mismatches.push("missing generated default feature".to_string()),
        }
    }
    for generated in generated_cargo_features_for_context(context.context) {
        match features.get(&generated.name) {
            Some(actual) => compare_feature_entries(
                &generated.name,
                actual,
                &generated.entries,
                &mut mismatches,
            ),
            None => mismatches.push(format!("missing generated feature {}", generated.name)),
        }
    }

    Ok(EnginePackageSyncReport {
        name: context.name,
        manifest,
        mismatches,
        updated,
    })
}

fn read_cargo_features_from_text(
    path: &Path,
    text: &str,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    let features = manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("{} has no [features] table", path.display()))?;
    let mut parsed = BTreeMap::new();
    for (name, entries) in features {
        let entries = entries
            .as_array()
            .ok_or_else(|| format!("feature {name} in {} is not an array", path.display()))?
            .iter()
            .map(|entry| {
                entry.as_str().map(str::to_string).ok_or_else(|| {
                    format!(
                        "feature {name} in {} has a non-string entry",
                        path.display()
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        parsed.insert(name.clone(), entries);
    }
    Ok(parsed)
}

fn compare_feature_entries(
    feature: &str,
    actual: &[String],
    expected: &[String],
    mismatches: &mut Vec<String>,
) {
    let duplicates = duplicate_entries(actual);
    if !duplicates.is_empty() {
        mismatches.push(format!(
            "feature {feature} has duplicate entries: {}",
            duplicates.join(", ")
        ));
    }
    if actual == expected {
        return;
    }

    let actual_set = actual.iter().collect::<BTreeSet<_>>();
    let expected_set = expected.iter().collect::<BTreeSet<_>>();
    let missing = expected
        .iter()
        .filter(|entry| !actual_set.contains(entry))
        .cloned()
        .collect::<Vec<_>>();
    let extra = actual
        .iter()
        .filter(|entry| !expected_set.contains(entry))
        .cloned()
        .collect::<Vec<_>>();

    if missing.is_empty() && extra.is_empty() {
        mismatches.push(format!(
            "feature {feature} entries differ; expected [{}], got [{}]",
            expected.join(", "),
            actual.join(", ")
        ));
    } else {
        if !missing.is_empty() {
            mismatches.push(format!(
                "feature {feature} is missing entries: {}",
                missing.join(", ")
            ));
        }
        if !extra.is_empty() {
            mismatches.push(format!(
                "feature {feature} has unmanaged entries: {}",
                extra.join(", ")
            ));
        }
    }
}

fn duplicate_entries(entries: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for entry in entries {
        if !seen.insert(entry.as_str()) {
            duplicates.insert(entry.clone());
        }
    }
    duplicates.into_iter().collect()
}

fn write_generated_cargo_features(
    manifest: &Path,
    text: &str,
    context: CargoFeatureContext,
) -> Result<bool, String> {
    let mut document = text
        .parse::<DocumentMut>()
        .map_err(|err| format!("parse {}: {err}", manifest.display()))?;
    if !document["features"].is_table() {
        document["features"] = Item::Table(Default::default());
    }
    let features = document["features"]
        .as_table_mut()
        .ok_or_else(|| format!("{} [features] is not a table", manifest.display()))?;
    if let Some(default_features) = generated_default_cargo_features_for_context(context) {
        features.insert("default", cargo_feature_array(&default_features));
    }
    for generated in generated_cargo_features_for_context(context) {
        features.insert(&generated.name, cargo_feature_array(&generated.entries));
    }

    let updated = document.to_string();
    if updated != text {
        std::fs::write(manifest, updated)
            .map_err(|err| format!("write {}: {err}", manifest.display()))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn cargo_feature_array(entries: &[String]) -> Item {
    let mut array = Array::new();
    if entries.len() <= 1 {
        for entry in entries {
            array.push(entry.as_str());
        }
        return Item::Value(array.into());
    }

    array.set_trailing_comma(true);
    array.set_trailing("\n");
    for entry in entries {
        let mut value = TomlEditValue::from(entry.as_str());
        value.decor_mut().set_prefix("\n    ");
        array.push_formatted(value);
    }
    Item::Value(array.into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorBuildPlan {
    pub source: String,
    pub mode: String,
    pub profile_name: Option<String>,
    pub packages: ResolvedEnginePackages,
    pub manifest: EditorPackageBuildManifest,
}

pub fn resolve_editor_build_plan(
    profile_root: &Path,
    selection: &str,
) -> Result<EditorBuildPlan, String> {
    let selection = selection.trim();
    if selection.is_empty() {
        return Err("editor build package selection must not be empty".to_string());
    }

    let (source, mode, profile_name, packages) =
        if selection.contains(',') || package_spec(selection).is_some() {
            let requested = selection
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>();
            if requested.is_empty() {
                return Err(
                    "custom editor package selection must name at least one package".to_string(),
                );
            }
            let packages =
                resolve_custom_editor_build_packages(requested).map_err(|err| err.to_string())?;
            ("custom".to_string(), "custom".to_string(), None, packages)
        } else {
            let resolved = resolve_editor_build_profile(profile_root, selection)
                .map_err(|err| err.to_string())?;
            (
                "profile".to_string(),
                resolved.profile.id,
                Some(resolved.profile.name),
                resolved.packages,
            )
        };

    let manifest = EditorPackageBuildManifest::new(mode.clone(), &packages);
    Ok(EditorBuildPlan {
        source,
        mode,
        profile_name,
        packages,
        manifest,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn engine_package_contract_report_is_clean_for_workspace() {
        let root = workspace_root();
        let reports = engine_package_contract_report(&root).unwrap();
        let mismatches = reports
            .iter()
            .flat_map(|report| {
                report
                    .mismatches
                    .iter()
                    .map(move |mismatch| format!("{}: {mismatch}", report.name))
            })
            .collect::<Vec<_>>();

        assert!(
            mismatches.is_empty(),
            "engine package contract mismatches:\n{}",
            mismatches.join("\n")
        );
        assert!(
            reports
                .iter()
                .any(|report| report.name == "engine-dependency-model"),
            "contract report should include engine-dependency-model"
        );
    }

    #[test]
    fn engine_package_sync_reports_are_clean_without_write() {
        let root = workspace_root();
        let reports = engine_package_sync_reports(&root, false).unwrap();
        let mismatches = reports
            .iter()
            .flat_map(|report| {
                report
                    .mismatches
                    .iter()
                    .map(move |mismatch| format!("{}: {mismatch}", report.name))
            })
            .collect::<Vec<_>>();

        assert!(
            reports.iter().all(|report| !report.updated),
            "check mode should not update manifests"
        );
        assert!(
            reports.iter().any(|report| report.name == "editor-shell"),
            "sync reports should include editor-shell Cargo features"
        );
        assert!(
            mismatches.is_empty(),
            "engine package sync mismatches:\n{}",
            mismatches.join("\n")
        );
    }

    #[test]
    fn editor_build_plan_resolves_catalog_package_selection() {
        let root = workspace_root();
        let plan =
            resolve_editor_build_plan(&editor_build_profile_root(&root), "acacia-ui").unwrap();

        assert_eq!(plan.source, "custom");
        assert_eq!(plan.mode, "custom");
        assert!(plan.packages.contains("acacia-ui"));
        assert!(plan.packages.contains("acacia-render"));
        assert!(!plan.packages.contains("acacia-render2d"));
        assert!(plan
            .manifest
            .managed_defines
            .contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    }
}

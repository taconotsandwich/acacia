use std::{collections::BTreeSet, path::Path};

use toml_edit::{DocumentMut, Item};

use crate::{
    CargoFeatureContext, EDITOR_CORE_PACKAGE, PLATFORM_BUILD_PACKAGE, PLATFORM_BUILD_TARGETS,
    cargo_features_for_packages, resolve_editor_engine_packages, resolve_engine_packages,
};

use crate::feature_sync::{
    EnginePackageContextReport, EnginePackageSyncReport, FeatureSyncError, GENERATED_FEATURE_SECTION_MARKER,
    cargo_manifest::read_cargo_features_from_text, compare_feature_entries, ensure_generated_feature_section_marker,
    set_feature,
};

const DEV_BUNDLE_MANIFEST: &str = "crates/acacia-dev-bundle/Cargo.toml";
const HEADED_APP_MANIFESTS: [&str; 2] = [
    "crates/acacia-editor-app/acacia-editor.acaprj",
    "crates/acacia-launcher-app/acacia-launcher.acaprj",
];
const HEADED_FEATURE: &str = "headed";

/// Forwarded `acacia-build/<feature>` entries enabling every build feature in
/// `acacia-editor`'s transitive package closure.
pub(crate) fn headed_bundle_feature_entries() -> Vec<String> {
    let packages = resolve_editor_engine_packages([EDITOR_CORE_PACKAGE])
        .expect("acacia-editor must resolve in the embedded package catalog");
    cargo_features_for_packages(CargoFeatureContext::Build, &packages)
        .into_iter()
        .map(|feature| format!("acacia-build/{feature}"))
        .collect()
}

pub(crate) fn dev_bundle_sync_report(root: &Path, write: bool) -> Result<EnginePackageSyncReport, FeatureSyncError> {
    let manifest = root.join(DEV_BUNDLE_MANIFEST);
    let mut text = std::fs::read_to_string(&manifest).map_err(|source| FeatureSyncError::Read {
        path: manifest.clone(),
        source,
    })?;
    let expected = headed_bundle_feature_entries();
    let mut updated = false;
    if write {
        let rewritten = generated_dev_bundle_manifest_text(&manifest, &text, &expected)?;
        if rewritten != text {
            std::fs::write(&manifest, &rewritten).map_err(|source| FeatureSyncError::Write {
                path: manifest.clone(),
                source,
            })?;
            text = rewritten;
            updated = true;
        }
    }

    let mut mismatches = Vec::new();
    check_dev_bundle_manifest(&manifest, &text, &expected, &mut mismatches)?;
    Ok(EnginePackageSyncReport {
        name: "dev-bundle",
        manifest,
        mismatches,
        updated,
    })
}

pub(crate) fn headed_bundle_contract_report(root: &Path) -> Result<EnginePackageContextReport, FeatureSyncError> {
    let mut mismatches = Vec::new();
    let editor_packages = resolve_editor_engine_packages([EDITOR_CORE_PACKAGE])
        .expect("acacia-editor must resolve in the embedded package catalog");
    let editor_closure: BTreeSet<&str> = editor_packages.enabled().iter().map(String::as_str).collect();
    let mut platform_packages: BTreeSet<&str> = PLATFORM_BUILD_TARGETS.iter().map(|spec| spec.package_id).collect();
    platform_packages.insert(PLATFORM_BUILD_PACKAGE);

    for manifest_rel in HEADED_APP_MANIFESTS {
        check_tool_app_manifest(root, manifest_rel, &editor_closure, &platform_packages, &mut mismatches)?;
    }

    let dev_bundle_manifest = root.join(DEV_BUNDLE_MANIFEST);
    let dev_bundle_text = std::fs::read_to_string(&dev_bundle_manifest).map_err(|source| FeatureSyncError::Read {
        path: dev_bundle_manifest.clone(),
        source,
    })?;
    let expected = headed_bundle_feature_entries();
    check_dev_bundle_manifest(&dev_bundle_manifest, &dev_bundle_text, &expected, &mut mismatches)?;

    let justfile_path = root.join("justfile");
    let justfile_text = std::fs::read_to_string(&justfile_path).map_err(|source| FeatureSyncError::Read {
        path: justfile_path.clone(),
        source,
    })?;
    check_justfile_bundle_recipe(&justfile_path, &justfile_text, &mut mismatches);

    Ok(EnginePackageContextReport {
        name: "headed-bundle-features",
        manifest: dev_bundle_manifest,
        mismatches,
    })
}

pub(crate) fn generated_dev_bundle_manifest_text(
    manifest: &Path,
    text: &str,
    expected: &[String],
) -> Result<String, FeatureSyncError> {
    let mut document = text
        .parse::<DocumentMut>()
        .map_err(|source| FeatureSyncError::EditToml {
            path: manifest.to_path_buf(),
            source,
        })?;
    if !document["features"].is_table() {
        document["features"] = Item::Table(Default::default());
    }
    let features = document["features"]
        .as_table_mut()
        .ok_or_else(|| FeatureSyncError::FeaturesNotTable {
            path: manifest.to_path_buf(),
        })?;
    set_feature(features, HEADED_FEATURE, expected);
    Ok(ensure_generated_feature_section_marker(document.to_string()))
}

fn check_dev_bundle_manifest(
    manifest: &Path,
    text: &str,
    expected: &[String],
    mismatches: &mut Vec<String>,
) -> Result<(), FeatureSyncError> {
    let features = read_cargo_features_from_text(manifest, text)?;
    if !text.contains(GENERATED_FEATURE_SECTION_MARKER) {
        mismatches.push("missing generated feature marker; run just packages sync --write".to_string());
    }
    if let Some(default) = features.get("default")
        && !default.is_empty()
    {
        mismatches.push(format!(
            "feature default must remain empty, got [{}]",
            default.join(", ")
        ));
    }
    match features.get(HEADED_FEATURE) {
        Some(actual) => compare_feature_entries(HEADED_FEATURE, actual, expected, mismatches),
        None => mismatches.push(format!("missing generated feature {HEADED_FEATURE}")),
    }
    Ok(())
}

fn check_tool_app_manifest(
    root: &Path,
    manifest_rel: &str,
    editor_closure: &BTreeSet<&str>,
    platform_packages: &BTreeSet<&str>,
    mismatches: &mut Vec<String>,
) -> Result<(), FeatureSyncError> {
    let manifest_path = root.join(manifest_rel);
    let text = std::fs::read_to_string(&manifest_path).map_err(|source| FeatureSyncError::Read {
        path: manifest_path.clone(),
        source,
    })?;
    let parsed = match toml::from_str::<toml::Value>(&text) {
        Ok(value) => value,
        Err(error) => {
            mismatches.push(format!("{manifest_rel}: parse TOML: {error}"));
            return Ok(());
        }
    };
    let Some(enabled_array) = parsed
        .get("engine")
        .and_then(|engine| engine.get("packages"))
        .and_then(|packages| packages.get("enabled"))
        .and_then(toml::Value::as_array)
    else {
        mismatches.push(format!("{manifest_rel}: missing [engine.packages].enabled array"));
        return Ok(());
    };
    let mut enabled_ids = Vec::with_capacity(enabled_array.len());
    for entry in enabled_array {
        let Some(id) = entry.as_str() else {
            mismatches.push(format!(
                "{manifest_rel}: [engine.packages].enabled contains non-string entry {entry:?}"
            ));
            return Ok(());
        };
        enabled_ids.push(id);
    }
    let resolved = match resolve_engine_packages(enabled_ids) {
        Ok(packages) => packages,
        Err(error) => {
            mismatches.push(format!("{manifest_rel}: resolve [engine.packages].enabled: {error}"));
            return Ok(());
        }
    };
    for package in resolved.enabled() {
        if platform_packages.contains(package.as_str()) {
            continue;
        }
        if !editor_closure.contains(package.as_str()) {
            mismatches.push(format!(
                "{manifest_rel} enables package {package}, which is missing from \
                 {EDITOR_CORE_PACKAGE}'s transitive requires closure in packages.toml"
            ));
        }
    }
    Ok(())
}

fn check_justfile_bundle_recipe(justfile_path: &Path, text: &str, mismatches: &mut Vec<String>) {
    let mut in_bundle_recipe = false;
    let mut bundle_command_line = None;
    for line in text.lines() {
        if in_bundle_recipe {
            if !line.is_empty() && !line.starts_with([' ', '\t']) {
                break;
            }
            if line.contains("cargo run") && line.contains("acacia-dev-bundle") {
                bundle_command_line = Some(line.trim());
                break;
            }
        } else if line.starts_with("bundle ") || line.starts_with("bundle:") {
            in_bundle_recipe = true;
        }
    }
    let Some(command_line) = bundle_command_line else {
        mismatches.push(format!(
            "{} is missing a `bundle` recipe line invoking `cargo run ... acacia-dev-bundle`",
            justfile_path.display()
        ));
        return;
    };
    let features = parse_cargo_features_flag(command_line);
    let expected = [HEADED_FEATURE];
    if features.iter().map(String::as_str).collect::<Vec<_>>() != expected {
        mismatches.push(format!(
            "{} `bundle` recipe invokes acacia-dev-bundle with --features [{}], expected [--features {HEADED_FEATURE}]",
            justfile_path.display(),
            features.join(",")
        ));
    }
}

fn parse_cargo_features_flag(command_line: &str) -> Vec<String> {
    let mut features = Vec::new();
    let mut tokens = command_line.split_whitespace();
    while let Some(token) = tokens.next() {
        if token == "--" {
            break;
        }
        let value = if token == "--features" {
            tokens.next()
        } else {
            token.strip_prefix("--features=")
        };
        if let Some(value) = value {
            for feature in value.split(',') {
                let feature = feature.trim();
                if !feature.is_empty() {
                    features.push(feature.to_owned());
                }
            }
        }
    }
    features
}

//! Scaffold step for the native-plugin crates a sample project carries.

use std::path::Path;

use acacia_engine_packages::{
    CargoFeatureContext, ResolvedEnginePackages, cargo_feature_entries_for_package,
};

use super::ProjectError;

/// The dependency whose features a script crate has to agree with the host on.
const SCRIPT_DEPENDENCY: &str = "acacia-script-rs";

/// The features a plugin must resolve exactly as the host does. A plugin is a
/// separate image with its own feature resolution, so a dimension the host
/// enabled and the plugin did not is not a link error: the transform types the
/// dimension re-exports are simply absent from one side of the plugin boundary.
const DIMENSION_FEATURES: [&str; 2] = ["dimension-2d", "dimension-3d"];

/// Re-anchor the `path` dependencies of every native-plugin crate the scaffold
/// just copied out of a sample.
///
/// A sample's plugin crate reaches the engine through paths that are relative
/// to where that sample sits inside the engine tree. The scaffolded copy lands
/// anywhere the user asked for, so each `path` is resolved against the sample's
/// own crate directory and written back absolute.
///
/// When the engine source is not on disk (a bundled CLI ships the samples but
/// not `crates/`) the path cannot be resolved, so the dependency is left as it
/// was and one warning explains why the plugin will not build yet.
pub(super) fn rewrite_native_plugin_dependency_paths(
    project_dir: &Path,
    template_dir: &Path,
) -> Result<(), ProjectError> {
    let manifest = crate::manifest::ProjectManifest::load(project_dir)
        .map_err(|err| ProjectError::Other(err.to_string()))?;
    if manifest.native_plugins.is_empty() {
        return Ok(());
    }

    let mut unresolved = Vec::new();
    for path in manifest
        .native_plugins
        .values()
        .filter_map(|plugin| plugin.crate_path())
    {
        unresolved.extend(rewrite_crate_manifest(
            &project_dir.join(path),
            &template_dir.join(path),
        )?);
    }
    if !unresolved.is_empty() {
        tracing::warn!(
            "engine crates not found. Native plugin dependencies still point at {}; \
             scaffold from an engine checkout to build the plugin crate.",
            unresolved.join(", ")
        );
    }
    Ok(())
}

/// Rewrite one plugin crate's `Cargo.toml`, returning the dependency names whose
/// `path` could not be resolved against `source_crate_dir`.
fn rewrite_crate_manifest(
    crate_dir: &Path,
    source_crate_dir: &Path,
) -> Result<Vec<String>, ProjectError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest_path)?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| ProjectError::Other(format!("parse {}: {err}", manifest_path.display())))?;
    let Some(dependencies) = document
        .get_mut("dependencies")
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return Ok(Vec::new());
    };

    let mut unresolved = Vec::new();
    let mut rewritten = false;
    for (name, dependency) in dependencies.iter_mut() {
        let Some(dependency) = dependency.as_table_like_mut() else {
            continue;
        };
        let Some(path) = dependency
            .get("path")
            .and_then(toml_edit::Item::as_str)
            .map(str::to_owned)
        else {
            continue;
        };
        match std::fs::canonicalize(source_crate_dir.join(&path)) {
            Ok(resolved) => {
                dependency.insert(
                    "path",
                    toml_edit::value(resolved.to_string_lossy().as_ref()),
                );
                rewritten = true;
            }
            Err(_) => unresolved.push(name.get().to_owned()),
        }
    }
    if rewritten {
        std::fs::write(&manifest_path, document.to_string())?;
    }
    Ok(unresolved)
}

/// Give every native-plugin crate the dimension features the project's enabled
/// engine packages imply.
///
/// A scaffolded plugin depends on `acacia-script-rs` with no features, and that
/// crate's defaults carry neither dimension, so without this step the plugin
/// builds against a different `acacia-ecs` configuration than the host it loads
/// into whatever the project enabled.
///
/// The mapping is read off the package catalog rather than hand-listed: a
/// package that implies a dimension names the bare token in its
/// `runtime_feature_entries`, and `acacia-runtime` is the host the plugin has to
/// agree with. Only the dimensions are taken — never `assets`, whose local arm
/// would give the plugin a second copy of the process-global handle table.
pub(super) fn apply_engine_package_features(
    project_dir: &Path,
    packages: &ResolvedEnginePackages,
) -> Result<(), ProjectError> {
    let features = dimension_features(packages);
    if features.is_empty() {
        return Ok(());
    }
    let manifest = crate::manifest::ProjectManifest::load(project_dir)
        .map_err(|err| ProjectError::Other(err.to_string()))?;
    for path in manifest
        .native_plugins
        .values()
        .filter_map(|plugin| plugin.crate_path())
    {
        apply_crate_features(&project_dir.join(path), &features)?;
    }
    Ok(())
}

/// The dimensions the resolved packages imply, in catalog order so the written
/// array does not depend on which package contributed a token.
fn dimension_features(packages: &ResolvedEnginePackages) -> Vec<&'static str> {
    DIMENSION_FEATURES
        .into_iter()
        .filter(|dimension| {
            packages.enabled().iter().any(|id| {
                cargo_feature_entries_for_package(CargoFeatureContext::Runtime, id)
                    .contains(dimension)
            })
        })
        .collect()
}

/// Replace the dimension entries on one plugin crate's scripting dependency.
///
/// A plugin crate that does not depend on the scripting crate is skipped: not
/// every native plugin hosts scripts. Non-dimension features belong to the
/// crate itself and are preserved, while the dimensions are replaced so
/// scaffolding twice writes the same manifest.
pub(super) fn apply_crate_features(
    crate_dir: &Path,
    features: &[&str],
) -> Result<(), ProjectError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest_path)?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| ProjectError::Other(format!("parse {}: {err}", manifest_path.display())))?;
    let Some(dependency) = document
        .get_mut("dependencies")
        .and_then(toml_edit::Item::as_table_like_mut)
        .and_then(|dependencies| dependencies.get_mut(SCRIPT_DEPENDENCY))
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return Ok(());
    };

    let preserved = dependency
        .get("features")
        .and_then(toml_edit::Item::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml_edit::Value::as_str)
        .filter(|feature| !DIMENSION_FEATURES.contains(feature))
        .map(str::to_owned)
        .collect::<Vec<_>>();

    let mut array = toml_edit::Array::new();
    for feature in preserved {
        array.push(feature);
    }
    for feature in features {
        array.push(*feature);
    }
    dependency.insert("features", toml_edit::value(array));
    std::fs::write(&manifest_path, document.to_string())?;
    Ok(())
}

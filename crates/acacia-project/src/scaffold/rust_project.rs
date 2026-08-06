//! Scaffold step for the native-plugin crates a sample project carries.

use std::path::Path;

use super::ProjectError;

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
    for plugin in manifest.native_plugins.values() {
        unresolved.extend(rewrite_crate_manifest(
            &project_dir.join(&plugin.path),
            &template_dir.join(&plugin.path),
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

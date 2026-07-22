//! Resolution of node-file `instance` source paths, shared by every consumer
//! that expands `instance = <path>` nodes: the editor state layer, the viewport
//! and thumbnail worlds, play mode, and packed game builds.
//!
//! The lookup that turns a `#`-fragment sub-asset path into cached TOML bytes,
//! and the project-relative security check the literal-path branch enforces,
//! live here so every consumer resolves identically. Callers wrap the returned
//! TOML in their own [`acacia_node::NodeInstanceResolver`] and parse it; this
//! module returns `String`/`io::Error` so it stays free of any `acacia-node`
//! dependency (which would form a cycle).

#[cfg(any(feature = "authoring", test))]
use std::io;
#[cfg(any(feature = "authoring", test))]
use std::path::{Component, Path, PathBuf};

use acacia_core::AssetId;

#[cfg(any(feature = "authoring", test))]
use crate::{import_record_outputs_are_valid, ImportManifest, ManifestOutput};

/// A registered asset a `#`-fragment sub-asset path can resolve to: its stable
/// `id` and the registry `path` it was imported under.
#[derive(Clone, Copy, Debug)]
pub struct NodeInstanceAsset<'a> {
    pub id: AssetId,
    pub path: &'a str,
}

/// Resolve a node-file `instance` source path to its TOML bytes.
///
/// A plain path (`worlds/hero.acacia`) is a literal project-relative file, read
/// from `project_root`. A `#`-fragment path (`assets/hero.fbx#node.acacia`)
/// names a sub-asset the model importer emitted: its bytes do not live at any
/// literal path but at the exact cache artifact path recorded by the current
/// import manifest for the requested profile and `AssetId`.
///
/// The file part (everything before any `#`) must stay inside the project:
/// absolute paths and `..` components are rejected, matching acacia-node's own
/// project resolver. The check applies to the file part of a fragment path too.
#[cfg(any(feature = "authoring", test))]
pub fn resolve_node_instance_source(
    project_root: &Path,
    cache_dir: &Path,
    profile: &str,
    assets: &[NodeInstanceAsset<'_>],
    source_path: &str,
) -> Result<String, io::Error> {
    let file_part = source_path
        .split_once('#')
        .map(|(file, _)| file)
        .unwrap_or(source_path);
    reject_non_project_relative(source_path, file_part)?;
    if source_path.contains('#') {
        read_imported_subasset(cache_dir, profile, assets, source_path)
    } else {
        std::fs::read_to_string(project_root.join(file_part))
    }
}

/// Read the cached TOML bytes for an imported `#`-fragment sub-asset. The
/// fragment `path` is matched against `assets` (tolerating an `assets/` prefix
/// difference) to recover its [`AssetId`], then the manifest's exact output is
/// read. Errors (never panics) when the fragment is not a known asset, has no
/// output for the requested profile, or the recorded output is invalid.
#[cfg(any(feature = "authoring", test))]
pub fn read_imported_subasset(
    cache_dir: &Path,
    profile: &str,
    assets: &[NodeInstanceAsset<'_>],
    fragment_path: &str,
) -> Result<String, io::Error> {
    let asset_id = assets
        .iter()
        .find(|asset| subasset_paths_match(asset.path, fragment_path))
        .map(|asset| asset.id)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no registered asset for imported node file '{fragment_path}'"),
            )
        })?;
    let manifest_path = cache_dir.join("import.manifest");
    let manifest_source = std::fs::read_to_string(&manifest_path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "cannot read import manifest for imported node file '{fragment_path}' at {} ({err})",
                manifest_path.display()
            ),
        )
    })?;
    let manifest = ImportManifest::from_toml(&manifest_source).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "cannot load import manifest for imported node file '{fragment_path}' at {} ({err})",
                manifest_path.display()
            ),
        )
    })?;
    let record = manifest
        .record_for_output(asset_id, profile)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "import manifest has no output for imported node file '{fragment_path}' ({asset_id}) in profile '{profile}'"
                ),
            )
        })?;
    let output = record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id)
        .expect("record_for_output returned the owning record");
    let output_path = confined_output_path(cache_dir, output, fragment_path, profile)?;
    if !import_record_outputs_are_valid(cache_dir, record).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "cannot validate import output for imported node file '{fragment_path}' in profile '{profile}' ({error})"
            ),
        )
    })? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "import output for imported node file '{fragment_path}' in profile '{profile}' failed exact cache validation"
            ),
        ));
    }
    std::fs::read_to_string(&output_path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "cannot read imported node file '{fragment_path}' from manifest output {} ({err})",
                output_path.display()
            ),
        )
    })
}

#[cfg(any(feature = "authoring", test))]
fn confined_output_path(
    cache_dir: &Path,
    output: &ManifestOutput,
    fragment_path: &str,
    profile: &str,
) -> Result<PathBuf, io::Error> {
    let cache_root = std::fs::canonicalize(cache_dir).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "cannot resolve import cache for imported node file '{fragment_path}' at {} ({err})",
                cache_dir.display()
            ),
        )
    })?;
    let recorded = PathBuf::from(&output.output_path);
    let resolved = std::fs::canonicalize(&recorded).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "import manifest output for imported node file '{fragment_path}' in profile '{profile}' is missing at {} ({err})",
                recorded.display()
            ),
        )
    })?;
    if !resolved.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "import manifest output for imported node file '{fragment_path}' in profile '{profile}' is not a file: {}",
                resolved.display()
            ),
        ));
    }
    if !resolved.starts_with(&cache_root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "import manifest output for imported node file '{fragment_path}' in profile '{profile}' escapes cache root {}: {}",
                cache_root.display(),
                resolved.display()
            ),
        ));
    }
    let profile_dir = cache_root.join(profile);
    let relative = resolved.strip_prefix(&profile_dir).map_err(|_| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "import manifest output for imported node file '{fragment_path}' in profile '{profile}' is outside active profile directory {}: {}",
                profile_dir.display(),
                recorded.display()
            ),
        )
    })?;
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "import manifest output for imported node file '{fragment_path}' in profile '{profile}' is not an artifact path under {}: {}",
                profile_dir.display(),
                recorded.display()
            ),
        ));
    }
    Ok(resolved)
}

/// Whether a registry `path` denotes the same asset as `candidate`, treating a
/// leading `assets/` on either side as optional (registry sub-asset paths carry
/// it; some callers pass the asset-dir-relative form without it).
pub fn subasset_paths_match(path: &str, candidate: &str) -> bool {
    path == candidate
        || path.strip_prefix("assets/") == Some(candidate)
        || candidate.strip_prefix("assets/") == Some(path)
}

/// Reject a source path whose file part escapes the project: absolute paths and
/// any `..` component are refused with the same message acacia-node's project
/// resolver uses, so a misdirected instance path fails identically here.
#[cfg(any(feature = "authoring", test))]
fn reject_non_project_relative(source_path: &str, file_part: &str) -> Result<(), io::Error> {
    let relative = Path::new(file_part);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("instance path '{source_path}' must be project-relative"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hash_file, DependencySnapshot, FingerprintInput, ImportRecord, PlatformProfile};

    fn assets<'a>(id: AssetId, path: &'a str) -> Vec<NodeInstanceAsset<'a>> {
        vec![NodeInstanceAsset { id, path }]
    }

    fn write_manifest_output(cache_dir: &Path, profile: &str, id: AssetId, output_path: &Path) {
        let mut manifest = ImportManifest::new();
        manifest
            .upsert(ImportRecord {
                source_path: format!("assets/{id}.fbx"),
                profile_name: profile.to_string(),
                importer_id: "test.model".to_string(),
                algorithm_version: "1".to_string(),
                input_fingerprint: "test-fingerprint".to_string(),
                fingerprint_inputs: Vec::<FingerprintInput>::new(),
                dependency_snapshots: Vec::<DependencySnapshot>::new(),
                outputs: vec![ManifestOutput {
                    asset_id: id,
                    subasset: Some("node.acacia".to_string()),
                    type_name: "NodeFile".to_string(),
                    output_path: output_path.to_string_lossy().to_string(),
                    output_hash: if output_path.is_file() {
                        hash_file(output_path).unwrap()
                    } else {
                        "missing-output".to_string()
                    },
                    dependencies: Vec::new(),
                }],
            })
            .unwrap();
        std::fs::create_dir_all(cache_dir).unwrap();
        std::fs::write(
            cache_dir.join("import.manifest"),
            manifest.to_toml().unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn resolves_literal_project_relative_path() {
        let project = tempfile::tempdir().unwrap();
        let node_dir = project.path().join("worlds");
        std::fs::create_dir_all(&node_dir).unwrap();
        std::fs::write(node_dir.join("hero.acacia"), "name = \"Hero\"\n").unwrap();

        let content = resolve_node_instance_source(
            project.path(),
            &project.path().join(".acacia-cache/imports"),
            "desktop",
            &[],
            "worlds/hero.acacia",
        )
        .expect("literal path resolves");
        assert_eq!(content, "name = \"Hero\"\n");
    }

    #[test]
    fn resolves_fragment_path_from_import_cache() {
        let project = tempfile::tempdir().unwrap();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let id = AssetId::new();
        let cache_path = cache_dir.join("desktop/model-node.acacia");
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, "name = \"ImportedHero\"\n").unwrap();
        write_manifest_output(
            &cache_dir,
            &PlatformProfile::default().name,
            id,
            &cache_path,
        );

        let content = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "assets/hero.fbx#node.acacia",
        )
        .expect("fragment path resolves from cache");
        assert_eq!(content, "name = \"ImportedHero\"\n");
    }

    #[test]
    fn fragment_path_matches_entry_without_assets_prefix() {
        let project = tempfile::tempdir().unwrap();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let id = AssetId::new();
        let cache_path = cache_dir.join("desktop/prefixed-node.toml");
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, "name = \"Hero\"\n").unwrap();
        write_manifest_output(
            &cache_dir,
            &PlatformProfile::default().name,
            id,
            &cache_path,
        );

        // Entry stored with the `assets/` prefix, instance path without it.
        let content = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "hero.fbx#node.acacia",
        )
        .expect("prefix-tolerant match resolves");
        assert_eq!(content, "name = \"Hero\"\n");
    }

    #[test]
    fn fragment_path_unknown_subasset_errors_without_panic() {
        let project = tempfile::tempdir().unwrap();
        let err = resolve_node_instance_source(
            project.path(),
            &project.path().join(".acacia-cache/imports"),
            "desktop",
            &[],
            "assets/ghost.fbx#node.acacia",
        )
        .expect_err("unknown sub-asset must error");
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(
            err.to_string().contains("no registered asset"),
            "error should report the unknown sub-asset: {err}"
        );
    }

    #[test]
    fn fragment_path_missing_cache_file_errors() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let missing_path = cache_dir.join("desktop/missing-node.acacia");
        write_manifest_output(&cache_dir, "desktop", id, &missing_path);
        let err = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "assets/hero.fbx#node.acacia",
        )
        .expect_err("missing cache file must error");
        assert!(
            err.to_string().contains("manifest output"),
            "error should name the missing recorded output: {err}"
        );
    }

    #[test]
    fn fragment_path_does_not_fall_back_to_another_profile() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let desktop_path = cache_dir.join("desktop/hero-node.acacia");
        std::fs::create_dir_all(desktop_path.parent().unwrap()).unwrap();
        std::fs::write(&desktop_path, "name = \"DesktopHero\"\n").unwrap();
        write_manifest_output(&cache_dir, "desktop", id, &desktop_path);

        let err = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "web",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "assets/hero.fbx#node.acacia",
        )
        .expect_err("a missing web output must not use the desktop artifact");
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(err.to_string().contains("profile 'web'"));
    }

    #[test]
    fn fragment_path_rejects_manifest_output_outside_cache() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let outside_path = project.path().join("outside-node.acacia");
        std::fs::write(&outside_path, "name = \"Outside\"\n").unwrap();
        write_manifest_output(&cache_dir, "desktop", id, &outside_path);

        let err = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "assets/hero.fbx#node.acacia",
        )
        .expect_err("an output outside the cache must be rejected");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(err.to_string().contains("escapes cache root"));
    }

    #[test]
    fn fragment_path_rejects_a_tampered_import_output() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let cache_path = cache_dir.join("desktop/model-node.acacia");
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, "name = \"ImportedHero\"\n").unwrap();
        write_manifest_output(&cache_dir, "desktop", id, &cache_path);
        std::fs::write(&cache_path, "name = \"Tampered\"\n").unwrap();

        let err = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "assets/hero.fbx#node.acacia",
        )
        .expect_err("a hash-mismatched node output must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("failed exact cache validation"));
    }

    #[test]
    fn absolute_path_is_rejected() {
        let project = tempfile::tempdir().unwrap();
        let err = resolve_node_instance_source(
            project.path(),
            &project.path().join(".acacia-cache/imports"),
            "desktop",
            &[],
            "/etc/hosts",
        )
        .expect_err("absolute path must be rejected");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("must be project-relative"));
    }

    #[test]
    fn parent_dir_path_is_rejected() {
        let project = tempfile::tempdir().unwrap();
        let err = resolve_node_instance_source(
            project.path(),
            &project.path().join(".acacia-cache/imports"),
            "desktop",
            &[],
            "../enemy.acacia",
        )
        .expect_err("parent-dir path must be rejected");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("must be project-relative"));
    }

    #[test]
    fn fragment_with_escaping_file_part_is_rejected() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let err = resolve_node_instance_source(
            project.path(),
            &project.path().join(".acacia-cache/imports"),
            "desktop",
            &assets(id, "../hero.fbx#node.acacia"),
            "../hero.fbx#node.acacia",
        )
        .expect_err("a fragment whose file part escapes the project must be rejected");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("must be project-relative"));
    }

    #[test]
    fn subasset_paths_match_tolerates_assets_prefix_either_way() {
        assert!(subasset_paths_match(
            "assets/hero.fbx#node.acacia",
            "assets/hero.fbx#node.acacia"
        ));
        assert!(subasset_paths_match(
            "assets/hero.fbx#node.acacia",
            "hero.fbx#node.acacia"
        ));
        assert!(subasset_paths_match(
            "hero.fbx#node.acacia",
            "assets/hero.fbx#node.acacia"
        ));
        assert!(!subasset_paths_match(
            "assets/hero.fbx#node.acacia",
            "assets/other.fbx#node.acacia"
        ));
    }
}

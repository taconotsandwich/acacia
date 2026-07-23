//! Resolution of node-file `instance` source paths, shared by every consumer
//! that expands `instance = <path>` nodes: the editor state layer, the viewport
//! and thumbnail worlds, play mode, and packed game builds.
//!
//! The lookup that turns a registered imported asset path into exact cached
//! bytes, and the project-relative security check the authored-path branch
//! enforces, live here so every consumer resolves identically. The typed result
//! tells callers whether to parse authored TOML or packed Node bytes while this
//! module stays free of any `acacia-node` dependency (which would form a cycle).

#[cfg(any(feature = "authoring", test))]
use std::io;
#[cfg(any(feature = "authoring", test))]
use std::path::{Component, Path, PathBuf};

use acacia_core::AssetId;

#[cfg(any(feature = "authoring", test))]
use crate::{import_record_outputs_are_valid, ImportManifest, ManifestOutput};

#[cfg(any(feature = "authoring", test))]
mod project_registry;
#[cfg(any(feature = "authoring", test))]
pub use project_registry::{load_project_asset_registry, ProjectNodeInstanceSourceResolver};

/// A registered imported asset source can resolve to: its stable `id` and the
/// registry `path` it was imported under.
#[derive(Clone, Copy, Debug)]
pub struct NodeInstanceAsset<'a> {
    pub id: AssetId,
    pub path: &'a str,
}

/// The one source representation selected for a node-file instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedNodeInstanceSource {
    AuthoredToml(String),
    ImportedPacked(Vec<u8>),
}

/// Resolve a node-file `instance` source path to its exact representation.
///
/// A literal `.acacia` path is authored TOML read from `project_root`. Every
/// other path, including primary imported assets and `#` fragments, must match
/// a registered asset and resolves to the exact packed artifact recorded by the
/// current import manifest for the requested profile and [`AssetId`].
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
) -> Result<ResolvedNodeInstanceSource, io::Error> {
    let (file_part, has_fragment) = source_path
        .split_once('#')
        .map_or((source_path, false), |(file, _)| (file, true));
    reject_non_project_relative(source_path, file_part)?;
    if !has_fragment
        && Path::new(file_part)
            .extension()
            .and_then(|extension| extension.to_str())
            == Some("acacia")
    {
        return std::fs::read_to_string(project_root.join(file_part))
            .map(ResolvedNodeInstanceSource::AuthoredToml);
    }
    read_imported_node_output(cache_dir, profile, assets, source_path)
        .map(ResolvedNodeInstanceSource::ImportedPacked)
}

#[cfg(any(feature = "authoring", test))]
fn read_imported_node_output(
    cache_dir: &Path,
    profile: &str,
    assets: &[NodeInstanceAsset<'_>],
    source_path: &str,
) -> Result<Vec<u8>, io::Error> {
    let asset_id = assets
        .iter()
        .find(|asset| asset.path == source_path)
        .map(|asset| asset.id)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no registered asset for imported node source '{source_path}'"),
            )
        })?;
    let manifest_path = cache_dir.join("import.manifest");
    let manifest_source = std::fs::read_to_string(&manifest_path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "cannot read import manifest for imported node source '{source_path}' at {} ({err})",
                manifest_path.display()
            ),
        )
    })?;
    let manifest = ImportManifest::from_toml(&manifest_source).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "cannot load import manifest for imported node source '{source_path}' at {} ({err})",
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
                    "import manifest has no output for imported node source '{source_path}' ({asset_id}) in profile '{profile}'"
                ),
            )
        })?;
    let output = record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id)
        .expect("record_for_output returned the owning record");
    if output.type_name != "Node" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "imported node source '{source_path}' resolves to output type '{}' instead of 'Node'",
                output.type_name
            ),
        ));
    }
    let output_path = confined_output_path(cache_dir, output, source_path, profile)?;
    if !import_record_outputs_are_valid(cache_dir, record).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "cannot validate import output for imported node source '{source_path}' in profile '{profile}' ({error})"
            ),
        )
    })? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "import output for imported node source '{source_path}' in profile '{profile}' failed exact cache validation"
            ),
        ));
    }
    std::fs::read(&output_path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "cannot read imported node source '{source_path}' from manifest output {} ({err})",
                output_path.display()
            ),
        )
    })
}

#[cfg(any(feature = "authoring", test))]
fn confined_output_path(
    cache_dir: &Path,
    output: &ManifestOutput,
    source_path: &str,
    profile: &str,
) -> Result<PathBuf, io::Error> {
    let cache_root = std::fs::canonicalize(cache_dir).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "cannot resolve import cache for imported node source '{source_path}' at {} ({err})",
                cache_dir.display()
            ),
        )
    })?;
    let recorded = PathBuf::from(&output.output_path);
    let resolved = std::fs::canonicalize(&recorded).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "import manifest output for imported node source '{source_path}' in profile '{profile}' is missing at {} ({err})",
                recorded.display()
            ),
        )
    })?;
    if !resolved.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "import manifest output for imported node source '{source_path}' in profile '{profile}' is not a file: {}",
                resolved.display()
            ),
        ));
    }
    if !resolved.starts_with(&cache_root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "import manifest output for imported node source '{source_path}' in profile '{profile}' escapes cache root {}: {}",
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
                "import manifest output for imported node source '{source_path}' in profile '{profile}' is outside active profile directory {}: {}",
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
                "import manifest output for imported node source '{source_path}' in profile '{profile}' is not an artifact path under {}: {}",
                profile_dir.display(),
                recorded.display()
            ),
        ));
    }
    Ok(resolved)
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
    use crate::{hash_file, DependencySnapshot, FingerprintInput, ImportRecord, ImportTarget};

    fn assets<'a>(id: AssetId, path: &'a str) -> Vec<NodeInstanceAsset<'a>> {
        vec![NodeInstanceAsset { id, path }]
    }

    fn write_manifest_output(
        cache_dir: &Path,
        profile: &str,
        id: AssetId,
        type_name: &str,
        output_path: &Path,
    ) {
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
                    type_name: type_name.to_string(),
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
        let cache_dir = project.path().join(".acacia-cache/imports");
        let id = AssetId::new();
        let cache_path = cache_dir.join("desktop/packed-node.bin");
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, b"packed-node").unwrap();
        write_manifest_output(&cache_dir, "desktop", id, "Node", &cache_path);

        let source = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "worlds/hero.acacia"),
            "worlds/hero.acacia",
        )
        .expect("literal path resolves");
        assert_eq!(
            source,
            ResolvedNodeInstanceSource::AuthoredToml("name = \"Hero\"\n".to_string())
        );
    }

    #[test]
    fn resolves_registered_imported_primary_from_exact_manifest_output() {
        let project = tempfile::tempdir().unwrap();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let id = AssetId::new();
        let cache_path = cache_dir.join("desktop/imported-primary.bin");
        let packed = b"packed-primary";
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, packed).unwrap();
        write_manifest_output(&cache_dir, "desktop", id, "Node", &cache_path);

        let source = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.fbx"),
            "assets/hero.fbx",
        )
        .expect("registered imported primary resolves from cache");
        assert_eq!(
            source,
            ResolvedNodeInstanceSource::ImportedPacked(packed.to_vec())
        );
    }

    #[test]
    fn imported_node_source_rejects_a_non_node_manifest_output() {
        let project = tempfile::tempdir().unwrap();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let id = AssetId::new();
        let cache_path = cache_dir.join("desktop/not-node.bin");
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, b"not-node").unwrap();
        write_manifest_output(&cache_dir, "desktop", id, "Texture", &cache_path);

        let error = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.model"),
            "assets/hero.model",
        )
        .expect_err("an imported instance must resolve to a Node output");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("output type 'Texture'"));
    }

    #[test]
    fn resolves_fragment_path_from_import_cache() {
        let project = tempfile::tempdir().unwrap();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let id = AssetId::new();
        let target_key = ImportTarget::default().cache_key();
        let cache_path = cache_dir.join(&target_key).join("model-node.acacia");
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        let packed = b"packed-fragment";
        std::fs::write(&cache_path, packed).unwrap();
        write_manifest_output(&cache_dir, &target_key, id, "Node", &cache_path);

        let source = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            &target_key,
            &assets(id, "assets/hero.fbx#node.acacia"),
            "assets/hero.fbx#node.acacia",
        )
        .expect("fragment path resolves from cache");
        assert_eq!(
            source,
            ResolvedNodeInstanceSource::ImportedPacked(packed.to_vec())
        );
    }

    #[test]
    fn fragment_path_requires_the_exact_registry_path() {
        let project = tempfile::tempdir().unwrap();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let id = AssetId::new();
        let cache_path = cache_dir.join("desktop/prefixed-node.toml");
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        let packed = b"packed-prefixed-fragment";
        std::fs::write(&cache_path, packed).unwrap();
        write_manifest_output(
            &cache_dir,
            &ImportTarget::default().cache_key(),
            id,
            "Node",
            &cache_path,
        );

        // Entry stored with the `assets/` prefix, instance path without it.
        let error = resolve_node_instance_source(
            project.path(),
            &cache_dir,
            "desktop",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "hero.fbx#node.acacia",
        )
        .expect_err("an alternate path must not resolve");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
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
    fn unregistered_imported_primary_does_not_read_a_literal_file() {
        let project = tempfile::tempdir().unwrap();
        let source = project.path().join("assets/hero.fbx");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"not a node").unwrap();

        let err = resolve_node_instance_source(
            project.path(),
            &project.path().join(".acacia-cache/imports"),
            "desktop",
            &[],
            "assets/hero.fbx",
        )
        .expect_err("an imported primary must be registered");
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(err.to_string().contains("no registered asset"));
    }

    #[test]
    fn fragment_path_missing_cache_file_errors() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project.path().join(".acacia-cache/imports");
        let missing_path = cache_dir.join("desktop/missing-node.acacia");
        write_manifest_output(&cache_dir, "desktop", id, "Node", &missing_path);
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
        write_manifest_output(&cache_dir, "desktop", id, "Node", &desktop_path);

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
        write_manifest_output(&cache_dir, "desktop", id, "Node", &outside_path);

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
        write_manifest_output(&cache_dir, "desktop", id, "Node", &cache_path);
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
}

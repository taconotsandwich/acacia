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

use std::io;
use std::path::{Component, Path};

use acacia_core::AssetId;

use crate::profile_cache_path;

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
/// literal path but in the import cache at `{cache_dir}/{profile}/{asset_id}.bin`,
/// keyed by the `AssetId` the fragment path maps to in `assets`.
///
/// The file part (everything before any `#`) must stay inside the project:
/// absolute paths and `..` components are rejected, matching acacia-node's own
/// project resolver. The check applies to the file part of a fragment path too.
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
/// difference) to recover its [`AssetId`], then the per-profile cache file is
/// read. Errors (never panics) when the fragment is not a known asset or its
/// cache file is absent (unimported / wrong profile).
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
    let cache_path = profile_cache_path(cache_dir, profile, asset_id);
    std::fs::read_to_string(&cache_path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "imported node file '{fragment_path}' is not in the import cache at {} ({err})",
                cache_path.display()
            ),
        )
    })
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
    use crate::PlatformProfile;

    fn assets<'a>(id: AssetId, path: &'a str) -> Vec<NodeInstanceAsset<'a>> {
        vec![NodeInstanceAsset { id, path }]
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
        let cache_path = profile_cache_path(&cache_dir, &PlatformProfile::default().name, id);
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, "name = \"ImportedHero\"\n").unwrap();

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
        let cache_path = profile_cache_path(&cache_dir, &PlatformProfile::default().name, id);
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, "name = \"Hero\"\n").unwrap();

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
        // Registered, but its bytes were never imported (no cache file written).
        let err = resolve_node_instance_source(
            project.path(),
            &project.path().join(".acacia-cache/imports"),
            "desktop",
            &assets(id, "assets/hero.fbx#node.acacia"),
            "assets/hero.fbx#node.acacia",
        )
        .expect_err("missing cache file must error");
        assert!(
            err.to_string().contains("import cache"),
            "error should name the missing cache file: {err}"
        );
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

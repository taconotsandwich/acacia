use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use super::*;
use acacia_asset::AssetRegistry;

#[test]
fn asset_path_lookup_contains_only_canonical_project_keys() {
    let source_id = AssetId::new();
    let sprite_id = AssetId::subasset(source_id, "sprite/idle_down_0");
    let registry = AssetRegistry::from_toml(&format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{source_id}"
path = "assets/sprites/agent.png"
key = "project://assets/sprites/agent.png"
type_name = "acacia.image.texture"
labels = []

[assets.importer]
importer_id = "image"

[assets.importer.settings]

[[assets]]
id = "{sprite_id}"
path = "assets/sprites/agent.png#sprite/idle_down_0"
key = "project://assets/sprites/agent.png#sprite/idle_down_0"
type_name = "acacia.render2d.sprite"
labels = []
"#
    ))
    .unwrap();

    let paths = asset_ids_by_key(&registry);
    let source_key = AssetKey::parse("project://assets/sprites/agent.png").unwrap();
    let key = AssetKey::parse("project://assets/sprites/agent.png#sprite/idle_down_0").unwrap();
    assert_eq!(paths.get(&source_key), Some(&source_id));
    assert_eq!(paths.get(&key), Some(&sprite_id));
    assert_eq!(paths.len(), 2);
}

#[cfg(not(windows))]
#[test]
fn relative_asset_paths_reject_unix_backslash_collisions() {
    let full_path = Path::new(r"/project/assets/nested\asset.txt");
    let error = canonical_project_relative_path(Path::new(r"nested\asset.txt"), full_path, "import source")
        .expect_err("Unix backslash name must not alias a path separator");
    assert!(error.to_string().contains("contains a backslash"));
}

#[cfg(unix)]
#[test]
fn strip_asset_dir_resolves_removed_paths_through_aliased_ancestors_and_rejects_escapes() {
    let temp = tempfile::tempdir().unwrap();
    let real_parent = temp.path().join("real");
    let asset_dir = real_parent.join("project/assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let canonical_asset_dir = asset_dir.canonicalize().unwrap();

    let alias_parent = temp.path().join("alias");
    std::os::unix::fs::symlink(&real_parent, &alias_parent).unwrap();
    let alias_asset_dir = alias_parent.join("project/assets");

    // Existing file via aliased parent resolves cleanly.
    let kept = alias_asset_dir.join("kept.txt");
    std::fs::write(&kept, b"kept").unwrap();
    assert_eq!(
        strip_asset_dir(&canonical_asset_dir, &kept).unwrap(),
        Path::new("kept.txt")
    );

    // Removed nested file via aliased parent preserves missing component order.
    let removed_nested = alias_asset_dir.join("removed_dir/sub/gone.txt");
    assert_eq!(
        strip_asset_dir(&canonical_asset_dir, &removed_nested).unwrap(),
        Path::new("removed_dir/sub/gone.txt")
    );

    // Aliased asset root itself strips to an empty relative path.
    assert_eq!(
        strip_asset_dir(&canonical_asset_dir, &alias_asset_dir).unwrap(),
        Path::new("")
    );

    // Symlink escape inside assets pointing outside is rejected.
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let escape = canonical_asset_dir.join("escape");
    std::os::unix::fs::symlink(&outside, &escape).unwrap();
    let escaped = alias_asset_dir.join("escape/gone.txt");
    assert!(matches!(
        strip_asset_dir(&canonical_asset_dir, &escaped),
        Err(AssetRegistryError::InvalidImportSourcePath { .. })
    ));

    // Sibling path outside assets via aliased parent is rejected.
    let outside_sibling = alias_parent.join("project/other.txt");
    assert!(matches!(
        strip_asset_dir(&canonical_asset_dir, &outside_sibling),
        Err(AssetRegistryError::InvalidImportSourcePath { .. })
    ));

    // Non-normalized path through alias is still rejected.
    let unnormalized = alias_asset_dir.join("sub/../kept.txt");
    assert!(matches!(
        strip_asset_dir(&canonical_asset_dir, &unnormalized),
        Err(AssetRegistryError::InvalidImportSourcePath { .. })
    ));
}

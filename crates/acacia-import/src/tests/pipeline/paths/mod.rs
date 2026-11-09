use super::*;
use acacia_asset::AssetRegistry;

#[test]
fn asset_path_lookup_contains_only_canonical_project_keys() {
    let source_id = AssetId::new();
    let sprite_id = AssetId::subasset(source_id, "sprite/idle_down_0");
    let registry = AssetRegistry::from_toml(&format!(
        r#"
schema = 1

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
    let error =
        canonical_project_relative_path(Path::new(r"nested\asset.txt"), full_path, "import source")
            .expect_err("Unix backslash name must not alias a path separator");
    assert!(error.to_string().contains("contains a backslash"));
}

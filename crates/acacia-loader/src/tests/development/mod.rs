use acacia_core::PackCompression;

use super::*;
use crate::catalog::Catalog;

#[test]
fn development_catalog_register_and_resolve_id() {
    let mut catalog = DevelopmentCatalog::new();
    let id = AssetId::new();
    catalog.register(id, "acacia.mesh.mesh", "mesh_cache.bin", None);

    let entry = catalog.resolve_id(id).expect("should resolve");
    assert_eq!(entry.type_name, "acacia.mesh.mesh");
}

#[test]
fn development_catalog_resolve_key() {
    let mut catalog = DevelopmentCatalog::new();
    let id = AssetId::new();
    catalog.register(id, "acacia.image.texture", "tex.bin", Some("textures/hero.png"));

    let entry = catalog.resolve_key("textures/hero.png").expect("should resolve");
    assert_eq!(entry.asset_id, id);
}

#[test]
fn development_catalog_missing_returns_none() {
    let catalog = DevelopmentCatalog::new();
    assert!(catalog.resolve_id(AssetId::new()).is_none());
    assert!(catalog.resolve_key("nope").is_none());
}

#[test]
fn development_catalog_group_descriptor() {
    let mut catalog = DevelopmentCatalog::new();
    let id = AssetId::new();
    catalog.register(id, "acacia.mesh.mesh", "mesh.bin", None);

    let entry = catalog.resolve_id(id).unwrap();
    let group = catalog.group_descriptor(entry.content_group).expect("should resolve");
    assert_eq!(group.file, "mesh.bin");
}

#[test]
fn development_catalog_all_entries_returns_registered_entries() {
    let mut catalog = DevelopmentCatalog::new();
    assert!(catalog.all_entries().is_empty());

    let first = AssetId::new();
    let second = AssetId::new();
    catalog.register(first, "acacia.mesh.mesh", "first.bin", None);
    catalog.register(second, "acacia.image.texture", "second.bin", Some("textures/a.png"));

    let entries = catalog.all_entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].asset_id, first);
    assert_eq!(entries[1].asset_id, second);
}

#[test]
fn development_provider_reads_cache_file() {
    let cache_dir = std::env::temp_dir().join(format!("acacia-development-test-{}", std::process::id()));
    std::fs::create_dir_all(&cache_dir).unwrap();

    let test_file = cache_dir.join("test_asset.bin");
    std::fs::write(&test_file, b"test data").unwrap();

    let provider = DevelopmentProvider::new(&cache_dir);
    let group = GroupDescriptor {
        id: GroupId(0),
        file: "test_asset.bin".to_string(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let entry = CatalogEntry {
        asset_id: AssetId::new(),
        type_name: "Test".to_string(),
        content_group: GroupId(0),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: vec![],
        keys: vec![],
        labels: vec![],
    };

    assert!(provider.can_serve(&group, &entry));
    let data = provider.fetch(&group, &entry).expect("should read");
    assert_eq!(data, b"test data");

    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn development_provider_missing_file_returns_error() {
    let provider = DevelopmentProvider::new("/nonexistent/path");
    let group = GroupDescriptor {
        id: GroupId(0),
        file: "missing.bin".to_string(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let entry = CatalogEntry {
        asset_id: AssetId::new(),
        type_name: "Test".to_string(),
        content_group: GroupId(0),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: vec![],
        keys: vec![],
        labels: vec![],
    };

    assert!(
        !provider.can_serve(&group, &entry),
        "the provider claimed a cache file it does not have"
    );
    let result = provider.fetch(&group, &entry);
    assert!(result.is_err());
}

#[test]
fn development_provider_rejects_parent_cache_path() {
    let cache_dir = std::env::temp_dir().join(format!("acacia-development-path-{}", std::process::id()));
    std::fs::create_dir_all(&cache_dir).unwrap();

    let provider = DevelopmentProvider::new(&cache_dir);
    let group = GroupDescriptor {
        id: GroupId(0),
        file: "../outside.bin".to_string(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let entry = CatalogEntry {
        asset_id: AssetId::new(),
        type_name: "Test".to_string(),
        content_group: GroupId(0),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: vec![],
        keys: vec![],
        labels: vec![],
    };

    let result = provider.fetch(&group, &entry);
    assert!(matches!(result, Err(AssetError::Provider(_))));

    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn development_provider_rejects_symlink_escape() {
    #[cfg(unix)]
    {
        let base = std::env::temp_dir().join(format!(
            "acacia-development-symlink-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cache_dir = base.join("cache");
        let outside = base.join("outside");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("asset.bin"), b"data").unwrap();
        std::os::unix::fs::symlink(&outside, cache_dir.join("link")).unwrap();

        let provider = DevelopmentProvider::new(&cache_dir);
        let group = GroupDescriptor {
            id: GroupId(0),
            file: "link/asset.bin".to_string(),
            compression: PackCompression::None,
            always_loaded: false,
        };
        let entry = CatalogEntry {
            asset_id: AssetId::new(),
            type_name: "Test".to_string(),
            content_group: GroupId(0),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: vec![],
            keys: vec![],
            labels: vec![],
        };

        let result = provider.fetch(&group, &entry);
        assert!(matches!(result, Err(AssetError::Provider(_))));

        let _ = std::fs::remove_dir_all(&base);
    }
}

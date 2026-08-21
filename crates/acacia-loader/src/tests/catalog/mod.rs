#[cfg(test)]
mod tests {
    use super::*;

    fn sample_toml() -> String {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        format!(
            r#"
schema = 1

[[groups]]
id = 1
file = "group_0.bin"
compression = "lz4"

[[entries]]
asset_id = "{id1}"
type_name = "acacia.mesh.mesh"
content_group = 1
offset = 0
compressed_size = 1024
uncompressed_size = 2048
dependencies = ["{id2}"]
keys = ["project://assets/meshes/hero.mesh"]
labels = ["level_1"]

[[entries]]
asset_id = "{id2}"
type_name = "acacia.image.texture"
content_group = 1
offset = 1024
compressed_size = 512
uncompressed_size = 512
keys = ["project://assets/textures/hero.png"]
labels = ["level_1", "level_2"]
"#,
        )
    }

    #[test]
    fn toml_catalog_parse() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        assert_eq!(catalog.entries.len(), 2);
        assert_eq!(catalog.groups.len(), 1);
    }

    #[test]
    fn toml_catalog_resolve_id() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let first_id = catalog.entries[0].asset_id;
        let entry = catalog.resolve_id(first_id).expect("should resolve");
        assert_eq!(entry.type_name, "acacia.mesh.mesh");
    }

    #[test]
    fn toml_catalog_resolve_key() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let entry = catalog
            .resolve_key("project://assets/meshes/hero.mesh")
            .expect("should resolve");
        assert_eq!(entry.type_name, "acacia.mesh.mesh");
    }

    #[test]
    fn toml_catalog_resolve_label() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let entries = catalog.resolve_label("level_1");
        assert_eq!(entries.len(), 2);
        let entries = catalog.resolve_label("level_2");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].type_name, "acacia.image.texture");
    }

    #[test]
    fn toml_catalog_group_descriptor() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let desc = catalog
            .group_descriptor(GroupId(1))
            .expect("should resolve");
        assert_eq!(desc.file, "group_0.bin");
        assert_eq!(desc.compression, Compression::Lz4);
    }

    #[test]
    fn toml_catalog_missing_returns_none() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        assert!(catalog.resolve_id(AssetId::NIL).is_none());
        assert!(catalog.resolve_key("nonexistent").is_none());
        assert!(catalog.resolve_label("nonexistent").is_empty());
        assert!(catalog.group_descriptor(GroupId(999)).is_none());
    }

    #[test]
    fn catalog_entry_serde_round_trip() {
        let entry = CatalogEntry {
            asset_id: AssetId::new(),
            type_name: "acacia.mesh.mesh".to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 100,
            uncompressed_size: 200,
            dependencies: vec![AssetId::new()],
            keys: vec!["builtin://test/key".to_string()],
            labels: vec!["label".to_string()],
        };
        let s = toml::to_string(&entry).expect("serialize failed");
        let back: CatalogEntry = toml::from_str(&s).expect("deserialize failed");
        assert_eq!(entry, back);
    }

    #[test]
    fn group_descriptor_serde_round_trip() {
        let desc = GroupDescriptor {
            id: GroupId(5),
            file: "data.bin".to_string(),
            compression: Compression::Zstd,
            always_loaded: false,
        };
        let s = toml::to_string(&desc).expect("serialize failed");
        let back: GroupDescriptor = toml::from_str(&s).expect("deserialize failed");
        assert_eq!(desc, back);
    }

    #[test]
    fn composable_catalog_override() {
        let id = AssetId::new();
        let toml1 = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{id}"
type_name = "BaseMesh"
content_group = 1
offset = 0
compressed_size = 100
uncompressed_size = 200
keys = ["project://assets/hero"]
"#,
        );
        let toml2 = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{id}"
type_name = "OverrideMesh"
content_group = 2
offset = 0
compressed_size = 150
uncompressed_size = 300
keys = ["project://assets/hero"]
"#,
        );

        let c1 = TomlCatalog::from_toml(&toml1).unwrap();
        let c2 = TomlCatalog::from_toml(&toml2).unwrap();

        let mut composable = ComposableCatalog::new();
        composable.add(Box::new(c1));
        composable.add(Box::new(c2));

        let entry = composable.resolve_id(id).expect("should resolve");
        assert_eq!(
            entry.type_name,
            "OverrideMesh",
            "later catalog should override"
        );

        let entry = composable
            .resolve_key("project://assets/hero")
            .expect("should resolve");
        assert_eq!(entry.type_name, "OverrideMesh");
    }

    #[test]
    fn composable_catalog_empty() {
        let composable = ComposableCatalog::new();
        assert!(composable.resolve_id(AssetId::new()).is_none());
    }

    #[test]
    fn compression_serde_round_trip() {
        for c in [Compression::None, Compression::Lz4, Compression::Zstd] {
            #[derive(Serialize, Deserialize, PartialEq, Debug)]
            struct Wrapper {
                c: Compression,
            }
            let w = Wrapper { c };
            let s = toml::to_string(&w).unwrap();
            let back: Wrapper = toml::from_str(&s).unwrap();
            assert_eq!(w, back);
        }
    }

    #[test]
    fn toml_catalog_all_entries() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        assert_eq!(catalog.all_entries().len(), 2);
    }

    #[test]
    fn toml_catalog_rejects_duplicate_asset_ids() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{id}"
type_name = "acacia.mesh.mesh"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/mesh"]

[[entries]]
asset_id = "{id}"
type_name = "acacia.image.texture"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/texture"]
"#,
        );

        let err = match TomlCatalog::from_toml(&toml_str) {
            Ok(_) => panic!("duplicate asset_id should be rejected"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("duplicate asset_id"));
    }

    #[test]
    fn toml_catalog_rejects_duplicate_keys() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let toml_str = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{id1}"
type_name = "acacia.mesh.mesh"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/shared"]

[[entries]]
asset_id = "{id2}"
type_name = "acacia.image.texture"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/shared"]
"#,
        );

        let err = match TomlCatalog::from_toml(&toml_str) {
            Ok(_) => panic!("duplicate catalog key should be rejected"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("duplicate catalog key"));
    }

    #[test]
    fn toml_catalog_resolves_only_exact_canonical_key() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{id}"
type_name = "acacia.image.texture"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["project://assets/ui/crosshair.png"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");

        // Verbatim stored key still resolves.
        assert_eq!(
            catalog
                .resolve_key("project://assets/ui/crosshair.png")
                .expect("verbatim should resolve")
                .asset_id,
            id
        );
        assert!(catalog.resolve_key("ui/crosshair.png").is_none());
    }

    #[test]
    fn toml_catalog_rejects_noncanonical_keys() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{id}"
type_name = "acacia.image.texture"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["assets/ui/crosshair.png"]
"#,
        );
        assert!(TomlCatalog::from_toml(&toml_str).is_err());
    }

    #[test]
    fn toml_catalog_rejects_duplicate_group_ids() {
        let toml_str = r#"
schema = 1

[[groups]]
id = 1
file = "a.bin"
compression = "none"

[[groups]]
id = 1
file = "b.bin"
compression = "none"
"#;

        let err = match TomlCatalog::from_toml(toml_str) {
            Ok(_) => panic!("duplicate group id should be rejected"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("duplicate group id"));
    }
}

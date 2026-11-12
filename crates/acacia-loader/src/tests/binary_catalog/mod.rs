use super::*;
use crate::catalog::TomlCatalog;

fn make_entries_and_groups() -> (Vec<CatalogEntry>, Vec<GroupDescriptor>) {
    let id1 = AssetId::new();
    let id2 = AssetId::new();

    let entries = vec![
        CatalogEntry {
            asset_id: id1,
            type_name: "acacia.mesh.mesh".to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 1024,
            uncompressed_size: 2048,
            dependencies: vec![id2],
            keys: vec!["project://meshes/hero.mesh".to_string()],
            labels: vec!["level_1".to_string()],
        },
        CatalogEntry {
            asset_id: id2,
            type_name: "acacia.image.texture".to_string(),
            content_group: GroupId(1),
            offset: 1024,
            compressed_size: 512,
            uncompressed_size: 512,
            dependencies: vec![],
            keys: vec!["project://textures/hero.png".to_string()],
            labels: vec!["level_1".to_string(), "level_2".to_string()],
        },
    ];

    let groups = vec![GroupDescriptor {
        id: GroupId(1),
        file: "group_0.bin".to_string(),
        compression: Compression::Lz4,
        always_loaded: false,
    }];

    (entries, groups)
}

#[test]
fn write_read_round_trip() {
    let (entries, groups) = make_entries_and_groups();
    let bytes = BinaryCatalog::encode(&entries, &groups).unwrap();
    let catalog = BinaryCatalog::from_bytes(&bytes).expect("from_bytes failed");

    assert_eq!(catalog.all_entries().len(), entries.len());
    for original in &entries {
        let found = catalog
            .resolve_id(original.asset_id)
            .expect("entry not found by id");
        assert_eq!(found.type_name, original.type_name);
        assert_eq!(found.offset, original.offset);
        assert_eq!(found.compressed_size, original.compressed_size);
        assert_eq!(found.uncompressed_size, original.uncompressed_size);
        assert_eq!(found.dependencies, original.dependencies);
        assert_eq!(found.keys, original.keys);
        assert_eq!(found.labels, original.labels);
    }
    let desc = catalog
        .group_descriptor(GroupId(1))
        .expect("group not found");
    assert_eq!(desc.file, "group_0.bin");
    assert_eq!(desc.compression, Compression::Lz4);
}

#[test]
fn resolve_functions_work_after_parse() {
    let (entries, groups) = make_entries_and_groups();
    let bytes = BinaryCatalog::encode(&entries, &groups).unwrap();
    let catalog = BinaryCatalog::from_bytes(&bytes).expect("from_bytes failed");

    let by_key = catalog
        .resolve_key("project://meshes/hero.mesh")
        .expect("key not found");
    assert_eq!(by_key.type_name, "acacia.mesh.mesh");

    let by_label = catalog.resolve_label("level_1");
    assert_eq!(by_label.len(), 2);

    let by_label2 = catalog.resolve_label("level_2");
    assert_eq!(by_label2.len(), 1);
    assert_eq!(by_label2[0].type_name, "acacia.image.texture");

    assert!(catalog.resolve_key("nonexistent").is_none());
    assert!(catalog.resolve_label("nonexistent").is_empty());
    assert!(catalog.resolve_id(AssetId::NIL).is_none());
}

#[test]
fn wrong_magic_returns_error() {
    let mut bytes = BinaryCatalog::encode(&[], &[]).unwrap();
    bytes[0] = b'X';
    let result = BinaryCatalog::from_bytes(&bytes);
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(msg.contains("magic"));
}

#[test]
fn binary_and_toml_catalog_agree() {
    let (entries, groups) = make_entries_and_groups();

    let bytes = BinaryCatalog::encode(&entries, &groups).unwrap();
    let binary = BinaryCatalog::from_bytes(&bytes).expect("from_bytes failed");

    let toml_str = {
        let mut s = String::from("schema = 1\n\n");
        for g in &groups {
            let comp = match g.compression {
                Compression::None => "none",
                Compression::Lz4 => "lz4",
                Compression::Zstd => "zstd",
            };
            s.push_str(&format!(
                "[[groups]]\nid = {}\nfile = {:?}\ncompression = {:?}\n\n",
                g.id.0, g.file, comp
            ));
        }
        for e in &entries {
            s.push_str(&format!(
                    "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = {}\noffset = {}\ncompressed_size = {}\nuncompressed_size = {}\n",
                    e.asset_id,
                    e.type_name,
                    e.content_group.0,
                    e.offset,
                    e.compressed_size,
                    e.uncompressed_size,
                ));
            if !e.dependencies.is_empty() {
                let deps: Vec<String> = e
                    .dependencies
                    .iter()
                    .map(|d| format!("\"{}\"", d))
                    .collect();
                s.push_str(&format!("dependencies = [{}]\n", deps.join(", ")));
            }
            if !e.keys.is_empty() {
                let ks: Vec<String> = e.keys.iter().map(|k| format!("\"{}\"", k)).collect();
                s.push_str(&format!("keys = [{}]\n", ks.join(", ")));
            }
            if !e.labels.is_empty() {
                let ls: Vec<String> = e.labels.iter().map(|l| format!("\"{}\"", l)).collect();
                s.push_str(&format!("labels = [{}]\n", ls.join(", ")));
            }
            s.push('\n');
        }
        s
    };

    let toml_catalog = TomlCatalog::from_toml(&toml_str).expect("toml parse failed");

    for entry in &entries {
        let b = binary
            .resolve_id(entry.asset_id)
            .expect("binary: id not found");
        let t = toml_catalog
            .resolve_id(entry.asset_id)
            .expect("toml: id not found");
        assert_eq!(b.type_name, t.type_name);
        assert_eq!(b.offset, t.offset);
        assert_eq!(b.compressed_size, t.compressed_size);
    }

    assert_eq!(
        binary
            .resolve_key("project://meshes/hero.mesh")
            .map(|e| &e.type_name),
        toml_catalog
            .resolve_key("project://meshes/hero.mesh")
            .map(|e| &e.type_name),
    );

    assert_eq!(
        binary.resolve_label("level_1").len(),
        toml_catalog.resolve_label("level_1").len(),
    );
}

#[test]
fn from_bytes_rejects_duplicate_asset_ids() {
    let (mut entries, groups) = make_entries_and_groups();
    entries[1].asset_id = entries[0].asset_id;

    let bytes = BinaryCatalog::encode(&entries, &groups).unwrap();
    let err = BinaryCatalog::from_bytes(&bytes).expect_err("duplicate id should fail");

    assert!(err.to_string().contains("duplicate asset_id"));
}

#[test]
fn from_bytes_rejects_duplicate_keys() {
    let (mut entries, groups) = make_entries_and_groups();
    entries[1].keys = entries[0].keys.clone();

    let bytes = BinaryCatalog::encode(&entries, &groups).unwrap();
    let err = BinaryCatalog::from_bytes(&bytes).expect_err("duplicate key should fail");

    assert!(err.to_string().contains("duplicate key"));
}

#[test]
fn from_bytes_rejects_duplicate_group_ids() {
    let (entries, mut groups) = make_entries_and_groups();
    groups.push(GroupDescriptor {
        id: groups[0].id,
        file: "other.bin".to_string(),
        compression: Compression::None,
        always_loaded: false,
    });

    let bytes = BinaryCatalog::encode(&entries, &groups).unwrap();
    let err = BinaryCatalog::from_bytes(&bytes).expect_err("duplicate group should fail");

    assert!(err.to_string().contains("duplicate group id"));
}

#[test]
fn encode_rejects_a_label_count_past_its_u16_prefix() {
    let (mut entries, groups) = make_entries_and_groups();
    entries[0].labels = vec![String::new(); u16::MAX as usize + 1];
    let err = BinaryCatalog::encode(&entries, &groups).expect_err("label count must not wrap");
    assert!(matches!(
        err,
        acacia_binary::BinaryError::Length {
            what: "catalog label count",
            ..
        }
    ));
}

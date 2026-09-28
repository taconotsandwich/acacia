#[cfg(test)]
mod tests {
    #[cfg(feature = "node-references")]
    use alloc::collections::BTreeMap;

    use super::*;
    use crate::file::NodeSettings;

    pub(super) fn make_test_tree() -> NodeFile {
        let node_file_id = Uuid::parse_str("aaaaaaaa-0000-0000-0000-000000000001").unwrap();
        let root_id = Uuid::parse_str("bbbbbbbb-0000-0000-0000-000000000001").unwrap();
        let child_id = Uuid::parse_str("cccccccc-0000-0000-0000-000000000002").unwrap();

        let mut components = acacia_binary::Table::new();
        let mut speed = acacia_binary::Table::new();
        speed.insert("value".to_string(), acacia_binary::Value::Float(5.0));
        components.insert("Speed".to_string(), acacia_binary::Value::Table(speed));

        NodeFile {
            header: NodeHeader {
                id: node_file_id,
                name: "TestTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                NodeData {
                    id: root_id,
                    name: "Root".into(),
                    order: 0,
                    parent: None,
                    #[cfg(feature = "dimension-3d")]
                    dimension: Some("3d".into()),
                    #[cfg(not(feature = "dimension-3d"))]
                    dimension: Some("general".into()),
                    #[cfg(feature = "dimension-3d")]
                    transform_3d: Some(TransformData3D {
                        position: [1.0, 2.0, 3.0],
                        rotation: [0.0, 0.0, 0.0, 1.0],
                        scale: [1.0, 1.0, 1.0],
                    }),
                    #[cfg(feature = "dimension-2d")]
                    transform_2d: None,
                    components: components.clone(),
                    scripts: acacia_binary::Table::new(),
                    refs: SerializedReferenceTable::new(),
                    instance: None,
                    overrides: None,
                },
                NodeData {
                    id: child_id,
                    name: "Child".into(),
                    order: 10,
                    parent: Some(root_id),
                    #[cfg(feature = "dimension-3d")]
                    dimension: Some("3d".into()),
                    #[cfg(not(feature = "dimension-3d"))]
                    dimension: Some("general".into()),
                    #[cfg(feature = "dimension-3d")]
                    transform_3d: Some(TransformData3D::default()),
                    #[cfg(feature = "dimension-2d")]
                    transform_2d: None,
                    components: acacia_binary::Table::new(),
                    scripts: acacia_binary::Table::new(),
                    refs: SerializedReferenceTable::new(),
                    instance: None,
                    overrides: None,
                },
            ],
        }
    }

    #[cfg(feature = "node-references")]
    fn reference_fixture() -> SerializedReferenceTable {
        let mut refs = SerializedReferenceTable::new();
        let mut first_fixed = Vec::new();
        first_fixed.extend_from_slice(&2u64.to_le_bytes());
        first_fixed.extend_from_slice(&2u64.to_le_bytes());
        first_fixed.extend_from_slice(&0u64.to_le_bytes());
        let mut first_dynamic = BTreeMap::new();
        first_dynamic.insert("Next".to_string(), 2u64.to_le_bytes().to_vec());
        refs.insert(
            1,
            SerializedReferenceEntry::new(0xfedc_ba98_7654_3210, first_fixed, first_dynamic)
                .unwrap(),
        )
        .unwrap();
        refs.insert(
            2,
            SerializedReferenceEntry::new(0x1234, 1u64.to_le_bytes().to_vec(), BTreeMap::new())
                .unwrap(),
        )
        .unwrap();
        refs
    }

    #[cfg(feature = "node-references")]
    fn append_raw_reference_entry(
        data: &mut Vec<u8>,
        rid: u64,
        type_id: u64,
        fixed: &[u8],
        dynamic: &[(&str, &[u8])],
    ) {
        data.extend_from_slice(&rid.to_le_bytes());
        data.extend_from_slice(&type_id.to_le_bytes());
        data.extend_from_slice(&(fixed.len() as u32).to_le_bytes());
        data.extend_from_slice(&(dynamic.len() as u32).to_le_bytes());
        data.extend_from_slice(fixed);
        for (name, bytes) in dynamic {
            data.extend_from_slice(&(name.len() as u32).to_le_bytes());
            data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            data.extend_from_slice(name.as_bytes());
            data.extend_from_slice(bytes);
        }
    }

    #[test]
    fn write_read_round_trip() {
        let tree = make_test_tree();
        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[cfg(feature = "node-references")]
    #[test]
    fn reference_table_round_trips_null_sharing_cycles_and_is_deterministic() {
        let mut tree = make_test_tree();
        tree.nodes[0].refs = reference_fixture();
        let first = write_binary(&tree).unwrap();
        let second = write_binary(&tree).unwrap();
        assert_eq!(first, second);
        assert_eq!(read_binary(&first).unwrap(), tree);
        assert_eq!(u32::from_le_bytes(first[4..8].try_into().unwrap()), 2);
    }

    #[cfg(feature = "node-references")]
    #[test]
    fn reference_blob_rejects_duplicate_unsorted_invalid_and_trailing_records() {
        let mut duplicate = 2u32.to_le_bytes().to_vec();
        append_raw_reference_entry(&mut duplicate, 1, 10, &[], &[]);
        append_raw_reference_entry(&mut duplicate, 1, 11, &[], &[]);
        assert!(decode_reference_table(&duplicate).is_err());

        let mut unsorted = 2u32.to_le_bytes().to_vec();
        append_raw_reference_entry(&mut unsorted, 2, 10, &[], &[]);
        append_raw_reference_entry(&mut unsorted, 1, 11, &[], &[]);
        assert!(decode_reference_table(&unsorted).is_err());

        for (rid, type_id) in [(0, 1), (MAX_SERIALIZED_REFERENCE_ID + 1, 1), (1, 0)] {
            let mut invalid = 1u32.to_le_bytes().to_vec();
            append_raw_reference_entry(&mut invalid, rid, type_id, &[], &[]);
            assert!(decode_reference_table(&invalid).is_err());
        }

        let mut duplicate_dynamic = 1u32.to_le_bytes().to_vec();
        append_raw_reference_entry(
            &mut duplicate_dynamic,
            1,
            10,
            &[],
            &[("Same", &[1]), ("Same", &[2])],
        );
        assert!(decode_reference_table(&duplicate_dynamic).is_err());

        let mut trailing = 1u32.to_le_bytes().to_vec();
        append_raw_reference_entry(&mut trailing, 1, 10, &[], &[]);
        trailing.push(0);
        assert!(decode_reference_table(&trailing).is_err());
        trailing.pop();
        trailing.pop();
        assert!(decode_reference_table(&trailing).is_err());

        let mut truncated_type = 1u32.to_le_bytes().to_vec();
        truncated_type.extend_from_slice(&7u64.to_le_bytes());
        let error = decode_reference_table(&truncated_type)
            .unwrap_err()
            .to_string();
        assert!(error.contains("byte 12: truncated reference RID 7 type ID"));

        let mut truncated_dynamic = 1u32.to_le_bytes().to_vec();
        append_raw_reference_entry(&mut truncated_dynamic, 7, 10, &[], &[("x", &[])]);
        truncated_dynamic.truncate(28);
        let error = decode_reference_table(&truncated_dynamic)
            .unwrap_err()
            .to_string();
        assert!(error.contains("byte 28: truncated reference RID 7 dynamic field 0 name length"));
    }

    #[test]
    fn rejects_trailing_file_bytes() {
        let mut data = write_binary(&make_test_tree()).unwrap();
        data.push(0);
        assert!(read_binary(&data).is_err());
    }

    #[test]
    fn binary_header_magic_identifies_the_file() {
        let tree = make_test_tree();
        let data = write_binary(&tree).unwrap();
        assert_eq!(&data[0..4], b"ACND");
    }

    #[test]
    fn binary_node_count_matches() {
        let tree = make_test_tree();
        let data = write_binary(&tree).unwrap();
        let node_count = u32::from_le_bytes(data[4..8].try_into().unwrap());
        assert_eq!(node_count, 2);
    }

    fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        if needle.is_empty() {
            return Some(0);
        }
        haystack.windows(needle.len()).position(|w| w == needle)
    }

    /// All script kinds use the same binary-value scripts table. Neither field
    /// table appears as authored text, and mixed Rust/C# scripts round-trip.
    #[test]
    fn scripts_use_one_binary_representation_and_round_trip() {
        let mut tree = make_test_tree();
        let mut native_fields = acacia_binary::Table::new();
        native_fields.insert("hp".to_string(), acacia_binary::Value::Integer(3));
        let mut managed_fields = acacia_binary::Table::new();
        managed_fields.insert(
            "color".to_string(),
            acacia_binary::Value::String("red".to_string()),
        );
        let mut scripts = acacia_binary::Table::new();
        scripts.insert(
            "game::Enemy".to_string(),
            acacia_binary::Value::Table(native_fields),
        );
        scripts.insert(
            "MyGame.Boss".to_string(),
            acacia_binary::Value::Table(managed_fields.clone()),
        );
        tree.nodes[0].scripts = scripts;

        let data = write_binary(&tree).unwrap();
        // Neither script kind carries authored TOML text.
        let managed_toml = toml::to_string(&managed_fields).unwrap();
        assert!(
            find_subslice(&data, managed_toml.as_bytes()).is_none(),
            "packed managed fields must not carry TOML text"
        );
        assert!(find_subslice(&data, b"color = \"red\"").is_none());
        assert!(find_subslice(&data, b"hp = 3").is_none());

        let restored = read_binary(&data).unwrap();
        assert_eq!(restored.nodes[0].scripts, tree.nodes[0].scripts);
    }

    #[test]
    fn empty_node_round_trip() {
        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("11111111-0000-0000-0000-000000000000").unwrap(),
                name: "Empty".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![],
        };
        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[test]
    fn node_with_instance_and_overrides_round_trip() {
        let root_id = Uuid::parse_str("dddddddd-0000-0000-0000-000000000001").unwrap();
        let mut overrides = acacia_binary::Table::new();
        overrides.insert(
            "schema".to_string(),
            acacia_binary::Value::Integer(crate::node_instance::OVERRIDE_SCHEMA),
        );
        overrides.insert(
            "color".to_string(),
            acacia_binary::Value::String("red".to_string()),
        );

        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("dddddddd-0000-0000-0000-000000000000").unwrap(),
                name: "InstanceTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "NodeAssetRoot".into(),
                order: 0,
                parent: None,
                #[cfg(feature = "dimension-3d")]
                dimension: Some("3d".into()),
                #[cfg(not(feature = "dimension-3d"))]
                dimension: Some("general".into()),
                #[cfg(feature = "dimension-3d")]
                transform_3d: Some(TransformData3D::default()),
                #[cfg(feature = "dimension-2d")]
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: SerializedReferenceTable::new(),
                instance: Some("node_assets/enemy.acacia".into()),
                overrides: Some(overrides),
            }],
        };

        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[test]
    fn node_with_scripts_round_trip() {
        let root_id = Uuid::parse_str("eeeeeeee-0000-0000-0000-000000000001").unwrap();
        let mut scripts = acacia_binary::Table::new();
        let mut enemy_ai = acacia_binary::Table::new();
        enemy_ai.insert("speed".to_string(), acacia_binary::Value::Float(3.0));
        enemy_ai.insert("aggro_range".to_string(), acacia_binary::Value::Float(10.0));
        scripts.insert("EnemyAI".to_string(), acacia_binary::Value::Table(enemy_ai));

        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("eeeeeeee-0000-0000-0000-000000000000").unwrap(),
                name: "ScriptTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "ScriptedNode".into(),
                order: 0,
                parent: None,
                #[cfg(feature = "dimension-3d")]
                dimension: Some("3d".into()),
                #[cfg(not(feature = "dimension-3d"))]
                dimension: Some("general".into()),
                #[cfg(feature = "dimension-3d")]
                transform_3d: Some(TransformData3D::default()),
                #[cfg(feature = "dimension-2d")]
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts,
                refs: SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            }],
        };

        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[cfg(feature = "dimension-2d")]
    #[test]
    fn node_with_2d_transform_round_trip() {
        let root_id = Uuid::parse_str("99999999-0000-0000-0000-000000000001").unwrap();
        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("99999999-0000-0000-0000-000000000000").unwrap(),
                name: "TwoDTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "SpriteRoot".into(),
                order: 0,
                parent: None,
                dimension: Some("2d".into()),
                #[cfg(feature = "dimension-3d")]
                transform_3d: None,
                #[cfg(feature = "dimension-2d")]
                transform_2d: Some(TransformData2D {
                    position: [12.0, -4.0],
                    rotation: 0.5,
                    scale: [2.0, 3.0],
                }),
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            }],
        };

        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(tree, restored);
    }

    #[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
    #[test]
    fn node_with_both_2d_and_3d_transform_rejected() {
        let root_id = Uuid::parse_str("88888888-0000-0000-0000-000000000001").unwrap();
        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("88888888-0000-0000-0000-000000000000").unwrap(),
                name: "InvalidTwoDTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "BadSpriteRoot".into(),
                order: 0,
                parent: None,
                dimension: Some("3d".into()),
                #[cfg(feature = "dimension-3d")]
                transform_3d: Some(TransformData3D {
                    position: [1.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
                #[cfg(feature = "dimension-2d")]
                transform_2d: Some(TransformData2D::default()),
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            }],
        };

        let error = write_binary(&tree).expect_err("ambiguous transform payload must be rejected");
        assert!(matches!(error, NodeError::BinarySer(_)));
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn transformless_3d_node_preserves_dimension() {
        // Regression: a node authored `dimension = "3d"` with NO transform table
        // (exactly what `acacia new` scaffolds for its `Root`) must round-trip
        // through pack/unpack with its authored dimension intact. Deriving the
        // dimension from the transform payload turns this into "general", which
        // then fails to load with a dimension-hierarchy violation against its 3D
        // children.
        let root_id = Uuid::parse_str("77777777-0000-0000-0000-000000000001").unwrap();
        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("77777777-0000-0000-0000-000000000000").unwrap(),
                name: "TransformlessRoot".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "Root".into(),
                order: 0,
                parent: None,
                dimension: Some("3d".into()),
                #[cfg(feature = "dimension-3d")]
                transform_3d: None,
                #[cfg(feature = "dimension-2d")]
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            }],
        };

        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(
            restored.nodes[0].dimension.as_deref(),
            Some("3d"),
            "transformless 3D node lost its authored dimension across pack/unpack"
        );
        assert_eq!(tree, restored);
    }

    /// Build a single-root, transformless tree with the given dimension marker,
    /// for exercising dimension preservation across pack/unpack.
    fn single_root_tree(dimension: &str) -> NodeFile {
        let root_id = Uuid::parse_str("66666666-0000-0000-0000-000000000001").unwrap();
        NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("66666666-0000-0000-0000-000000000000").unwrap(),
                name: "DimTree".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: root_id,
                name: "Root".into(),
                order: 0,
                parent: None,
                dimension: Some(dimension.into()),
                #[cfg(feature = "dimension-3d")]
                transform_3d: None,
                #[cfg(feature = "dimension-2d")]
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            }],
        }
    }

    fn assert_dimension_round_trips(tree: NodeFile, expected: &str) {
        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(restored.nodes[0].dimension.as_deref(), Some(expected));
        assert_eq!(tree, restored);
    }

    #[cfg(feature = "dimension-2d")]
    #[test]
    fn transformless_2d_node_preserves_dimension() {
        assert_dimension_round_trips(single_root_tree("2d"), "2d");
    }

    #[test]
    fn transformless_general_node_preserves_dimension() {
        assert_dimension_round_trips(single_root_tree("general"), "general");
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn transform_3d_node_preserves_dimension() {
        let mut tree = single_root_tree("3d");
        tree.nodes[0].transform_3d = Some(TransformData3D::default());
        assert_dimension_round_trips(tree, "3d");
    }

    #[cfg(feature = "dimension-2d")]
    #[test]
    fn transform_2d_node_preserves_dimension() {
        let mut tree = single_root_tree("2d");
        tree.nodes[0].transform_2d = Some(TransformData2D::default());
        assert_dimension_round_trips(tree, "2d");
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn scaffolded_3d_root_with_children_survives_round_trip() {
        // End-to-end shape of `acacia new`'s startup world: a transformless
        // `dimension = "3d"` root with 3D children carrying transforms. Before the
        // fix the root round-tripped to "general" and the tree failed to load with
        // a dimension-hierarchy violation.
        let root_id = Uuid::parse_str("55555555-0000-0000-0000-000000000001").unwrap();
        let camera_id = Uuid::parse_str("55555555-0000-0000-0000-000000000002").unwrap();
        let light_id = Uuid::parse_str("55555555-0000-0000-0000-000000000003").unwrap();
        let child = |id: Uuid, name: &str| NodeData {
            id,
            name: name.into(),
            order: 0,
            parent: Some(root_id),
            dimension: Some("3d".into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: Some(TransformData3D::default()),
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        };
        let tree = NodeFile {
            header: NodeHeader {
                id: Uuid::parse_str("55555555-0000-0000-0000-000000000000").unwrap(),
                name: "main".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![
                NodeData {
                    id: root_id,
                    name: "Root".into(),
                    order: 0,
                    parent: None,
                    #[cfg(feature = "dimension-3d")]
                    dimension: Some("3d".into()),
                    #[cfg(not(feature = "dimension-3d"))]
                    dimension: Some("general".to_string()),
                    #[cfg(feature = "dimension-3d")]
                    transform_3d: None,
                    #[cfg(feature = "dimension-2d")]
                    transform_2d: None,
                    components: acacia_binary::Table::new(),
                    scripts: acacia_binary::Table::new(),
                    refs: SerializedReferenceTable::new(),
                    instance: None,
                    overrides: None,
                },
                child(camera_id, "Camera"),
                child(light_id, "Directional Light"),
            ],
        };

        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(restored.nodes[0].dimension.as_deref(), Some("3d"));
        assert_eq!(tree, restored);
    }

    #[test]
    fn unsupported_outer_or_node_file_format_version_rejected() {
        let mut data = write_binary(&make_test_tree()).unwrap();
        data[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        let err = read_binary(&data).expect_err("unsupported pack must be rejected");
        assert!(matches!(err, NodeError::BinaryDe(_)));

        let mut tree = make_test_tree();
        tree.header.format_version = u32::MAX;
        assert!(matches!(
            write_binary(&tree),
            Err(NodeError::UnknownFormatVersion(value)) if value == u32::MAX
        ));
    }

    #[test]
    fn invalid_magic_rejected() {
        let mut data = write_binary(&make_test_tree()).unwrap();
        data[0] = b'X';
        assert!(read_binary(&data).is_err());
    }

    #[test]
    fn truncated_data_rejected() {
        let data = vec![0u8; 10]; // way too small
        assert!(read_binary(&data).is_err());
    }
}

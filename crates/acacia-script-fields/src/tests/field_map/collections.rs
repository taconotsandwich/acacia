#[test]
fn dictionary_wire_uses_ordered_row_tables_for_every_key_type() {
    let string_field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
    };
    let rows = acacia_binary::Value::Array(vec![dictionary_row(
        acacia_binary::Value::String("one".to_owned()),
        acacia_binary::Value::Integer(10),
    )]);
    let bytes = dynamic_value_to_binary(&rows, &string_field).unwrap();
    assert_eq!(
        bytes,
        vec![1, 0, 0, 0, 3, 0, 0, 0, b'o', b'n', b'e', 10, 0, 0, 0]
    );
    assert_eq!(dynamic_binary_to_value(&bytes, &string_field), Some(rows));

    let integer_field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
    };
    let rows = acacia_binary::Value::Array(vec![
        dictionary_row(acacia_binary::Value::Integer(1), acacia_binary::Value::Integer(10)),
        dictionary_row(acacia_binary::Value::Integer(2), acacia_binary::Value::Integer(20)),
    ]);
    let bytes = dynamic_value_to_binary(&rows, &integer_field).unwrap();
    assert_eq!(
        bytes,
        vec![2, 0, 0, 0, 1, 0, 0, 0, 10, 0, 0, 0, 2, 0, 0, 0, 20, 0, 0, 0,]
    );
    assert_eq!(dynamic_binary_to_value(&bytes, &integer_field), Some(rows));
}

#[test]
fn string_dictionary_null_marker_key_round_trips_without_becoming_null() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: DYNAMIC_TAG_BOOL,
        name: "Lookup".to_owned(),
    };
    let marker_entry = acacia_binary::Value::Array(vec![dictionary_row(
        acacia_binary::Value::String("__acacia_null".to_owned()),
        acacia_binary::Value::Boolean(true),
    )]);

    let bytes = dynamic_value_to_binary(&marker_entry, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 1);
    assert_eq!(dynamic_binary_to_value(&bytes, &field), Some(marker_entry));

    let rows = acacia_binary::Value::Array(vec![
        dictionary_row(
            acacia_binary::Value::String("__acacia_null".to_owned()),
            acacia_binary::Value::Boolean(true),
        ),
        dictionary_row(
            acacia_binary::Value::String("other".to_owned()),
            acacia_binary::Value::Boolean(false),
        ),
    ]);
    let bytes = dynamic_value_to_binary(&rows, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
}

#[test]
fn dictionary_duplicate_keys_keep_first_position_and_last_value() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_F32,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
    };
    let rows = acacia_binary::Value::Array(vec![
        dictionary_row(acacia_binary::Value::Float(0.0), acacia_binary::Value::Integer(10)),
        dictionary_row(acacia_binary::Value::Float(-0.0), acacia_binary::Value::Integer(20)),
        dictionary_row(acacia_binary::Value::Float(1.0), acacia_binary::Value::Integer(30)),
    ]);
    let bytes = dynamic_value_to_binary(&rows, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
    assert_eq!(f32::from_le_bytes(bytes[4..8].try_into().unwrap()), 0.0);
    assert_eq!(i32::from_le_bytes(bytes[8..12].try_into().unwrap()), 20);

    let restored = dynamic_binary_to_value(&bytes, &field).unwrap();
    let restored = restored.as_array().unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(
        restored[0]
            .as_table()
            .and_then(|row| row.get("Value"))
            .and_then(acacia_binary::Value::as_integer),
        Some(20)
    );
}

#[test]
fn hash_set_null_empty_values_strings_and_references_round_trip() {
    let integer_field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
    };
    let empty = acacia_binary::Value::Array(Vec::new());
    assert_eq!(
        dynamic_value_to_binary(&empty, &integer_field),
        Some(0i32.to_le_bytes().to_vec())
    );
    let null = dynamic_value_to_binary(&null_value(), &integer_field).unwrap();
    assert_eq!(null, (-1i32).to_le_bytes());
    assert!(is_null_value(
        &dynamic_binary_to_value(&null, &integer_field).unwrap()
    ));

    let string_field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
    };
    let strings = acacia_binary::Value::Array(vec![
        null_value(),
        acacia_binary::Value::String(String::new()),
        acacia_binary::Value::String("alpha".to_owned()),
    ]);
    let bytes = dynamic_value_to_binary(&strings, &string_field).unwrap();
    assert_eq!(dynamic_binary_to_value(&bytes, &string_field), Some(strings));

    let reference_field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Nodes".to_owned(),
    };
    let id = uuid::Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
    let references = acacia_binary::Value::Array(vec![
        acacia_binary::Value::String(id.to_string()),
        acacia_binary::Value::String(String::new()),
    ]);
    let bytes = dynamic_value_to_binary(&references, &reference_field).unwrap();
    assert_eq!(bytes.len(), 4 + 2 * 16);
    assert_eq!(
        dynamic_binary_to_value(&bytes, &reference_field),
        Some(references)
    );

    let null_reference = acacia_binary::Value::Array(vec![null_value()]);
    let bytes = dynamic_value_to_binary(&null_reference, &reference_field).unwrap();
    assert_eq!(bytes, [1i32.to_le_bytes().as_slice(), &[0; 16]].concat());
}

#[test]
fn collection_toml_rejects_invalid_references_and_multichar_chars() {
    let reference_set = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Nodes".to_owned(),
    };
    assert_eq!(
        dynamic_value_to_binary(
            &acacia_binary::Value::Array(vec![acacia_binary::Value::String("not-a-uuid".to_owned())]),
            &reference_set,
        ),
        None
    );

    let reference_dictionary = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: FIELD_TAG_NODE_REF,
        name: "NodesByName".to_owned(),
    };
    let invalid_dictionary = acacia_binary::Value::Array(vec![dictionary_row(
        acacia_binary::Value::String("target".to_owned()),
        acacia_binary::Value::String("not-a-uuid".to_owned()),
    )]);
    assert_eq!(
        dynamic_value_to_binary(&invalid_dictionary, &reference_dictionary),
        None
    );

    let char_set = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_CHAR,
        key_tag: 0,
        value_tag: 0,
        name: "Letters".to_owned(),
    };
    assert_eq!(
        dynamic_value_to_binary(
            &acacia_binary::Value::Array(vec![acacia_binary::Value::String("ab".to_owned())]),
            &char_set,
        ),
        None
    );
}

#[test]
fn hash_set_duplicate_float_values_normalize_with_managed_equality() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
    };
    let values = acacia_binary::Value::Array(vec![
        acacia_binary::Value::Float(0.0),
        acacia_binary::Value::Float(-0.0),
        acacia_binary::Value::Float(f64::NAN),
        acacia_binary::Value::Float(-f64::NAN),
    ]);
    let bytes = dynamic_value_to_binary(&values, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
    assert_eq!(
        dynamic_binary_to_value(&bytes, &field)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn dictionary_and_set_decoders_reject_malformed_payloads() {
    let dictionary = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
    };
    let set = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
    };
    assert_eq!(
        dynamic_binary_to_value(&(-2i32).to_le_bytes(), &dictionary),
        None
    );
    assert_eq!(dynamic_binary_to_value(&[0, 0, 0, 0, 1], &dictionary), None);
    assert_eq!(
        dynamic_binary_to_value(&[1, 0, 0, 0, 1, 0, 0], &dictionary),
        None
    );
    let mut null_with_trailing = (-1i32).to_le_bytes().to_vec();
    null_with_trailing.push(0);
    assert_eq!(dynamic_binary_to_value(&null_with_trailing, &set), None);
    assert_eq!(
        dynamic_binary_to_value(&[1, 0, 0, 0, 2, 0, 0, 0, b'a'], &set),
        None
    );
}

#[test]
fn dynamic_null_round_trip_uses_explicit_marker() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
    };
    let value = null_value();

    let bytes = dynamic_value_to_binary(&value, &field).unwrap();
    let restored = dynamic_binary_to_value(&bytes, &field).unwrap();

    assert!(is_null_value(&restored));
}

#[test]
fn dynamic_scalar_string_wire_format_is_length_prefixed_utf8() {
    // The woven managed string accessors encode/decode this exact wire format
    // (a little-endian Int32 length prefix, -1 for null, then UTF-8 bytes) so a
    // string written through the woven setter at runtime and a string authored
    // in a .node TOML land as identical bytes in native DynamicScriptFields. This
    // pins that shape byte-for-byte; the string cutover adds a runtime change
    // stamp but leaves this serialized format unchanged, so existing .node files
    // still load.
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "Label".to_owned(),
    };

    let value = acacia_binary::Value::String("hello".to_owned());
    let bytes = dynamic_value_to_binary(&value, &field).unwrap();
    assert_eq!(
        bytes,
        vec![5, 0, 0, 0, b'h', b'e', b'l', b'l', b'o'],
        "scalar string is a LE i32 length prefix followed by UTF-8 bytes"
    );
    let restored = dynamic_binary_to_value(&bytes, &field).unwrap();
    assert_eq!(restored.as_str(), Some("hello"));

    // An authored empty string stays a present, zero-length value (prefix 0),
    // distinct from the null marker below.
    let empty = dynamic_value_to_binary(&acacia_binary::Value::String(String::new()), &field).unwrap();
    assert_eq!(empty, vec![0, 0, 0, 0]);
    assert_eq!(
        dynamic_binary_to_value(&empty, &field).unwrap().as_str(),
        Some("")
    );

    // Null is the -1 (0xFFFFFFFF LE) prefix, matching the managed encoder.
    let null_bytes = dynamic_value_to_binary(&null_value(), &field).unwrap();
    assert_eq!(null_bytes, vec![0xFF, 0xFF, 0xFF, 0xFF]);
    assert!(is_null_value(
        &dynamic_binary_to_value(&null_bytes, &field).unwrap()
    ));
}

#[test]
fn dynamic_int_array_wire_format_is_unchanged_and_additive() {
    // Adding the reference element tags (17/18) is additive: no existing element
    // encoding changed, so an `int[]` — the shape already found in shipped .node
    // files — still serializes to the exact same `[i32 count][i32 elem]…` bytes.
    // This byte-pins that existing arrays load unchanged after the cutover.
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Array,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Scores".to_owned(),
    };
    let value = acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(7), acacia_binary::Value::Integer(8)]);

    let bytes = dynamic_value_to_binary(&value, &field).unwrap();
    assert_eq!(
        bytes,
        vec![2, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0],
        "int[] is a LE i32 count followed by LE i32 elements, unchanged by the ref-tag addition"
    );
    let restored = dynamic_binary_to_value(&bytes, &field).unwrap();
    assert_eq!(restored, value);
}

#[test]
fn null_marker_requires_exact_single_true_entry() {
    let field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Scores".to_owned(),
    };
    let mut single_false = acacia_binary::Table::new();
    single_false.insert(
        super::dynamic_field::NULL_MARKER_KEY.to_owned(),
        acacia_binary::Value::Boolean(false),
    );
    assert_eq!(
        dynamic_value_to_binary(&acacia_binary::Value::Table(single_false), &field),
        None
    );

    let mut extra_key = acacia_binary::Table::new();
    extra_key.insert(
        super::dynamic_field::NULL_MARKER_KEY.to_owned(),
        acacia_binary::Value::Boolean(true),
    );
    extra_key.insert("Extra".to_owned(), acacia_binary::Value::Integer(1));
    assert_eq!(
        dynamic_value_to_binary(&acacia_binary::Value::Table(extra_key), &field),
        None
    );
}

#[test]
fn dynamic_node_ref_array_round_trips_as_uuid_strings() {
    // A single-dimension array of node/component references serializes each
    // element as the same 16-byte UUID slot the fixed ref field uses, with an
    // empty string for the null (all-zero) element. Asset-ref element arrays share
    // this shape via FIELD_TAG_ASSET_REF.
    for element_tag in [FIELD_TAG_NODE_REF, FIELD_TAG_ASSET_REF] {
        let field = DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Array,
            element_tag,
            key_tag: 0,
            value_tag: 0,
            name: "Targets".to_owned(),
        };
        let a = uuid::Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        let b = uuid::Uuid::from_u128(0xfeed_face_dead_beef_0000_1111_2222_3333);
        let value = acacia_binary::Value::Array(vec![
            acacia_binary::Value::String(a.to_string()),
            // An empty string is the null reference; it round-trips as all-zero.
            acacia_binary::Value::String(String::new()),
            acacia_binary::Value::String(b.to_string()),
        ]);

        let bytes = dynamic_value_to_binary(&value, &field).unwrap();
        // Leading count then three fixed 16-byte slots.
        assert_eq!(bytes.len(), 4 + 3 * 16);
        assert_eq!(bytes[4..20], *a.as_bytes());
        assert_eq!(bytes[20..36], [0u8; 16]);
        assert_eq!(bytes[36..52], *b.as_bytes());

        let restored = dynamic_binary_to_value(&bytes, &field).unwrap();
        assert_eq!(restored, value);
    }
}

#[test]
fn dynamic_u64_values_above_i64_max_round_trip_as_toml_strings() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_U64,
        name: "Mask".to_owned(),
    };
    let original_value = i64::MAX as u64 + 42;
    let value = acacia_binary::Value::String(original_value.to_string());

    let bytes = dynamic_value_to_binary(&value, &field).unwrap();
    let restored = dynamic_binary_to_value(&bytes, &field).unwrap();
    let expected = original_value.to_string();

    assert_eq!(restored.as_str(), Some(expected.as_str()));
}

#[test]
fn round_trip_via_file() {
    let dir = std::env::temp_dir().join("acacia_field_map_test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("field_map.bin");

    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 42,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 0,
            name: "Score".to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v1 field-map fixture");
    let data = build_field_map_bin(std::slice::from_ref(&entry));
    std::fs::write(&path, &data).unwrap();

    let parsed = load_field_map(&path).unwrap();
    assert_eq!(parsed.script_types.len(), 1);
    assert_eq!(parsed.script_types[0], entry);

    let _ = std::fs::remove_dir_all(&dir);
}

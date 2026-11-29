    #[test]
    fn vector_dictionary_mutations_use_managed_float_equality() {
        fn vector2(x: f32, y: f32) -> Vec<u8> {
            [x, y].into_iter().flat_map(f32::to_le_bytes).collect()
        }

        fn quaternion(x: f32, y: f32, z: f32, w: f32) -> Vec<u8> {
            [x, y, z, w]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect()
        }

        let negative_zero_key = vector2(-0.0, 2.0);
        let positive_zero_key = vector2(0.0, 2.0);
        let original = quaternion(0.1, 0.2, 0.3, 0.9);
        let replacement = quaternion(9.0, 8.0, 7.0, 6.0);
        let mut payload = 1i32.to_le_bytes().to_vec();
        payload.extend_from_slice(&negative_zero_key);
        payload.extend_from_slice(&original);

        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Rotations".into(), DynamicFieldValue::binary(payload));
        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Rotations",
                    DYNAMIC_TAG_VECTOR2,
                    DYNAMIC_TAG_QUATERNION,
                    &positive_zero_key,
                    &replacement,
                    false,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Replaced
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Rotations",
                    DYNAMIC_TAG_VECTOR2,
                    DYNAMIC_TAG_QUATERNION,
                    &negative_zero_key,
                )
                .unwrap(),
            Some(replacement.clone())
        );
        assert!(fields
            .dictionary_remove(
                7,
                "Rotations",
                DYNAMIC_TAG_VECTOR2,
                DYNAMIC_TAG_QUATERNION,
                &positive_zero_key,
            )
            .unwrap());
        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Rotations",
                    DYNAMIC_TAG_VECTOR2,
                    DYNAMIC_TAG_QUATERNION,
                    &positive_zero_key,
                    &replacement,
                    true,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Inserted
        );
    }

    #[test]
    fn hash_set_uses_managed_float_and_bool_equality() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Floats".into(),
            DynamicFieldValue::binary(set_f32(&[0.0, f32::from_bits(0x7fc0_0001)])),
        );
        assert!(fields
            .hash_set_contains(7, "Floats", DYNAMIC_TAG_F32, &(-0.0f32).to_le_bytes())
            .unwrap());
        assert!(fields
            .hash_set_contains(
                7,
                "Floats",
                DYNAMIC_TAG_F32,
                &f32::from_bits(0xffc0_1234).to_le_bytes(),
            )
            .unwrap());
        let version = fields.get_version(7, "Floats").unwrap();
        assert!(!fields
            .hash_set_add(7, "Floats", DYNAMIC_TAG_F32, &(-0.0f32).to_le_bytes())
            .unwrap());
        assert_eq!(fields.get_version(7, "Floats"), Some(version));

        fields.set(
            7,
            "Flags".into(),
            DynamicFieldValue::binary(vec![1, 0, 0, 0, 2]),
        );
        assert!(fields
            .hash_set_contains(7, "Flags", DYNAMIC_TAG_BOOL, &[1])
            .unwrap());
        assert_eq!(fields.hash_set_count(7, "Flags", DYNAMIC_TAG_BOOL), Ok(1));
    }

    #[test]
    fn string_set_distinguishes_null_empty_and_text() {
        let mut bytes = 3i32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&encoded_string(None));
        bytes.extend_from_slice(&encoded_string(Some("")));
        bytes.extend_from_slice(&encoded_string(Some("acacia")));
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Tags".into(), DynamicFieldValue::binary(bytes));
        let payload_start = fields.get(7, "Tags").unwrap().bytes.as_ptr() as usize;

        assert_eq!(fields.hash_set_count(7, "Tags", DYNAMIC_TAG_STRING), Ok(3));
        let index_entries = fields.collection_indexes[&7]["Tags"].entries.as_ptr();
        assert!(fields
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_STRING, &encoded_string(None))
            .unwrap());
        assert!(fields
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_STRING, &encoded_string(Some("")))
            .unwrap());
        assert_eq!(
            fields
                .hash_set_element(7, "Tags", DYNAMIC_TAG_STRING, 2)
                .unwrap(),
            Some(encoded_string(Some("acacia")))
        );
        let element_start = fields
            .with_hash_set_element(7, "Tags", DYNAMIC_TAG_STRING, 2, |element| {
                element.unwrap().as_ptr() as usize
            })
            .unwrap();
        assert_eq!(element_start, payload_start + 12);
        assert_eq!(
            fields.collection_indexes[&7]["Tags"].entries.as_ptr(),
            index_entries
        );
        assert_eq!(
            fields.get(7, "Tags").unwrap().bytes.as_ptr() as usize,
            payload_start
        );
    }

    #[test]
    fn reference_set_uses_exact_guid_bytes() {
        let first = [1u8; 16];
        let second = [2u8; 16];
        let mut bytes = 1i32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&first);
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Nodes".into(), DynamicFieldValue::binary(bytes));

        assert!(fields
            .hash_set_contains(7, "Nodes", FIELD_TAG_NODE_REF, &first)
            .unwrap());
        assert!(!fields
            .hash_set_contains(7, "Nodes", FIELD_TAG_NODE_REF, &second)
            .unwrap());
        assert!(fields
            .hash_set_add(7, "Nodes", FIELD_TAG_NODE_REF, &second)
            .unwrap());
    }


    #[test]
    fn dictionary_operations_are_indexed_ordered_and_restamped() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10), (2, 20)])),
        );
        assert!(fields.collection_indexes.is_empty());
        let payload_start = fields.get(7, "Lookup").unwrap().bytes.as_ptr() as usize;

        assert_eq!(
            fields
                .dictionary_count(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32)
                .unwrap(),
            2
        );
        let index_entries = fields.collection_indexes[&7]["Lookup"].entries.as_ptr();
        assert_eq!(
            fields.get(7, "Lookup").unwrap().bytes.as_ptr() as usize,
            payload_start
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &2i32.to_le_bytes(),
                )
                .unwrap(),
            Some(20i32.to_le_bytes().to_vec())
        );
        assert_eq!(
            fields
                .dictionary_entry(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32, 0)
                .unwrap(),
            Some((1i32.to_le_bytes().to_vec(), 10i32.to_le_bytes().to_vec()))
        );

        let value_start = fields
            .with_dictionary_value(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &2i32.to_le_bytes(),
                |value| value.unwrap().as_ptr() as usize,
            )
            .unwrap();
        assert_eq!(value_start, payload_start + 16);
        let (key_start, first_value_start) = fields
            .with_dictionary_entry(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32, 0, |entry| {
                let (key, value) = entry.unwrap();
                (key.as_ptr() as usize, value.as_ptr() as usize)
            })
            .unwrap();
        assert_eq!(key_start, payload_start + 4);
        assert_eq!(first_value_start, payload_start + 8);
        assert_eq!(
            fields.collection_indexes[&7]["Lookup"].entries.as_ptr(),
            index_entries
        );
        assert_eq!(
            fields.get(7, "Lookup").unwrap().bytes.as_ptr() as usize,
            payload_start
        );

        let initial_version = fields.get_version(7, "Lookup").unwrap();
        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                    &99i32.to_le_bytes(),
                    true,
                )
                .unwrap(),
            DictionaryUpsertOutcome::AlreadyExists
        );
        assert_eq!(fields.get_version(7, "Lookup"), Some(initial_version));
        assert_eq!(fields.collection_indexes.len(), 1);

        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                    &99i32.to_le_bytes(),
                    false,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Replaced
        );
        let replaced_version = fields.get_version(7, "Lookup").unwrap();
        assert!(replaced_version > initial_version);
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                )
                .unwrap(),
            Some(99i32.to_le_bytes().to_vec())
        );

        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &3i32.to_le_bytes(),
                    &30i32.to_le_bytes(),
                    true,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Inserted
        );
        assert_eq!(
            fields
                .dictionary_entry(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32, 2)
                .unwrap(),
            Some((3i32.to_le_bytes().to_vec(), 30i32.to_le_bytes().to_vec()))
        );

        let before_missing_remove = fields.get_version(7, "Lookup").unwrap();
        assert!(!fields
            .dictionary_remove(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &404i32.to_le_bytes(),
            )
            .unwrap());
        assert_eq!(fields.get_version(7, "Lookup"), Some(before_missing_remove));
        assert!(fields
            .dictionary_remove(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &2i32.to_le_bytes(),
            )
            .unwrap());
        assert!(fields
            .dictionary_clear(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32)
            .unwrap());
        let cleared_version = fields.get_version(7, "Lookup").unwrap();
        assert!(!fields
            .dictionary_clear(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32)
            .unwrap());
        assert_eq!(fields.get_version(7, "Lookup"), Some(cleared_version));
    }


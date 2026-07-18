    #[test]
    fn set_assigns_a_nonzero_monotonic_stamp() {
        let mut fields = DynamicScriptFields::default();

        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));
        let first = fields.get_version(7, "Name").expect("field is present");
        assert!(
            first >= 1,
            "stored fields must never carry the absent sentinel"
        );

        // A second write of the same field advances the stamp: an unchanged
        // managed cache must be able to observe the mutation as a stamp change.
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![2]));
        let second = fields.get_version(7, "Name").expect("field is present");
        assert!(second > first, "each set must advance the change stamp");
    }

    #[test]
    fn get_version_is_none_for_an_absent_field() {
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));

        assert_eq!(fields.get_version(7, "Missing"), None);
        assert_eq!(fields.get_version(99, "Name"), None);
    }

    #[test]
    fn value_equality_ignores_the_change_stamp() {
        let mut a = DynamicFieldValue::binary(vec![1, 2, 3]);
        let mut b = DynamicFieldValue::binary(vec![1, 2, 3]);
        a.version = 1;
        b.version = 999;
        assert_eq!(a, b, "stamp is metadata, not part of value identity");

        b.bytes = vec![9];
        assert_ne!(a, b, "differing bytes are unequal regardless of stamp");
    }

    #[test]
    fn clone_preserves_stored_stamps() {
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));
        let version = fields.get_version(7, "Name").unwrap();

        let cloned = fields.clone();
        assert_eq!(cloned.get_version(7, "Name"), Some(version));
    }

    #[test]
    fn set_batch_updates_only_touched_fields_and_invalidates_their_indexes() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10)])),
        );
        fields.set(7, "Tags".into(), DynamicFieldValue::binary(set_f32(&[1.0])));
        fields.set(8, "Other".into(), DynamicFieldValue::binary(vec![7; 4096]));
        assert_eq!(
            fields.dictionary_upsert(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &1i32.to_le_bytes(),
                &10i32.to_le_bytes(),
                true,
            ),
            Ok(DictionaryUpsertOutcome::AlreadyExists)
        );
        assert!(!fields
            .hash_set_add(7, "Tags", DYNAMIC_TAG_F32, &1.0f32.to_le_bytes())
            .unwrap());
        let other = fields.get(8, "Other").unwrap();
        let other_pointer = other.bytes.as_ptr();
        let other_version = other.version;
        let lookup_version = fields.get_version(7, "Lookup").unwrap();
        let tags_version = fields.get_version(7, "Tags").unwrap();

        fields.set_batch(
            7,
            vec![
                (
                    "Lookup".into(),
                    DynamicFieldValue::binary(dictionary_i32(&[(2, 20)])),
                ),
                ("Tags".into(), DynamicFieldValue::binary(set_f32(&[2.0]))),
            ],
        );

        assert!(fields.get_version(7, "Lookup").unwrap() > lookup_version);
        assert!(fields.get_version(7, "Tags").unwrap() > tags_version);
        assert!(fields.collection_indexes.get(&7).is_none());
        let other = fields.get(8, "Other").unwrap();
        assert_eq!(other.bytes.as_ptr(), other_pointer);
        assert_eq!(other.version, other_version);
    }

    #[test]
    fn set_batch_rejects_duplicate_names_before_mutation() {
        let mut fields = DynamicScriptFields::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fields.set_batch(
                7,
                vec![
                    ("Name".into(), DynamicFieldValue::binary(vec![1])),
                    ("Name".into(), DynamicFieldValue::binary(vec![2])),
                ],
            );
        }));
        assert!(result.is_err());
        assert!(fields.get(7, "Name").is_none());
    }


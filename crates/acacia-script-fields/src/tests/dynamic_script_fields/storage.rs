    #[test]
    fn duplicate_payloads_are_normalized_on_the_next_write() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10), (1, 99)])),
        );
        assert_eq!(
            fields.dictionary_count(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32),
            Ok(1)
        );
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
        fields
            .dictionary_upsert(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &2i32.to_le_bytes(),
                &20i32.to_le_bytes(),
                false,
            )
            .unwrap();
        assert_eq!(fields.get(7, "Lookup").unwrap().bytes.len(), 20);
        assert_eq!(
            &fields.get(7, "Lookup").unwrap().bytes[..4],
            &2i32.to_le_bytes()
        );
    }

    #[test]
    fn null_malformed_absent_and_invalid_element_are_distinct() {
        let mut fields = DynamicScriptFields::default();
        assert_eq!(
            fields.hash_set_count(7, "Missing", DYNAMIC_TAG_I32),
            Err(HashCollectionError::FieldNotFound)
        );
        fields.set(
            7,
            "Null".into(),
            DynamicFieldValue::binary((-1i32).to_le_bytes().to_vec()),
        );
        assert_eq!(
            fields.hash_set_count(7, "Null", DYNAMIC_TAG_I32),
            Err(HashCollectionError::NullCollection)
        );
        fields.set(
            7,
            "Broken".into(),
            DynamicFieldValue::binary(vec![1, 0, 0, 0, 1, 2]),
        );
        assert_eq!(
            fields.hash_set_count(7, "Broken", DYNAMIC_TAG_I32),
            Err(HashCollectionError::MalformedPayload)
        );
        fields.set(
            7,
            "Ints".into(),
            DynamicFieldValue::binary(0i32.to_le_bytes().to_vec()),
        );
        assert_eq!(
            fields.hash_set_add(7, "Ints", DYNAMIC_TAG_I32, &[1, 2]),
            Err(HashCollectionError::InvalidElement)
        );
        assert_eq!(
            fields.hash_set_count(7, "Ints", 200),
            Err(HashCollectionError::InvalidTag(200))
        );
    }

    #[test]
    fn generic_set_invalidates_the_lazy_index() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10)])),
        );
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
        assert_eq!(fields.collection_indexes.len(), 1);

        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(2, 20), (3, 30)])),
        );
        assert!(fields.collection_indexes.is_empty());
        assert_eq!(
            fields.dictionary_count(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32),
            Ok(2)
        );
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
            None
        );
    }

    #[test]
    fn clone_has_independent_payload_and_index_state() {
        let mut original = DynamicScriptFields::default();
        original.set(7, "Tags".into(), DynamicFieldValue::binary(set_f32(&[1.0])));
        original.hash_set_count(7, "Tags", DYNAMIC_TAG_F32).unwrap();
        let mut cloned = original.clone();

        assert!(cloned
            .hash_set_add(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());
        assert_eq!(original.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(1));
        assert_eq!(cloned.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(2));
        assert!(!original
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());

        original.remove_script(7);
        assert!(original.collection_indexes.is_empty());
        assert_eq!(cloned.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(2));
    }

    #[test]
    fn replacing_one_staged_script_preserves_sibling_writes() {
        let mut live = DynamicScriptFields::default();
        live.set(7, "Tags".into(), DynamicFieldValue::binary(set_f32(&[1.0])));
        live.set(
            8,
            "Tags".into(),
            DynamicFieldValue::binary(set_f32(&[10.0])),
        );
        live.hash_set_count(7, "Tags", DYNAMIC_TAG_F32).unwrap();
        live.hash_set_count(8, "Tags", DYNAMIC_TAG_F32).unwrap();

        let mut staged = live.clone_script(7);
        assert!(staged.get(8, "Tags").is_none());
        assert!(staged
            .hash_set_add(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());
        assert!(live
            .hash_set_add(8, "Tags", DYNAMIC_TAG_F32, &20.0f32.to_le_bytes())
            .unwrap());

        live.replace_script_from(7, staged);

        assert_eq!(live.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(2));
        assert!(live
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());
        assert_eq!(live.hash_set_count(8, "Tags", DYNAMIC_TAG_F32), Ok(2));
        assert!(live
            .hash_set_contains(8, "Tags", DYNAMIC_TAG_F32, &20.0f32.to_le_bytes())
            .unwrap());
    }

    #[test]
    fn aggregate_dictionary_and_set_mutations_use_self_delimited_exact_keys() {
        let aggregate = |body: &[u8]| {
            let mut bytes = (body.len() as i32).to_le_bytes().to_vec();
            bytes.extend_from_slice(body);
            bytes
        };
        let first = aggregate(&[1, 2, 3]);
        let second = aggregate(&[4, 5]);

        let mut dictionary = 1i32.to_le_bytes().to_vec();
        dictionary.extend_from_slice(&first);
        dictionary.extend_from_slice(&second);
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".to_owned(),
            DynamicFieldValue::binary(dictionary),
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_AGGREGATE,
                    DYNAMIC_TAG_AGGREGATE,
                    &first,
                )
                .unwrap(),
            Some(second.clone())
        );
        assert_eq!(
            fields.dictionary_upsert(
                7,
                "Lookup",
                DYNAMIC_TAG_AGGREGATE,
                DYNAMIC_TAG_AGGREGATE,
                &first,
                &first,
                false,
            ),
            Ok(DictionaryUpsertOutcome::Replaced)
        );

        let mut set = 1i32.to_le_bytes().to_vec();
        set.extend_from_slice(&first);
        fields.set(7, "Values".to_owned(), DynamicFieldValue::binary(set));
        assert_eq!(
            fields.hash_set_contains(7, "Values", DYNAMIC_TAG_AGGREGATE, &first),
            Ok(true)
        );
        assert_eq!(
            fields.hash_set_add(7, "Values", DYNAMIC_TAG_AGGREGATE, &first),
            Ok(false)
        );
        assert_eq!(
            fields.hash_set_add(7, "Values", DYNAMIC_TAG_AGGREGATE, &second),
            Ok(true)
        );
        assert_eq!(
            fields.hash_set_count(7, "Values", DYNAMIC_TAG_AGGREGATE),
            Ok(2)
        );
    }

    #[test]
    fn hash_set_remove_and_clear_update_entries_and_stamps() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Tags".into(),
            DynamicFieldValue::binary(set_f32(&[1.0, 2.0])),
        );
        let initial_version = fields.get_version(7, "Tags").unwrap();

        assert_eq!(
            fields.hash_set_remove(7, "Tags", DYNAMIC_TAG_F32, &9.0f32.to_le_bytes()),
            Ok(false)
        );
        assert_eq!(fields.get_version(7, "Tags"), Some(initial_version));

        assert_eq!(
            fields.hash_set_remove(7, "Tags", DYNAMIC_TAG_F32, &1.0f32.to_le_bytes()),
            Ok(true)
        );
        let removed_version = fields.get_version(7, "Tags").unwrap();
        assert!(removed_version > initial_version);
        assert_eq!(fields.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(1));
        assert!(!fields
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_F32, &1.0f32.to_le_bytes())
            .unwrap());
        assert!(fields
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());

        assert_eq!(fields.hash_set_clear(7, "Tags", DYNAMIC_TAG_F32), Ok(true));
        let cleared_version = fields.get_version(7, "Tags").unwrap();
        assert!(cleared_version > removed_version);
        assert_eq!(fields.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(0));

        assert_eq!(fields.hash_set_clear(7, "Tags", DYNAMIC_TAG_F32), Ok(false));
        assert_eq!(fields.get_version(7, "Tags"), Some(cleared_version));
    }

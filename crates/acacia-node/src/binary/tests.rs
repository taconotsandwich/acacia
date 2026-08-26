#[cfg(test)]
mod packed_entry_tests {
    use super::*;

    fn parse_builder(builder: &EntryBuilder) -> Entries<'_> {
        let mut table = Vec::new();
        builder.write_offsets(&mut table).unwrap();
        Entries::parse(
            &table,
            builder.data(),
            usize::try_from(builder.count().unwrap()).unwrap(),
        )
        .unwrap()
    }

    fn repeated_strings(text: &str, count: usize) -> acacia_binary::Value {
        acacia_binary::Value::Array(
            (0..count)
                .map(|_| acacia_binary::Value::String(text.to_string()))
                .collect(),
        )
    }

    #[test]
    fn packed_layout_sizes_and_unique_payload_arithmetic() {
        assert_eq!(HEADER_SIZE, 36);
        assert_eq!(BASE_NODE_RECORD_SIZE, 24);
        assert_eq!(COMPONENT_BLOB_SIZE, 8);
        assert_eq!(ENTRY_SIZE, 4);
        assert_eq!(node_record_stride(0), 24);
        assert_eq!(node_record_stride(FIELD_MASK_KNOWN), 57);
        assert_eq!(
            node_record_stride(FIELD_PARENT | FIELD_TRANSFORM | FIELD_ORDER),
            36
        );
        assert_eq!(16 + 6 - (COMPONENT_BLOB_SIZE + 2 * ENTRY_SIZE), 6);
    }

    #[test]
    fn nodes_sharing_a_string_share_one_allocation() {
        let mut tree = super::tests::make_test_tree();
        tree.nodes[1].name = Arc::clone(&tree.nodes[0].name);
        tree.nodes[0].instance = Some("node_asset://enemy".into());
        tree.nodes[1].instance = Some("node_asset://enemy".into());
        let restored = read_binary(&write_binary(&tree).unwrap()).unwrap();

        // Both nodes point at one entry, so the reader must hand them one
        // string. Value equality would pass on two separate copies; pointer
        // equality is what says the file's interning survived the load.
        assert!(Arc::ptr_eq(&restored.nodes[0].name, &restored.nodes[1].name));
        assert!(Arc::ptr_eq(
            restored.nodes[0].instance.as_ref().unwrap(),
            restored.nodes[1].instance.as_ref().unwrap()
        ));
        // Dimension is uniform here, so Step 5 moved it into the header and
        // every node resolves the same entry however many nodes the file has.
        assert!(Arc::ptr_eq(
            restored.nodes[0].dimension.as_ref().unwrap(),
            restored.nodes[1].dimension.as_ref().unwrap()
        ));
        // The entry cache is gone with the reader, so the tree itself owns
        // exactly one copy shared by exactly two nodes.
        assert_eq!(Arc::strong_count(&restored.nodes[0].name), 2);

        tree.nodes[1].name = "Child".into();
        let distinct = read_binary(&write_binary(&tree).unwrap()).unwrap();
        assert!(!Arc::ptr_eq(&distinct.nodes[0].name, &distinct.nodes[1].name));
    }

    #[test]
    fn a_field_costs_nothing_until_some_node_varies_it() {
        let mut tree = super::tests::make_test_tree();
        let uniform = write_binary(&tree).unwrap();
        assert_eq!(field_mask(&uniform) & FIELD_ORDER, FIELD_ORDER);
        assert_eq!(field_mask(&uniform) & FIELD_DIMENSION, 0);
        assert_eq!(field_mask(&uniform) & FIELD_TRANSFORM_KIND, 0);

        for node in &mut tree.nodes {
            node.order = 0;
        }
        let flat = write_binary(&tree).unwrap();
        assert_eq!(field_mask(&flat) & FIELD_ORDER, 0);
        assert_eq!(
            record_stride(&flat) + ENTRY_SIZE,
            record_stride(&uniform),
            "dropping the last nonzero order should narrow every record"
        );
        assert!(flat.len() < uniform.len());
        assert_eq!(read_binary(&flat).unwrap(), tree);

        // browser-quest ships one node whose kind and dimension differ from the
        // other 392. The per-node path has a real user, so keep it exercised.
        // A build with no dimension feature cannot reach it at all: "general"
        // is the only value such a build will write, so no file it writes can
        // vary. Where it is reachable the odd value is picked against the other
        // node rather than named outright, because which dimensions
        // make_test_tree authors depends on the build's features and a matching
        // value sets no bit.
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            let odd_dimension = match tree.nodes[0].dimension.as_deref() {
                Some("general") => "2d",
                _ => "general",
            };
            tree.nodes[1].dimension = Some(odd_dimension.into());
            #[cfg(feature = "dimension-3d")]
            {
                tree.nodes[1].transform_3d = None;
            }
            #[cfg(all(feature = "dimension-2d", not(feature = "dimension-3d")))]
            {
                tree.nodes[1].transform_2d = None;
            }
            let mixed = write_binary(&tree).unwrap();
            assert_eq!(field_mask(&mixed) & FIELD_DIMENSION, FIELD_DIMENSION);
            assert_eq!(read_binary(&mixed).unwrap(), tree);
        }
    }

    #[test]
    fn short_repeated_strings_and_ties_stay_inline() {
        for (text, count) in [("", 20), ("x", 2), ("abcd", 2), ("ab", 3)] {
            let value = repeated_strings(text, count);
            let mut counts = ValueStringCounts::new();
            counts.count_value(&value);
            let mut builder = EntryBuilder::new();
            let encoded = encode_packed_value(&value, &counts, &mut builder).unwrap();
            assert_eq!(builder.count().unwrap(), 0, "{text:?} should remain inline");
            let entries = parse_builder(&builder);
            assert_eq!(decode_packed_value(&encoded, &entries).unwrap(), value);
            entries.finish().unwrap();
        }
    }

    #[test]
    fn profitable_payloads_are_interned() {
        let profitable = repeated_strings("abcdef", 2);
        let mut counts = ValueStringCounts::new();
        counts.count_value(&profitable);
        let mut builder = EntryBuilder::new();
        let encoded = encode_packed_value(&profitable, &counts, &mut builder).unwrap();
        assert_eq!(builder.count().unwrap(), 1);
        let entries = parse_builder(&builder);
        assert_eq!(decode_packed_value(&encoded, &entries).unwrap(), profitable);
        entries.finish().unwrap();
    }

    #[test]
    fn whole_blob_entries_do_not_feed_back_into_logical_interning() {
        let text = "\u{3}\0";
        let value = repeated_strings(text, 2);
        let boolean = acacia_binary::Value::Boolean(false);
        let mut counts = ValueStringCounts::new();
        counts.count_value(&value);

        let mut builder = EntryBuilder::new();
        let matching_blob = encode_packed_value(&boolean, &counts, &mut builder).unwrap();
        assert_eq!(matching_blob, text.as_bytes());
        builder.add_bytes(&matching_blob).unwrap();
        let encoded = encode_packed_value(&value, &counts, &mut builder).unwrap();
        assert_eq!(u32::from_le_bytes(encoded[6..10].try_into().unwrap()), 2);
        assert_eq!(builder.count().unwrap(), 1);
    }

    #[test]
    fn datetime_values_and_table_keys_share_the_text_codec() {
        let text = "2026-08-26T12:34:56Z".to_string();
        let mut first = acacia_binary::Table::new();
        first.insert(
            "repeated-key".to_string(),
            acacia_binary::Value::Datetime(text.clone()),
        );
        let value = acacia_binary::Value::Array(vec![
            acacia_binary::Value::Table(first.clone()),
            acacia_binary::Value::Table(first),
        ]);
        let mut counts = ValueStringCounts::new();
        counts.count_value(&value);
        let mut builder = EntryBuilder::new();
        let encoded = encode_packed_value(&value, &counts, &mut builder).unwrap();
        assert_eq!(builder.count().unwrap(), 2);
        assert!(!encoded.starts_with(b"AVAL"));
        let entries = parse_builder(&builder);
        assert_eq!(decode_packed_value(&encoded, &entries).unwrap(), value);
        entries.finish().unwrap();
    }

    #[test]
    fn offset_table_and_reachability_are_strict() {
        assert!(Entries::parse(&[1, 0, 0, 0], &[], 0).is_err());
        assert!(Entries::parse(&[0, 0, 0, 0, 0, 0, 0, 0], &[0], 1).is_err());
        assert!(Entries::parse(&[0, 0, 0, 0, 2, 0, 0, 0], &[0], 1).is_err());
        // Only a decrease is a fault; two equal offsets are an empty payload.
        assert!(Entries::parse(&[0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0], &[7], 2).is_err());

        let entries =
            Entries::parse(&[0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0], &[7], 2).unwrap();
        assert!(entries.finish().is_err());
        assert_eq!(entries.resolve(0).unwrap(), b"");
        assert_eq!(entries.resolve(1).unwrap(), &[7]);
        entries.finish().unwrap();
        assert!(entries.resolve(2).is_err());
    }

    #[test]
    fn value_decoder_rejects_bad_indices_order_and_trailing_bytes_with_positions() {
        let entries = Entries::parse(&[0, 0, 0, 0], &[], 0).unwrap();
        let mut bad_index = vec![VALUE_TAG_STRING];
        bad_index.extend_from_slice(&(VALUE_REFERENCE_BIT | 7).to_le_bytes());
        let error = decode_packed_value(&bad_index, &entries)
            .unwrap_err()
            .to_string();
        assert!(error.contains("byte 1: entry index 7 exceeds entry_count 0"));

        let mut unsorted = vec![VALUE_TAG_TABLE];
        unsorted.extend_from_slice(&2u32.to_le_bytes());
        for key in ["b", "a"] {
            unsorted.extend_from_slice(&u32::try_from(key.len()).unwrap().to_le_bytes());
            unsorted.extend_from_slice(key.as_bytes());
            unsorted.push(VALUE_TAG_BOOLEAN);
            unsorted.push(0);
        }
        let error = decode_packed_value(&unsorted, &entries)
            .unwrap_err()
            .to_string();
        assert!(error.contains("table keys are duplicate or not strictly sorted"));
        let mut duplicate = unsorted;
        duplicate[9] = b'a';
        let error = decode_packed_value(&duplicate, &entries)
            .unwrap_err()
            .to_string();
        assert!(error.contains("table keys are duplicate or not strictly sorted"));

        let mut builder = EntryBuilder::new();
        let key_b = builder.add("b").unwrap();
        let key_a = builder.add("a").unwrap();
        let indexed_entries = parse_builder(&builder);
        let mut indexed_unsorted = vec![VALUE_TAG_TABLE];
        indexed_unsorted.extend_from_slice(&2u32.to_le_bytes());
        for key in [key_b, key_a] {
            indexed_unsorted.extend_from_slice(&(VALUE_REFERENCE_BIT | key).to_le_bytes());
            indexed_unsorted.push(VALUE_TAG_BOOLEAN);
            indexed_unsorted.push(0);
        }
        let error = decode_packed_value(&indexed_unsorted, &indexed_entries)
            .unwrap_err()
            .to_string();
        assert!(error.contains("table keys are duplicate or not strictly sorted"));
        indexed_entries.finish().unwrap();

        let mut trailing = vec![VALUE_TAG_BOOLEAN, 0, 0];
        let error = decode_packed_value(&trailing, &entries)
            .unwrap_err()
            .to_string();
        assert!(error.contains("byte 2: 1 trailing byte"));
        trailing.pop();
        assert_eq!(
            decode_packed_value(&trailing, &entries).unwrap(),
            acacia_binary::Value::Boolean(false)
        );
    }

    fn read_u32_at(data: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
    }

    fn field_mask(data: &[u8]) -> u32 {
        read_u32_at(data, 20)
    }

    fn record_stride(data: &[u8]) -> usize {
        node_record_stride(field_mask(data))
    }

    /// Byte position of one node's name entry, which follows the UUID and the
    /// parent slot when the file stores one.
    fn name_entry_position(data: &[u8], node_index: usize) -> usize {
        let parent = usize::from(field_mask(data) & FIELD_PARENT != 0) * ENTRY_SIZE;
        HEADER_SIZE + node_index * record_stride(data) + 16 + parent
    }

    fn entry_layout(data: &[u8]) -> (usize, usize, usize) {
        let entry_count = usize::try_from(read_u32_at(data, 12)).unwrap();
        let entry_table_offset = usize::try_from(read_u32_at(data, 32)).unwrap();
        let data_offset = entry_table_offset + (entry_count + 1) * ENTRY_SIZE;
        (entry_count, entry_table_offset, data_offset)
    }

    fn entry_payload_start(data: &[u8], index: u32) -> usize {
        let (_, entry_table_offset, data_offset) = entry_layout(data);
        data_offset
            + usize::try_from(read_u32_at(
                data,
                entry_table_offset + usize::try_from(index).unwrap() * ENTRY_SIZE,
            ))
            .unwrap()
    }

    #[test]
    fn empty_entry_zero_and_optional_empty_string_do_not_mean_absent() {
        let mut tree = super::tests::make_test_tree();
        tree.nodes[0].name = "".into();
        tree.nodes[0].instance = Some("".into());
        tree.nodes[1].instance = None;
        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(&*restored.nodes[0].name, "");
        assert_eq!(restored.nodes[0].instance.as_deref(), Some(""));
        assert_eq!(restored.nodes[1].instance, None);
        assert_eq!(read_u32_at(&data, name_entry_position(&data, 0)), 0);
    }

    #[test]
    fn full_file_rejects_bad_entry_offsets_and_dead_entries() {
        let data = write_binary(&super::tests::make_test_tree()).unwrap();
        let (entry_count, table_offset, _) = entry_layout(&data);
        assert!(entry_count >= 3, "the decrease below needs three offsets");

        let mut bad_start = data.clone();
        bad_start[table_offset..table_offset + 4].copy_from_slice(&1u32.to_le_bytes());
        assert!(read_binary(&bad_start).is_err());

        // Equal offsets are legal now that an empty payload has no terminator
        // to make it one byte wide, so the malformed case is an actual decrease.
        let mut decreasing = data.clone();
        let final_offset_position = table_offset + entry_count * ENTRY_SIZE;
        let final_offset = read_u32_at(&data, final_offset_position);
        decreasing[table_offset + ENTRY_SIZE..table_offset + 2 * ENTRY_SIZE]
            .copy_from_slice(&final_offset.to_le_bytes());
        let error = read_binary(&decreasing).unwrap_err().to_string();
        assert!(error.contains("entry offsets 1 and 2 decrease"), "{error}");

        let mut bad_final = data.clone();
        bad_final[final_offset_position..final_offset_position + 4]
            .copy_from_slice(&(final_offset - 1).to_le_bytes());
        assert!(read_binary(&bad_final).is_err());

        let mut dead_entry = data;
        let first_position = name_entry_position(&dead_entry, 0);
        let second_position = name_entry_position(&dead_entry, 1);
        let first_name = read_u32_at(&dead_entry, first_position);
        assert_ne!(read_u32_at(&dead_entry, second_position), first_name);
        dead_entry[second_position..second_position + 4]
            .copy_from_slice(&first_name.to_le_bytes());
        let error = read_binary(&dead_entry).unwrap_err().to_string();
        assert!(error.contains("unreferenced entry"));
    }

    #[test]
    fn full_file_rejects_bad_sections_and_reports_value_index_site() {
        let mut tree = super::tests::make_test_tree();
        tree.nodes[0].components.insert(
            "Speed".to_string(),
            acacia_binary::Value::String("Root".to_string()),
        );
        let data = write_binary(&tree).unwrap();

        let mut unknown_mask = data.clone();
        unknown_mask[20..24].copy_from_slice(&(field_mask(&data) | 1 << 31).to_le_bytes());
        let error = read_binary(&unknown_mask).unwrap_err().to_string();
        assert!(error.contains("sets bits this reader does not know"), "{error}");

        let mut bad_parent = data.clone();
        let parent_position = HEADER_SIZE + record_stride(&data) + 16;
        assert_eq!(read_u32_at(&bad_parent, parent_position), 0);
        bad_parent[parent_position..parent_position + 4].copy_from_slice(&2u32.to_le_bytes());
        let error = read_binary(&bad_parent).unwrap_err().to_string();
        assert!(error.contains(&format!(
            "node {} names parent index 2, which is not a record in this file",
            tree.nodes[1].id
        )));

        let mut bad_header_entry = data.clone();
        let entry_count = read_u32_at(&data, 12);
        bad_header_entry[16..20].copy_from_slice(&entry_count.to_le_bytes());
        let error = read_binary(&bad_header_entry).unwrap_err().to_string();
        assert!(error.contains("node header: entry index"));

        let node_count = usize::try_from(read_u32_at(&data, 4)).unwrap();
        let component_table_offset = HEADER_SIZE + node_count * record_stride(&data);
        let component_data_entry = read_u32_at(&data, component_table_offset + 4);
        let payload_start = entry_payload_start(&data, component_data_entry);
        assert_eq!(data[payload_start], VALUE_TAG_STRING);
        let mut bad_value_index = data;
        bad_value_index[payload_start + 1..payload_start + 5]
            .copy_from_slice(&(VALUE_REFERENCE_BIT | entry_count).to_le_bytes());
        let error = read_binary(&bad_value_index).unwrap_err().to_string();
        assert!(error.contains("component \"Speed\": byte 1: entry index"));
    }

    #[test]
    fn packed_file_drops_all_aval_framing() {
        let data = write_binary(&super::tests::make_test_tree()).unwrap();
        assert!(data.windows(4).all(|window| window != b"AVAL"));
    }
}

#[cfg(test)]
mod reference_capability_tests {
    use super::*;

    /// One node whose record claims a serialized reference table, assembled
    /// from the format's own constants rather than from the writer: a build
    /// without the capability has no encoder to make one with, and this file
    /// has to exist in both configurations for the gate to be testable at all.
    fn packed_node_carrying_a_reference_table() -> Vec<u8> {
        let mut header = acacia_binary::Table::new();
        header.insert(
            "id".to_string(),
            acacia_binary::Value::String(Uuid::from_u128(1).to_string()),
        );
        header.insert(
            "name".to_string(),
            acacia_binary::Value::String("references".to_string()),
        );
        header.insert(
            "format_version".to_string(),
            acacia_binary::Value::Integer(i64::from(crate::NODE_FILE_FORMAT)),
        );
        let encoded_header =
            acacia_binary::binary_value::encode(&acacia_binary::Value::Table(header));

        // count, then one entry: rid, type id, fixed length, dynamic count, payload.
        let mut reference_data = 1u32.to_le_bytes().to_vec();
        reference_data.extend_from_slice(&1u64.to_le_bytes());
        reference_data.extend_from_slice(&7u64.to_le_bytes());
        reference_data.extend_from_slice(&4u32.to_le_bytes());
        reference_data.extend_from_slice(&0u32.to_le_bytes());
        reference_data.extend_from_slice(&[1, 2, 3, 4]);

        let mut entry_data = Vec::new();
        let mut entry_offsets = vec![0u32];
        for payload in [b"root".as_slice(), &encoded_header[6..]] {
            entry_data.extend_from_slice(payload);
            entry_offsets.push(u32::try_from(entry_data.len()).unwrap());
        }
        let mask = FIELD_REFS;
        let entry_table_offset =
            HEADER_SIZE + node_record_stride(mask) + reference_data.len();

        let mut bytes = Vec::new();
        write_header(
            &mut bytes,
            &BinaryHeader {
                magic: MAGIC,
                node_count: 1,
                component_blob_count: 0,
                entry_count: 2,
                node_header_entry: 1,
                field_mask: mask,
                default_dimension_entry: ABSENT_ENTRY,
                default_transform_kind: u32::from(TRANSFORM_KIND_NONE),
                entry_table_offset: u32::try_from(entry_table_offset).unwrap(),
            },
        );
        write_node_record(
            &mut bytes,
            &BinaryNodeRecord {
                uuid: *Uuid::from_u128(2).as_bytes(),
                parent_index: NO_PARENT,
                name_entry: 0,
                component_count: 0,
                order: 0,
                transform_entry: ABSENT_ENTRY,
                scripts_entry: ABSENT_ENTRY,
                instance_entry: ABSENT_ENTRY,
                overrides_entry: ABSENT_ENTRY,
                dimension_entry: ABSENT_ENTRY,
                refs_len: u32::try_from(reference_data.len()).unwrap(),
                transform_kind: TRANSFORM_KIND_NONE,
            },
            mask,
        );
        bytes.extend_from_slice(&reference_data);
        assert_eq!(bytes.len(), entry_table_offset);
        for offset in entry_offsets {
            bytes.extend_from_slice(&offset.to_le_bytes());
        }
        bytes.extend_from_slice(&entry_data);
        bytes
    }

    #[test]
    fn a_packed_reference_table_needs_the_reference_capability() {
        let bytes = packed_node_carrying_a_reference_table();
        #[cfg(feature = "node-references")]
        {
            let file = read_binary(&bytes).unwrap();
            assert_eq!(file.nodes[0].refs.len(), 1);
        }
        // The reference section is rejected as a whole, at the header, rather
        // than at the first node that points into it: a build with no codec has
        // nothing to say about the bytes beyond that they are there.
        #[cfg(not(feature = "node-references"))]
        {
            let error = read_binary(&bytes).unwrap_err().to_string();
            assert!(error.contains("node-references"), "{error}");
            assert!(error.contains("32 bytes"), "{error}");
        }
    }
}

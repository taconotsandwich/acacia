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
        assert_eq!(HEADER_SIZE, 40);
        assert_eq!(NODE_RECORD_SIZE, 80);
        assert_eq!(COMPONENT_BLOB_SIZE, 8);
        assert_eq!(ENTRY_SIZE, 4);
        assert_eq!(104 + 3 * 6 - (NODE_RECORD_SIZE + 6 * ENTRY_SIZE), 18);
        assert_eq!(16 + 6 - (COMPONENT_BLOB_SIZE + 2 * ENTRY_SIZE), 6);
        assert_eq!(2 * ENTRY_SIZE + 1 - 6, 3);
    }

    #[test]
    fn short_repeated_strings_and_ties_stay_inline() {
        for (text, count) in [("", 20), ("x", 2), ("abcde", 2), ("ab", 3)] {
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
        assert!(Entries::parse(&[0, 0, 0, 0, 1, 0, 0, 0], &[1], 1).is_err());

        let entries = Entries::parse(&[0, 0, 0, 0, 1, 0, 0, 0], &[0], 1).unwrap();
        assert!(entries.finish().is_err());
        assert_eq!(entries.resolve(0).unwrap(), b"");
        entries.finish().unwrap();
        assert!(entries.resolve(1).is_err());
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

    fn read_u64_at(data: &[u8], offset: usize) -> u64 {
        u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap())
    }

    fn entry_layout(data: &[u8]) -> (usize, usize, usize) {
        let entry_count = usize::try_from(read_u32_at(data, 16)).unwrap();
        let entry_table_offset = usize::try_from(read_u64_at(data, 32)).unwrap();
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
        tree.nodes[0].name.clear();
        tree.nodes[0].instance = Some(String::new());
        tree.nodes[1].instance = None;
        let data = write_binary(&tree).unwrap();
        let restored = read_binary(&data).unwrap();
        assert_eq!(restored.nodes[0].name, "");
        assert_eq!(restored.nodes[0].instance.as_deref(), Some(""));
        assert_eq!(restored.nodes[1].instance, None);
        assert_eq!(read_u32_at(&data, HEADER_SIZE + 32), 0);
    }

    #[test]
    fn full_file_rejects_bad_entry_offsets_terminators_and_dead_entries() {
        let data = write_binary(&super::tests::make_test_tree()).unwrap();
        let (entry_count, table_offset, data_offset) = entry_layout(&data);

        let mut bad_start = data.clone();
        bad_start[table_offset..table_offset + 4].copy_from_slice(&1u32.to_le_bytes());
        assert!(read_binary(&bad_start).is_err());

        let mut non_increasing = data.clone();
        let first = read_u32_at(&data, table_offset);
        non_increasing[table_offset + 4..table_offset + 8]
            .copy_from_slice(&first.to_le_bytes());
        assert!(read_binary(&non_increasing).is_err());

        let mut bad_final = data.clone();
        let final_offset_position = table_offset + entry_count * ENTRY_SIZE;
        let final_offset = read_u32_at(&data, final_offset_position);
        bad_final[final_offset_position..final_offset_position + 4]
            .copy_from_slice(&(final_offset - 1).to_le_bytes());
        assert!(read_binary(&bad_final).is_err());

        let mut bad_terminator = data.clone();
        let first_end = usize::try_from(read_u32_at(&data, table_offset + ENTRY_SIZE)).unwrap();
        bad_terminator[data_offset + first_end - 1] = 1;
        assert!(read_binary(&bad_terminator).is_err());

        let mut dead_entry = data;
        let first_name = read_u32_at(&dead_entry, HEADER_SIZE + 32);
        let second_name_position = HEADER_SIZE + NODE_RECORD_SIZE + 32;
        assert_ne!(read_u32_at(&dead_entry, second_name_position), first_name);
        dead_entry[second_name_position..second_name_position + 4]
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

        let mut bad_reference_offset = data.clone();
        let reference_offset = read_u64_at(&data, 24);
        bad_reference_offset[24..32]
            .copy_from_slice(&(reference_offset + 1).to_le_bytes());
        assert!(read_binary(&bad_reference_offset).is_err());

        let mut bad_absent_reference_offset = data.clone();
        let refs_offset_position = HEADER_SIZE + NODE_RECORD_SIZE - 12;
        bad_absent_reference_offset[refs_offset_position..refs_offset_position + 4]
            .copy_from_slice(&1u32.to_le_bytes());
        let error = read_binary(&bad_absent_reference_offset)
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!(
            "node {} references: absent payload has nonzero offset 1",
            tree.nodes[0].id
        )));

        let mut bad_header_entry = data.clone();
        let entry_count = read_u32_at(&data, 16);
        bad_header_entry[20..24].copy_from_slice(&entry_count.to_le_bytes());
        let error = read_binary(&bad_header_entry).unwrap_err().to_string();
        assert!(error.contains("node header: entry index"));

        let node_count = usize::try_from(read_u32_at(&data, 8)).unwrap();
        let component_table_offset = HEADER_SIZE + node_count * NODE_RECORD_SIZE;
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

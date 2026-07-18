#[cfg(test)]
mod serialized_reference_tests {
    use super::*;

    fn entry(type_id: u64, fixed: Vec<u8>) -> SerializedReferenceEntry {
        let mut dynamic = BTreeMap::new();
        dynamic.insert("Zeta".to_string(), vec![9, 8]);
        dynamic.insert("Alpha".to_string(), vec![1, 2, 3]);
        SerializedReferenceEntry::new(type_id, fixed, dynamic).unwrap()
    }

    #[test]
    fn toml_reference_table_round_trips_null_sharing_and_cycle_payloads() {
        let mut refs = SerializedReferenceTable::new();
        let mut first = Vec::new();
        first.extend_from_slice(&2u64.to_le_bytes());
        first.extend_from_slice(&2u64.to_le_bytes());
        first.extend_from_slice(&0u64.to_le_bytes());
        refs.insert(1, entry(u64::MAX, first)).unwrap();
        refs.insert(2, entry(7, 1u64.to_le_bytes().to_vec()))
            .unwrap();

        let encoded = toml::to_string(&refs).unwrap();
        let decoded: SerializedReferenceTable = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, refs);
        assert!(encoded.find("[1]").unwrap() < encoded.find("[2]").unwrap());
        assert!(encoded.find("Alpha").unwrap() < encoded.find("Zeta").unwrap());
        assert!(encoded.contains(&format!("type_id = {:?}", u64::MAX.to_string())));
    }

    #[test]
    fn toml_reference_table_rejects_noncanonical_or_out_of_range_rids_and_missing_types() {
        for source in [
            "[0]\ntype_id = \"1\"\nfixed = []\n",
            "[01]\ntype_id = \"1\"\nfixed = []\n",
            "[9223372036854775808]\ntype_id = \"1\"\nfixed = []\n",
            "[1]\ntype_id = \"0\"\nfixed = []\n",
        ] {
            assert!(toml::from_str::<SerializedReferenceTable>(source).is_err());
        }
    }

    #[test]
    fn node_text_format_only_accepts_v1_and_omits_empty_refs() {
        let node = NodeData {
            id: Uuid::from_u128(2),
            name: "Root".to_string(),
            order: 0,
            parent: None,
            dimension: Some("general".to_string()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            refs: SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        };
        let file = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(1),
                name: "v1".to_string(),
                format_version: NODE_FILE_FORMAT_V1,
                settings: NodeSettings::default(),
            },
            nodes: vec![node],
        };
        let encoded = toml::to_string(&file).unwrap();
        assert!(encoded.contains("format_version = 1"));
        assert!(!encoded.contains("refs"));

        let mut unsupported = file;
        unsupported.header.format_version = u32::MAX;
        assert!(toml::to_string(&unsupported).is_err());
        let unsupported_text = encoded.replace(
            "format_version = 1",
            &format!("format_version = {}", u32::MAX),
        );
        assert!(toml::from_str::<NodeFile>(&unsupported_text).is_err());
    }

    #[test]
    fn node_text_v1_round_trips_an_optional_reference_table() {
        let mut refs = SerializedReferenceTable::new();
        refs.insert(1, entry(9, 0u64.to_le_bytes().to_vec()))
            .unwrap();
        let file = NodeFile {
            header: NodeHeader {
                id: Uuid::from_u128(1),
                name: "v1 refs".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::from_u128(2),
                name: "Root".to_string(),
                order: 0,
                parent: None,
                dimension: Some("general".to_string()),
                transform_3d: None,
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                refs,
                instance: None,
                overrides: None,
            }],
        };
        let encoded = toml::to_string(&file).unwrap();
        assert!(encoded.contains("[node.refs.1]"));
        assert_eq!(toml::from_str::<NodeFile>(&encoded).unwrap(), file);
    }

    #[test]
    fn component_payload_requires_the_v1_fields_envelope() {
        let descriptor_id = "11111111-0000-0000-0000-000000000001";
        let flat = toml::Value::Table(toml::Table::new());
        let error = try_decode_component_payload(descriptor_id, &flat).unwrap_err();
        assert_eq!(error, "component payload must contain a fields table");
    }
}

fn encode_field_table(
    descriptor: &ComponentDescriptor,
    field_descriptors: &[FieldDescriptor],
    prefix: Vec<String>,
    table: &toml::Table,
    encoded: &mut toml::Table,
) -> Result<(), String> {
    let mut declared = HashSet::new();
    for field in field_descriptors {
        declared.insert(field.name.as_str());
        if !field.visibility.serializable {
            continue;
        }

        let Some(value) = table.get(&field.name) else {
            continue;
        };
        let mut path = prefix.clone();
        path.push(field.name.clone());

        match &field.ty {
            FieldType::Table { fields } => {
                let Some(child_table) = value.as_table() else {
                    return Err(format!(
                        "component '{}' field '{}' must be a table",
                        descriptor.name,
                        path.join(".")
                    ));
                };
                encode_field_table(descriptor, fields, path, child_table, encoded)?;
            }
            _ => {
                let field_id = FieldId::from_component_field(&descriptor.key, &path.join("."));
                encoded.insert(field_id.to_string(), value.clone());
            }
        }
    }

    for key in table.keys() {
        if !declared.contains(key.as_str()) {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{}.{}", prefix.join("."), key)
            };
            return Err(format!(
                "component '{}' serialized undeclared field '{}'",
                descriptor.name, path
            ));
        }
    }

    Ok(())
}

fn field_path_by_id(descriptor: &ComponentDescriptor, field_id: FieldId) -> Option<Vec<String>> {
    field_path_by_id_inner(&descriptor.key, &descriptor.fields, Vec::new(), field_id)
}

fn field_path_by_id_inner(
    component_key: &acacia_api_desc::DescriptorKey,
    fields: &[FieldDescriptor],
    prefix: Vec<String>,
    field_id: FieldId,
) -> Option<Vec<String>> {
    for field in fields {
        if !field.visibility.serializable {
            continue;
        }

        let mut path = prefix.clone();
        path.push(field.name.clone());
        if FieldId::from_component_field(component_key, &path.join(".")) == field_id {
            return Some(path);
        }
        if let FieldType::Table { fields } = &field.ty {
            if let Some(found) = field_path_by_id_inner(component_key, fields, path, field_id) {
                return Some(found);
            }
        }
    }
    None
}

fn set_nested_value(
    table: &mut toml::Table,
    path: &[String],
    value: toml::Value,
) -> Result<(), String> {
    let (last, parents) = path
        .split_last()
        .ok_or_else(|| "field path must not be empty".to_string())?;
    let mut current = table;
    for segment in parents {
        let entry = current
            .entry(segment.clone())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        current = entry
            .as_table_mut()
            .ok_or_else(|| format!("field path segment '{}' is not a table", segment))?;
    }
    current.insert(last.clone(), value);
    Ok(())
}

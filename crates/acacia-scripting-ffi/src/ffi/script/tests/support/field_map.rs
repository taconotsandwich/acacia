use super::*;

pub(crate) fn build_field_map_bin(entries: &[FieldBlobEntry]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(b"ACSF");
    data.extend_from_slice(&VERSION.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    for entry in entries {
        data.extend_from_slice(&entry.type_id.to_le_bytes());
        assert_ne!(entry.layout_fingerprint, 0);
        data.extend_from_slice(&entry.layout_fingerprint.to_le_bytes());
        data.extend_from_slice(&entry.network_schema_id.to_le_bytes());
        data.extend_from_slice(&(entry.type_aliases.len() as u16).to_le_bytes());
        for alias in &entry.type_aliases {
            data.extend_from_slice(&alias.to_le_bytes());
        }
        data.extend_from_slice(&entry.blob_size.to_le_bytes());
        data.extend_from_slice(&entry.blob_alignment.to_le_bytes());
        data.extend_from_slice(&(entry.fields.len() as u16).to_le_bytes());

        for field in &entry.fields {
            data.push(field.type_tag);
            data.push(field.replication.wire_bits());
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            data.extend_from_slice(&field.ecs_offset.to_le_bytes());
            let name_bytes = field.name.as_bytes();
            data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            data.extend_from_slice(name_bytes);
            write_alias_vector(&mut data, &field.aliases);
        }

        data.extend_from_slice(&(entry.dynamic_fields.len() as u16).to_le_bytes());
        for field in &entry.dynamic_fields {
            data.push(field.kind as u8);
            data.push(field.element_tag);
            data.push(field.key_tag);
            data.push(field.value_tag);
            data.push(field.replication.wire_bits());
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            let name_bytes = field.name.as_bytes();
            data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            data.extend_from_slice(name_bytes);
            write_alias_vector(&mut data, &field.aliases);
            write_aggregate_layout(&mut data, &field.element_layout);
            write_aggregate_layout(&mut data, &field.key_layout);
            write_aggregate_layout(&mut data, &field.value_layout);
        }

        let mut defaults = serde_json::Map::new();
        for field in &entry.fields {
            assert_eq!(field.type_tag, DYNAMIC_TAG_I32);
            let offset = field.ecs_offset as usize;
            let bytes: [u8; 4] = entry.default_blob[offset..offset + 4]
                .try_into()
                .expect("fixed i32 declaration default");
            defaults.insert(
                field.name.clone(),
                serde_json::Value::from(i32::from_le_bytes(bytes)),
            );
        }
        let defaults = serde_json::to_vec(&defaults).expect("serialize declaration defaults");
        data.extend_from_slice(&(defaults.len() as u32).to_le_bytes());
        data.extend_from_slice(&defaults);
    }

    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

pub(crate) fn write_aggregate_layout(data: &mut Vec<u8>, layout: &[AggregateLeaf]) {
    data.extend_from_slice(&(layout.len() as u16).to_le_bytes());
    for leaf in layout {
        data.push(leaf.tag);
        data.extend_from_slice(&u16::MAX.to_le_bytes());
        data.extend_from_slice(&(leaf.path.len() as u16).to_le_bytes());
        data.extend_from_slice(leaf.path.as_bytes());
        write_alias_vector(data, &leaf.aliases);
    }
}

pub(crate) fn write_alias_vector(data: &mut Vec<u8>, aliases: &[String]) {
    data.extend_from_slice(&(aliases.len() as u16).to_le_bytes());
    for alias in aliases {
        data.extend_from_slice(&(alias.len() as u16).to_le_bytes());
        data.extend_from_slice(alias.as_bytes());
    }
}

pub(crate) fn write_field_map(entries: &[FieldBlobEntry], behaviors: &[(&str, u64)]) -> PathBuf {
    // A process-wide atomic counter guarantees a distinct path per call. A bare
    // timestamp is not unique enough: two of these tests running in parallel can
    // land on the same clock tick, collide on one file, and read each other's
    // field map.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut dir = std::env::temp_dir();
    dir.push(format!(
        "acacia_field_map_test_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("failed to create temporary script metadata dir");

    let data = build_field_map_bin(entries);
    let path = dir.join("field_map.bin");
    let mut file = File::create(&path).expect("failed to create temporary field_map.bin");
    file.write_all(&data)
        .expect("failed to write temporary field_map.bin");
    let behaviors = behaviors
        .iter()
        .map(|(full_name, type_id)| {
            serde_json::json!({
                "fullName": full_name,
                "name": full_name.rsplit('.').next().unwrap_or(full_name),
                "typeId": type_id,
                "callbackMask": 255,
                "dimension": "general"
            })
        })
        .collect::<Vec<_>>();
    std::fs::write(
        dir.join("behavior_manifest.json"),
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 1,
            "behaviors": behaviors
        }))
        .unwrap(),
    )
    .expect("failed to write temporary behavior_manifest.json");
    path
}

pub(crate) fn remove_field_map_pair(path: &std::path::Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}

pub(crate) fn call_field_map_load(path: &PathBuf) -> StatusCode {
    let bytes = path.to_string_lossy().as_bytes().to_vec();
    unsafe { acacia_field_map_load(bytes.as_ptr(), bytes.len() as i32) }
}

pub(crate) fn preloaded_named_field_map(
    entries: &[FieldBlobEntry],
    names: &[&str],
) -> FieldMapResource {
    assert_eq!(entries.len(), names.len());
    let behaviors = entries
        .iter()
        .zip(names)
        .map(|(entry, name)| (*name, entry.type_id))
        .collect::<Vec<_>>();
    let path = write_field_map(entries, &behaviors);
    let field_map_bytes = std::fs::read(&path).expect("read field-map fixture");
    let behavior_manifest_bytes =
        std::fs::read(path.parent().unwrap().join("behavior_manifest.json"))
            .expect("read behavior-manifest fixture");
    let resource = acacia_scripting_core::field_map::parse_named_field_map(
        &field_map_bytes,
        &behavior_manifest_bytes,
    )
    .expect("parse paired script metadata fixture");
    remove_field_map_pair(&path);
    resource
}

pub(crate) fn field_map_layout(
    user_field_size: usize,
    requested_alignment: usize,
) -> (usize, usize) {
    let total_blob_size = align_up(user_field_size, requested_alignment).unwrap();
    (requested_alignment, total_blob_size)
}

pub(crate) fn empty_blob_field_map(blob_size: u32, blob_alignment: u32) -> FieldMapResource {
    FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
            blob_size,
            blob_alignment,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: vec![0; blob_size as usize],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ])
}

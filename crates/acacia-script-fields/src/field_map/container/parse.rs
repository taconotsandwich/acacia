use super::*;

pub fn load_field_map(path: &Path) -> io::Result<FieldMapMetadata> {
    if !path.exists() {
        return Ok(FieldMapMetadata {
            script_types: Vec::new(),
            reference_types: Vec::new(),
            reference_contracts: Vec::new(),
            reference_bindings: Vec::new(),
        });
    }

    let data = std::fs::read(path)?;
    parse_field_map(&data)
}

/// Parse a `field_map.bin` from a byte slice.
pub fn parse_field_map(data: &[u8]) -> io::Result<FieldMapMetadata> {
    let mut cursor = io::Cursor::new(data);

    let mut magic = [0u8; 4];
    cursor.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad field_map magic",
        ));
    }

    let version = read_u16_le(&mut cursor)?;
    if version != FIELD_MAP_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported field_map version: {version}; expected {FIELD_MAP_VERSION}"),
        ));
    }

    let reference_contracts = read_reference_contracts(&mut cursor)?;
    let script_count = read_u16_le(&mut cursor)? as usize;
    let mut script_types = Vec::with_capacity(script_count);
    let mut reference_bindings = Vec::new();
    let mut type_ids = HashSet::new();

    for _ in 0..script_count {
        script_types.push(read_field_blob_entry(
            &mut cursor,
            data,
            &reference_contracts,
            SerializedTypeOwnerKind::Script,
            &mut type_ids,
            &mut reference_bindings,
        )?);
    }

    let reference_type_count = read_u16_le(&mut cursor)? as usize;
    let mut reference_types = Vec::with_capacity(reference_type_count);
    let mut previous_name: Option<String> = None;
    for _ in 0..reference_type_count {
        let full_name = read_string(&mut cursor)?;
        validate_type_name(&full_name, "reference type fullName")?;
        if previous_name.as_deref().is_some_and(|previous| {
            ordinal_compare(previous, &full_name) != std::cmp::Ordering::Less
        }) {
            return Err(invalid_data(
                "reference types must be in strict ordinal fullName order",
            ));
        }
        previous_name = Some(full_name.clone());
        let mut factory_eligible = [0u8; 1];
        cursor.read_exact(&mut factory_eligible)?;
        if factory_eligible[0] != 1 {
            return Err(invalid_data(format!(
                "reference type {full_name:?} must be factory eligible"
            )));
        }
        let field_blob = read_field_blob_entry(
            &mut cursor,
            data,
            &reference_contracts,
            SerializedTypeOwnerKind::Reference,
            &mut type_ids,
            &mut reference_bindings,
        )?;
        let expected_type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
        if field_blob.type_id != expected_type_id {
            return Err(invalid_data(format!(
                "reference type {full_name:?} has type ID {:#018x}, but its canonical xxHash64 ID is {expected_type_id:#018x}",
                field_blob.type_id
            )));
        }
        reference_types.push(ReferenceTypeEntry {
            full_name,
            factory_eligible: true,
            field_blob,
        });
    }

    if cursor.position() as usize != data.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "field_map contains trailing bytes",
        ));
    }
    validate_reference_graph(&reference_contracts, &reference_types, &reference_bindings)?;

    let metadata = FieldMapMetadata {
        script_types,
        reference_types,
        reference_contracts,
        reference_bindings,
    };
    validate_layout_fingerprints(&metadata)?;
    Ok(metadata)
}

fn validate_layout_fingerprints(metadata: &FieldMapMetadata) -> io::Result<()> {
    let resource = super::super::resource::FieldMapResource::from_metadata(metadata.clone());
    let mut signatures = HashMap::<u64, Vec<u8>>::new();
    for entry in &metadata.script_types {
        let (computed, signature) =
            script_packet_layout_fingerprint(entry).map_err(invalid_data)?;
        validate_layout_fingerprint(
            entry.type_id,
            entry.layout_fingerprint,
            computed,
            signature,
            &mut signatures,
        )?;
        let computed_network_schema_id = super::super::canonical_network_schema_id_with_contracts(
            entry,
            &metadata.reference_contracts,
            &metadata.reference_bindings,
        )
        .map_err(invalid_data)?;
        if entry.network_schema_id != computed_network_schema_id {
            return Err(invalid_data(format!(
                "field-map type {:#018x} ships network schema ID {:#018x}, computed {computed_network_schema_id:#018x}",
                entry.type_id, entry.network_schema_id
            )));
        }
    }
    for entry in &metadata.reference_types {
        let (computed, signature) =
            reference_layout_fingerprint(&resource, entry).map_err(invalid_data)?;
        validate_layout_fingerprint(
            entry.field_blob.type_id,
            entry.field_blob.layout_fingerprint,
            computed.get(),
            signature,
            &mut signatures,
        )?;
    }
    Ok(())
}

fn validate_layout_fingerprint(
    type_id: u64,
    shipped: u64,
    computed: u64,
    signature: Vec<u8>,
    signatures: &mut HashMap<u64, Vec<u8>>,
) -> io::Result<()> {
    if shipped != computed {
        return Err(invalid_data(format!(
            "field-map type {type_id:#018x} ships layout fingerprint {shipped:#018x}, computed {computed:#018x}"
        )));
    }
    if let Some(existing) = signatures.get(&shipped) {
        if existing != &signature {
            return Err(invalid_data(format!(
                "distinct canonical field-map layouts collide at fingerprint {shipped:#018x}"
            )));
        }
    } else {
        signatures.insert(shipped, signature);
    }
    Ok(())
}

fn read_reference_contracts(cursor: &mut io::Cursor<&[u8]>) -> io::Result<Vec<ReferenceContract>> {
    let count = read_u16_le(cursor)?;
    if count == NO_REFERENCE_CONTRACT {
        return Err(invalid_data(
            "field-map reference contract count must be below 65535",
        ));
    }
    let mut contracts = Vec::with_capacity(usize::from(count));
    let mut previous_declared: Option<String> = None;
    for _ in 0..count {
        let declared_type = read_string(cursor)?;
        validate_type_name(&declared_type, "reference contract declaredType")?;
        if previous_declared.as_deref().is_some_and(|previous| {
            ordinal_compare(previous, &declared_type) != std::cmp::Ordering::Less
        }) {
            return Err(invalid_data(
                "reference contracts must be in strict ordinal declaredType order",
            ));
        }
        previous_declared = Some(declared_type.clone());

        let implementer_count = read_u16_le(cursor)? as usize;
        let mut implementers = Vec::with_capacity(implementer_count);
        let mut previous_implementer: Option<String> = None;
        let mut implementer_ids = HashSet::with_capacity(implementer_count);
        for _ in 0..implementer_count {
            let full_name = read_string(cursor)?;
            validate_type_name(&full_name, "reference contract implementer fullName")?;
            if previous_implementer.as_deref().is_some_and(|previous| {
                ordinal_compare(previous, &full_name) != std::cmp::Ordering::Less
            }) {
                return Err(invalid_data(format!(
                    "reference contract {declared_type:?} implementers must be in strict ordinal fullName order"
                )));
            }
            previous_implementer = Some(full_name.clone());
            let type_id = read_u64_le(cursor)?;
            let expected_type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
            if type_id != expected_type_id {
                return Err(invalid_data(format!(
                    "reference implementer {full_name:?} has type ID {type_id:#018x}, but its canonical xxHash64 ID is {expected_type_id:#018x}"
                )));
            }
            if !implementer_ids.insert(type_id) {
                return Err(invalid_data(format!(
                    "reference contract {declared_type:?} repeats implementer type ID {type_id:#018x}"
                )));
            }
            implementers.push(ReferenceImplementer { full_name, type_id });
        }
        contracts.push(ReferenceContract {
            declared_type,
            implementers,
        });
    }
    Ok(contracts)
}

fn read_field_blob_entry(
    cursor: &mut io::Cursor<&[u8]>,
    data: &[u8],
    contracts: &[ReferenceContract],
    owner_kind: SerializedTypeOwnerKind,
    global_type_ids: &mut HashSet<u64>,
    bindings: &mut Vec<ReferenceBinding>,
) -> io::Result<FieldBlobEntry> {
    let type_id = read_u64_le(cursor)?;
    let layout_fingerprint = read_u64_le(cursor)?;
    if layout_fingerprint == 0 {
        return Err(invalid_data(format!(
            "field-map type {type_id:#018x} uses reserved layout fingerprint zero"
        )));
    }
    let network_schema_id = read_u64_le(cursor)?;
    validate_type_id(type_id, global_type_ids)?;

    let blob_size = read_u32_le(cursor)?;
    let blob_alignment = read_u32_le(cursor)?;
    if blob_size > MAX_FIELD_BLOB_SIZE {
        return Err(invalid_data(format!(
            "field-map blob size {blob_size} exceeds the u16-offset layout range"
        )));
    }
    if blob_alignment == 0 || !blob_alignment.is_power_of_two() {
        return Err(invalid_data(format!(
            "field-map blob alignment {blob_alignment} is not a nonzero power of two"
        )));
    }

    let field_count = read_u16_le(cursor)? as usize;
    let mut fields = Vec::with_capacity(field_count);
    for _ in 0..field_count {
        let mut tag = [0u8; 1];
        cursor.read_exact(&mut tag)?;
        let type_tag = tag[0];
        let replication = read_replication_policy(cursor, owner_kind, type_id)?;
        let contract_id = read_contract_id(cursor, type_tag, contracts.len(), "fixed field")?;
        let ecs_offset = read_u16_le(cursor)?;
        let name = read_string(cursor)?;
        let former_names = read_string_list(cursor)?;
        if let Some(contract_id) = contract_id {
            bindings.push(ReferenceBinding {
                owner_kind,
                owner_type_id: type_id,
                field_name: name.clone(),
                role: ReferenceFieldRole::Fixed,
                contract_id,
            });
        }
        fields.push(FieldEntry {
            type_tag,
            replication,
            ecs_offset,
            name,
            former_names,
        });
    }
    validate_fixed_layout(&fields, blob_size, blob_alignment)?;

    let dynamic_count = read_u16_le(cursor)? as usize;
    let mut dynamic_fields = Vec::with_capacity(dynamic_count);
    for _ in 0..dynamic_count {
        let mut kind = [0u8; 1];
        cursor.read_exact(&mut kind)?;
        let kind = DynamicFieldKind::from_u8(kind[0])?;
        let mut tags = [0u8; 3];
        cursor.read_exact(&mut tags)?;
        let replication = read_replication_policy(cursor, owner_kind, type_id)?;
        let direct_reference_tag = direct_dynamic_reference_tag(kind, tags)?;
        let contract_id = read_contract_id(
            cursor,
            direct_reference_tag.unwrap_or(0),
            contracts.len(),
            "dynamic field",
        )?;
        let name = read_string(cursor)?;
        let former_names = read_string_list(cursor)?;
        let (element_layout, element_references) = read_aggregate_layout(cursor, contracts.len())?;
        let (key_layout, key_references) = read_aggregate_layout(cursor, contracts.len())?;
        let (value_layout, value_references) = read_aggregate_layout(cursor, contracts.len())?;

        if !key_references.is_empty() {
            return Err(invalid_data(format!(
                "dynamic field {name} cannot contain reference RID leaves in a dictionary key layout"
            )));
        }
        if let Some(contract_id) = contract_id {
            let role = match kind {
                DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
                    DynamicReferenceRole::Element
                }
                DynamicFieldKind::Dictionary => DynamicReferenceRole::Value,
                DynamicFieldKind::Scalar => {
                    return Err(invalid_data(format!(
                        "dynamic field {name} cannot use a direct reference RID scalar"
                    )));
                }
            };
            bindings.push(ReferenceBinding {
                owner_kind,
                owner_type_id: type_id,
                field_name: name.clone(),
                role: ReferenceFieldRole::Dynamic {
                    role,
                    aggregate_path: None,
                },
                contract_id,
            });
        }
        append_aggregate_reference_bindings(
            bindings,
            owner_kind,
            type_id,
            &name,
            DynamicReferenceRole::Element,
            element_references,
        );
        append_aggregate_reference_bindings(
            bindings,
            owner_kind,
            type_id,
            &name,
            DynamicReferenceRole::Value,
            value_references,
        );

        let field = DynamicFieldEntry {
            kind,
            replication,
            element_tag: tags[0],
            key_tag: tags[1],
            value_tag: tags[2],
            name,
            former_names,
            element_layout,
            key_layout,
            value_layout,
        };
        validate_dynamic_field_tags(&field)?;
        dynamic_fields.push(field);
    }
    validate_script_paths(&fields, &dynamic_fields)?;

    let defaults_len = read_u32_le(cursor)? as usize;
    let remaining = data
        .len()
        .checked_sub(cursor.position() as usize)
        .ok_or_else(|| invalid_data("field-map cursor advanced beyond its input"))?;
    if defaults_len > remaining {
        return Err(invalid_data(
            "field-map declaration-default length exceeds the remaining input",
        ));
    }
    let mut defaults_bytes = vec![0u8; defaults_len];
    cursor.read_exact(&mut defaults_bytes)?;
    let defaults = serde_json::from_slice::<JsonValue>(&defaults_bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let defaults = defaults
        .as_object()
        .ok_or_else(|| invalid_data("field-map declaration defaults must be a JSON object"))?;
    validate_default_keys(defaults, &fields, &dynamic_fields)?;
    validate_reference_defaults(
        defaults,
        &fields,
        &dynamic_fields,
        bindings,
        owner_kind,
        type_id,
    )?;

    let default_blob = encode_fixed_defaults(defaults, &fields, blob_size as usize)?;
    let mut dynamic_defaults = Vec::with_capacity(dynamic_fields.len());
    for field in &dynamic_fields {
        let value = defaults.get(&field.name).ok_or_else(|| {
            invalid_data(format!(
                "missing declaration default for dynamic field {}",
                field.name
            ))
        })?;
        if !has_native_declaration_default(field) {
            continue;
        }
        let toml_value = dynamic_default_to_value(value, field)?;
        let bytes = dynamic_value_to_binary(&toml_value, field).ok_or_else(|| {
            invalid_data(format!(
                "invalid declaration default for dynamic field {}",
                field.name
            ))
        })?;
        if !validate_dynamic_field_payload(&bytes, field) {
            return Err(invalid_data(format!(
                "declaration default for dynamic field {} violates its wire layout",
                field.name
            )));
        }
        dynamic_defaults.push(DynamicFieldDefault {
            name: field.name.clone(),
            bytes,
        });
    }

    let entry = FieldBlobEntry {
        type_id,
        layout_fingerprint,
        network_schema_id,
        blob_size,
        blob_alignment,
        fields,
        dynamic_fields,
        default_blob,
        dynamic_defaults,
    };
    Ok(entry)
}

fn read_replication_policy(
    cursor: &mut io::Cursor<&[u8]>,
    owner_kind: SerializedTypeOwnerKind,
    type_id: u64,
) -> io::Result<ReplicationPolicy> {
    let mut bits = [0u8; 1];
    cursor.read_exact(&mut bits)?;
    let policy = ReplicationPolicy::from_wire_bits(bits[0])?;
    if owner_kind == SerializedTypeOwnerKind::Reference && policy.replicated {
        return Err(invalid_data(format!(
            "reference type {type_id:#018x} cannot declare owner replication policy"
        )));
    }
    Ok(policy)
}

fn direct_dynamic_reference_tag(kind: DynamicFieldKind, tags: [u8; 3]) -> io::Result<Option<u8>> {
    let [element_tag, key_tag, value_tag] = tags;
    if key_tag == FIELD_TAG_REFERENCE_RID {
        return Err(invalid_data(
            "reference RID cannot be used as a dictionary key",
        ));
    }
    let direct = match kind {
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set
            if element_tag == FIELD_TAG_REFERENCE_RID =>
        {
            Some(element_tag)
        }
        DynamicFieldKind::Dictionary if value_tag == FIELD_TAG_REFERENCE_RID => Some(value_tag),
        DynamicFieldKind::Scalar if value_tag == FIELD_TAG_REFERENCE_RID => Some(value_tag),
        _ => None,
    };
    Ok(direct)
}

pub(super) fn read_contract_id(
    cursor: &mut io::Cursor<&[u8]>,
    tag: u8,
    contract_count: usize,
    context: &str,
) -> io::Result<Option<ReferenceContractId>> {
    let raw = read_u16_le(cursor)?;
    if tag == FIELD_TAG_REFERENCE_RID {
        if raw == NO_REFERENCE_CONTRACT {
            return Err(invalid_data(format!(
                "{context} reference RID tag requires a reference contract"
            )));
        }
        if usize::from(raw) >= contract_count {
            return Err(invalid_data(format!(
                "{context} reference contract index {raw} is out of range"
            )));
        }
        return Ok(Some(ReferenceContractId(raw)));
    }
    if raw != NO_REFERENCE_CONTRACT {
        return Err(invalid_data(format!(
            "{context} non-RID tag {tag} must use the no-contract sentinel"
        )));
    }
    Ok(None)
}

fn append_aggregate_reference_bindings(
    bindings: &mut Vec<ReferenceBinding>,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field_name: &str,
    role: DynamicReferenceRole,
    references: Vec<(String, ReferenceContractId)>,
) {
    bindings.extend(
        references
            .into_iter()
            .map(|(aggregate_path, contract_id)| ReferenceBinding {
                owner_kind,
                owner_type_id,
                field_name: field_name.to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role,
                    aggregate_path: Some(aggregate_path),
                },
                contract_id,
            }),
    );
}

fn validate_type_id(type_id: u64, global_ids: &mut HashSet<u64>) -> io::Result<()> {
    if !global_ids.insert(type_id) {
        return Err(invalid_data(format!(
            "field-map type ID {type_id:#018x} is claimed more than once"
        )));
    }
    Ok(())
}

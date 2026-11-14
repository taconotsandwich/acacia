use super::*;

pub(super) fn validate_fixed_layout(
    fields: &[FieldEntry],
    blob_size: u32,
    blob_alignment: u32,
) -> io::Result<()> {
    let mut previous_offset = None;
    let mut previous_end = 0u32;
    let mut required_blob_alignment = 1u32;
    for field in fields {
        let (width, alignment) = fixed_tag_layout(field.type_tag).ok_or_else(|| {
            invalid_data(format!(
                "fixed field {:?} uses unsupported type tag {}",
                field.name, field.type_tag
            ))
        })?;
        let offset = u32::from(field.ecs_offset);
        if previous_offset.is_some_and(|previous| offset < previous) {
            return Err(invalid_data(format!(
                "fixed field {:?} has non-monotonic offset {offset}",
                field.name
            )));
        }
        if offset < previous_end {
            return Err(invalid_data(format!(
                "fixed field {:?} at offset {offset} overlaps the previous field ending at {previous_end}",
                field.name
            )));
        }
        if offset % alignment != 0 {
            return Err(invalid_data(format!(
                "fixed field {:?} offset {offset} is not aligned to {alignment}",
                field.name
            )));
        }
        let end = offset
            .checked_add(width)
            .ok_or_else(|| invalid_data("fixed field layout end overflowed"))?;
        if end > blob_size {
            return Err(invalid_data(format!(
                "fixed field {:?} ends at {end}, beyond blob size {blob_size}",
                field.name
            )));
        }
        previous_offset = Some(offset);
        previous_end = end;
        required_blob_alignment = required_blob_alignment.max(alignment);
    }

    if blob_alignment < required_blob_alignment {
        return Err(invalid_data(format!(
            "field-map blob alignment {blob_alignment} is less than required fixed layout alignment {required_blob_alignment}"
        )));
    }
    if !blob_size.is_multiple_of(blob_alignment) {
        return Err(invalid_data(format!(
            "field-map blob size {blob_size} is not a multiple of blob alignment {blob_alignment}"
        )));
    }
    Ok(())
}

pub(super) fn fixed_tag_layout(tag: u8) -> Option<(u32, u32)> {
    match tag {
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => Some((1, 1)),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => Some((2, 2)),
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => Some((4, 4)),
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 | FIELD_TAG_REFERENCE_RID => {
            Some((8, 8))
        }
        DYNAMIC_TAG_VECTOR2 => Some((8, 4)),
        DYNAMIC_TAG_VECTOR3 => Some((12, 4)),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => Some((16, 4)),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => Some((16, 1)),
        _ => None,
    }
}

pub(super) fn validate_reference_graph(
    contracts: &[ReferenceContract],
    reference_types: &[ReferenceTypeEntry],
    bindings: &[ReferenceBinding],
) -> io::Result<()> {
    let used_contracts = bindings
        .iter()
        .map(|binding| binding.contract_id.0)
        .collect::<HashSet<_>>();
    if used_contracts.len() != contracts.len()
        || (0..contracts.len()).any(|index| !used_contracts.contains(&(index as u16)))
    {
        return Err(invalid_data(
            "field-map contains a reference contract that is not used by any RID role",
        ));
    }

    let reference_names = reference_types
        .iter()
        .map(|entry| (entry.full_name.as_str(), entry.field_blob.type_id))
        .collect::<std::collections::HashMap<_, _>>();
    let implementers = contracts
        .iter()
        .flat_map(|contract| &contract.implementers)
        .map(|implementer| (implementer.full_name.as_str(), implementer.type_id))
        .collect::<HashSet<_>>();
    let concrete_types = reference_names
        .iter()
        .map(|(name, type_id)| (*name, *type_id))
        .collect::<HashSet<_>>();
    if implementers != concrete_types {
        return Err(invalid_data(
            "reference types must exactly match the union of reference contract implementers",
        ));
    }

    let mut binding_keys = HashSet::with_capacity(bindings.len());
    for binding in bindings {
        let key = (
            binding.owner_kind,
            binding.owner_type_id,
            binding.field_name.as_str(),
            &binding.role,
        );
        if !binding_keys.insert(key) {
            return Err(invalid_data(format!(
                "field-map repeats a reference binding for field {:?}",
                binding.field_name
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_type_name(value: &str, context: &str) -> io::Result<()> {
    if !acacia_api_desc::is_canonical_type_name(value) {
        return Err(invalid_data(format!(
            "{context} has invalid canonical type name {value:?}"
        )));
    }
    Ok(())
}

pub(super) fn validate_reference_defaults(
    defaults: &serde_json::Map<String, JsonValue>,
    fields: &[FieldEntry],
    dynamic_fields: &[DynamicFieldEntry],
    bindings: &[ReferenceBinding],
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
) -> io::Result<()> {
    for binding in bindings.iter().filter(|binding| {
        binding.owner_kind == owner_kind && binding.owner_type_id == owner_type_id
    }) {
        let field_default = defaults.get(&binding.field_name).ok_or_else(|| {
            invalid_data(format!(
                "missing declaration default for reference field {}",
                binding.field_name
            ))
        })?;
        match &binding.role {
            ReferenceFieldRole::Fixed => {
                if !is_null_reference_default(field_default) {
                    return Err(invalid_data(format!(
                        "declaration default for reference field {} must be null or RID zero",
                        binding.field_name
                    )));
                }
                if !fields.iter().any(|field| {
                    field.name == binding.field_name && field.type_tag == FIELD_TAG_REFERENCE_RID
                }) {
                    return Err(invalid_data(format!(
                        "reference binding for {} does not match a fixed RID field",
                        binding.field_name
                    )));
                }
            }
            ReferenceFieldRole::Dynamic {
                role,
                aggregate_path,
            } => {
                let field = dynamic_fields
                    .iter()
                    .find(|field| field.name == binding.field_name)
                    .ok_or_else(|| {
                        invalid_data(format!(
                            "reference binding for {} does not match a dynamic field",
                            binding.field_name
                        ))
                    })?;
                validate_dynamic_reference_default(
                    field_default,
                    field,
                    *role,
                    aggregate_path.as_deref(),
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn validate_dynamic_reference_default(
    value: &JsonValue,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    aggregate_path: Option<&str>,
) -> io::Result<()> {
    if aggregate_path.is_none() {
        if value.is_null() {
            return Ok(());
        }
        return Err(invalid_data(format!(
            "declaration default for reference collection {} must be null",
            field.name
        )));
    }
    if value.is_null() {
        return Ok(());
    }
    let path = aggregate_path.expect("checked above");
    let values = match (field.kind, role) {
        (
            DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set,
            DynamicReferenceRole::Element,
        ) => value
            .as_array()
            .ok_or_else(|| invalid_reference_aggregate_default(field))?
            .iter()
            .collect::<Vec<_>>(),
        (DynamicFieldKind::Dictionary, DynamicReferenceRole::Value) => value
            .as_array()
            .ok_or_else(|| invalid_reference_aggregate_default(field))?
            .iter()
            .map(|pair| {
                pair.as_array()
                    .filter(|pair| pair.len() == 2)
                    .map(|pair| &pair[1])
                    .ok_or_else(|| invalid_reference_aggregate_default(field))
            })
            .collect::<io::Result<Vec<_>>>()?,
        (DynamicFieldKind::Scalar, DynamicReferenceRole::Value) => vec![value],
        _ => return Err(invalid_reference_aggregate_default(field)),
    };
    for aggregate in values {
        let leaf = json_dotted_value(aggregate, path)
            .ok_or_else(|| invalid_reference_aggregate_default(field))?;
        if !is_null_reference_default(leaf) {
            return Err(invalid_data(format!(
                "declaration default for reference leaf {}.{} must be null or RID zero",
                field.name, path
            )));
        }
    }
    Ok(())
}

pub(super) fn json_dotted_value<'a>(value: &'a JsonValue, path: &str) -> Option<&'a JsonValue> {
    if let Some(value) = value.as_object()?.get(path) {
        return Some(value);
    }
    let (head, tail) = path.split_once('.').unwrap_or((path, ""));
    let value = value.as_object()?.get(head)?;
    if tail.is_empty() {
        Some(value)
    } else {
        json_dotted_value(value, tail)
    }
}

pub(super) fn is_null_reference_default(value: &JsonValue) -> bool {
    value.is_null() || value.as_u64() == Some(0)
}

pub(super) fn invalid_reference_aggregate_default(field: &DynamicFieldEntry) -> io::Error {
    invalid_data(format!(
        "declaration default for reference-bearing aggregate field {} does not match its layout",
        field.name
    ))
}

pub(super) fn validate_script_paths(
    fields: &[FieldEntry],
    dynamic_fields: &[DynamicFieldEntry],
) -> io::Result<()> {
    let mut accepted = Vec::new();
    for field in fields {
        validate_path(&field.name, "fixed field")?;
        accepted.push(field.name.as_str());
    }
    for field in dynamic_fields {
        validate_path(&field.name, "dynamic field")?;
        accepted.push(field.name.as_str());
    }
    let former_names = fields
        .iter()
        .flat_map(|field| &field.former_names)
        .chain(dynamic_fields.iter().flat_map(|field| &field.former_names));
    for former in former_names {
        validate_path(former, "former field name")?;
        accepted.push(former.as_str());
    }
    if let Some(path) = accepted
        .iter()
        .copied()
        .find(|path| uses_reserved_script_metadata_path(path))
    {
        return Err(invalid_data(format!(
            "script fields contain path {path:?} in the reserved script metadata namespace {RESERVED_SCRIPT_METADATA_PATH:?}"
        )));
    }
    validate_accepted_paths(&accepted, "script fields")
}

pub(super) fn uses_reserved_script_metadata_path(path: &str) -> bool {
    path == RESERVED_SCRIPT_METADATA_PATH
        || path
            .strip_prefix(RESERVED_SCRIPT_METADATA_PATH)
            .is_some_and(|suffix| suffix.starts_with('.'))
}

pub(super) fn validate_path(canonical: &str, label: &str) -> io::Result<()> {
    if !is_valid_dotted_path(canonical) {
        return Err(invalid_data(format!(
            "{label} has invalid canonical path {canonical:?}"
        )));
    }
    Ok(())
}

pub(super) fn ordinal_compare(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

pub(super) fn validate_accepted_paths(paths: &[&str], label: &str) -> io::Result<()> {
    for (index, path) in paths.iter().enumerate() {
        for candidate in &paths[index + 1..] {
            if path == candidate {
                return Err(invalid_data(format!(
                    "{label} path {path:?} is claimed more than once"
                )));
            }
            if is_path_prefix(path, candidate) || is_path_prefix(candidate, path) {
                return Err(invalid_data(format!(
                    "{label} paths {path:?} and {candidate:?} have a prefix collision"
                )));
            }
        }
    }
    Ok(())
}

pub(super) fn is_path_prefix(prefix: &str, path: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|suffix| suffix.starts_with('.'))
}

pub(super) fn validate_default_keys(
    defaults: &serde_json::Map<String, JsonValue>,
    fields: &[FieldEntry],
    dynamic_fields: &[DynamicFieldEntry],
) -> io::Result<()> {
    let expected = fields
        .iter()
        .map(|field| field.name.as_str())
        .chain(dynamic_fields.iter().map(|field| field.name.as_str()))
        .collect::<HashSet<_>>();
    if defaults.len() != expected.len() {
        return Err(invalid_data(
            "field-map declaration defaults must contain exactly the canonical field paths",
        ));
    }
    if let Some(unexpected) = defaults
        .keys()
        .find(|name| !expected.contains(name.as_str()))
    {
        return Err(invalid_data(format!(
            "field-map declaration defaults contain non-canonical field {unexpected:?}"
        )));
    }
    if let Some(missing) = expected.iter().find(|name| !defaults.contains_key(**name)) {
        return Err(invalid_data(format!(
            "field-map declaration defaults are missing canonical field {missing:?}"
        )));
    }
    Ok(())
}

pub(super) fn invalid_data(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(super) fn validate_dynamic_field_tags(field: &DynamicFieldEntry) -> io::Result<()> {
    let invalid = |reason: String| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("dynamic field {} {reason}", field.name),
        )
    };
    let require_supported = |tag: u8, layout: &[AggregateLeaf], role: &str| {
        validate_dynamic_role(tag, layout)
            .map_err(|reason| invalid(format!("uses invalid {role} role: {reason}")))
    };
    let require_unused = |tag: u8, layout: &[AggregateLeaf], role: &str| {
        (tag == 0 && layout.is_empty())
            .then_some(())
            .ok_or_else(|| {
                invalid(format!(
                    "must set unused {role} tag to 0 and its layout empty, found tag {tag} with {} leaves",
                    layout.len()
                ))
            })
    };

    match field.kind {
        DynamicFieldKind::Scalar => {
            require_unused(field.element_tag, &field.element_layout, "element")?;
            require_unused(field.key_tag, &field.key_layout, "key")?;
            require_supported(field.value_tag, &field.value_layout, "value")?;
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            require_supported(field.element_tag, &field.element_layout, "element")?;
            require_unused(field.key_tag, &field.key_layout, "key")?;
            require_unused(field.value_tag, &field.value_layout, "value")?;
        }
        DynamicFieldKind::Dictionary => {
            require_unused(field.element_tag, &field.element_layout, "element")?;
            if !is_supported_dictionary_key_tag(field.key_tag, &field.key_layout) {
                return Err(invalid(format!(
                    "uses unsupported dictionary key tag {}",
                    field.key_tag
                )));
            }
            require_supported(field.key_tag, &field.key_layout, "key")?;
            require_supported(field.value_tag, &field.value_layout, "value")?;
        }
        DynamicFieldKind::Set => {
            require_supported(field.element_tag, &field.element_layout, "element")?;
            require_unused(field.key_tag, &field.key_layout, "key")?;
            require_unused(field.value_tag, &field.value_layout, "value")?;
        }
    }
    Ok(())
}

pub(super) fn is_supported_dynamic_scalar_tag(tag: u8) -> bool {
    matches!(
        tag,
        DYNAMIC_TAG_F32
            | DYNAMIC_TAG_I32
            | DYNAMIC_TAG_BOOL
            | DYNAMIC_TAG_F64
            | DYNAMIC_TAG_I64
            | DYNAMIC_TAG_I16
            | DYNAMIC_TAG_U32
            | DYNAMIC_TAG_U64
            | DYNAMIC_TAG_VECTOR2
            | DYNAMIC_TAG_VECTOR3
            | DYNAMIC_TAG_VECTOR4
            | DYNAMIC_TAG_QUATERNION
            | DYNAMIC_TAG_U8
            | DYNAMIC_TAG_STRING
            | DYNAMIC_TAG_I8
            | DYNAMIC_TAG_U16
            | DYNAMIC_TAG_CHAR
            | FIELD_TAG_ASSET_REF
            | FIELD_TAG_NODE_REF
            | FIELD_TAG_REFERENCE_RID
    )
}

pub(super) fn is_supported_dictionary_key_tag(tag: u8, layout: &[AggregateLeaf]) -> bool {
    (tag == DYNAMIC_TAG_AGGREGATE && !layout.is_empty())
        || (is_supported_dynamic_scalar_tag(tag)
            && !matches!(
                tag,
                FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF | FIELD_TAG_REFERENCE_RID
            ))
}

pub(super) fn validate_dynamic_role(tag: u8, layout: &[AggregateLeaf]) -> Result<(), String> {
    if tag == DYNAMIC_TAG_AGGREGATE {
        if layout.is_empty() {
            return Err("aggregate tag 19 requires a nonempty layout".to_owned());
        }
        return validate_aggregate_layout(layout);
    }
    if !layout.is_empty() {
        return Err(format!("non-aggregate tag {tag} requires an empty layout"));
    }
    is_supported_dynamic_scalar_tag(tag)
        .then_some(())
        .ok_or_else(|| format!("unsupported tag {tag}"))
}

pub(super) fn validate_aggregate_layout(layout: &[AggregateLeaf]) -> Result<(), String> {
    let mut paths = Vec::new();
    for leaf in layout {
        validate_path(&leaf.path, "aggregate leaf").map_err(|error| error.to_string())?;
        paths.push(leaf.path.as_str());
        if !is_supported_dynamic_scalar_tag(leaf.tag) {
            return Err(format!(
                "leaf {} uses unsupported scalar tag {}",
                leaf.path, leaf.tag
            ));
        }
    }
    for former in layout.iter().flat_map(|leaf| &leaf.former_names) {
        validate_path(former, "former aggregate leaf name").map_err(|error| error.to_string())?;
        paths.push(former.as_str());
    }
    validate_accepted_paths(&paths, "aggregate layout").map_err(|error| error.to_string())
}

pub(super) fn is_valid_dotted_path(path: &str) -> bool {
    !path.is_empty() && path.split('.').all(|segment| !segment.is_empty())
}

pub(super) fn has_native_declaration_default(field: &DynamicFieldEntry) -> bool {
    match field.kind {
        DynamicFieldKind::Scalar => {
            matches!(field.value_tag, DYNAMIC_TAG_STRING | DYNAMIC_TAG_AGGREGATE)
        }
        DynamicFieldKind::Array
        | DynamicFieldKind::List
        | DynamicFieldKind::Dictionary
        | DynamicFieldKind::Set => true,
    }
}

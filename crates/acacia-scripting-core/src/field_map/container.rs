//! `field_map.bin` container: the versioned header (`ACSF` magic + version)
//! and the per-type blob table that the Weaver emits with the woven assembly. Parsing
//! yields the complete [`FieldMapMetadata`] document registered at engine startup.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::path::Path;

use serde_json::Value as JsonValue;

use crate::reference_table::{reference_layout_fingerprint, script_packet_layout_fingerprint};

use super::dynamic_field::{
    dictionary_row, dynamic_toml_to_binary, null_toml_value, validate_dynamic_field_payload,
};
use super::types::{
    AggregateLeaf, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole,
    FieldBlobEntry, FieldEntry, FieldMapMetadata, ReferenceBinding, ReferenceContract,
    ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry,
    ReplicationPolicy, SerializedTypeOwnerKind, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL,
    DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32,
    DYNAMIC_TAG_I64, DYNAMIC_TAG_I8, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16,
    DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_U8, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID,
    MAX_REFERENCE_RID, VERSION,
};

pub(crate) const MAGIC: &[u8; 4] = b"ACSF";
const MAX_FIELD_BLOB_SIZE: u32 = u16::MAX as u32 + 17;
const RESERVED_SCRIPT_METADATA_PATH: &str = "__acacia";
const NO_REFERENCE_CONTRACT: u16 = u16::MAX;
type AggregateLayout = (Vec<AggregateLeaf>, Vec<(String, ReferenceContractId)>);

/// Load `field_map.bin` from the given path.
/// Returns empty metadata if the file does not exist.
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
    if version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported field_map version: {version}"),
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
    let resource = super::resource::FieldMapResource::from_metadata(metadata.clone());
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
        let computed_network_schema_id = super::canonical_network_schema_id_with_contracts(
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
    let type_alias_count = read_u16_le(cursor)? as usize;
    let mut type_aliases = Vec::with_capacity(type_alias_count);
    for _ in 0..type_alias_count {
        type_aliases.push(read_u64_le(cursor)?);
    }
    validate_type_ids(type_id, &type_aliases, global_type_ids)?;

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
        let aliases = read_alias_vector(cursor)?;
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
            aliases,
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
        let aliases = read_alias_vector(cursor)?;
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
            aliases,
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
        let toml_value = dynamic_default_to_toml(value, field)?;
        let bytes = dynamic_toml_to_binary(&toml_value, field).ok_or_else(|| {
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
        type_aliases,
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

fn read_contract_id(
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

fn validate_type_ids(
    type_id: u64,
    aliases: &[u64],
    global_ids: &mut HashSet<u64>,
) -> io::Result<()> {
    if aliases.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid_data(
            "field-map type aliases must be strictly numerically ascending",
        ));
    }
    if aliases.contains(&type_id) {
        return Err(invalid_data(
            "field-map type alias must differ from its canonical type ID",
        ));
    }
    for candidate in std::iter::once(type_id).chain(aliases.iter().copied()) {
        if !global_ids.insert(candidate) {
            return Err(invalid_data(format!(
                "field-map type ID {candidate:#018x} is claimed more than once"
            )));
        }
    }
    Ok(())
}

fn validate_fixed_layout(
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

fn fixed_tag_layout(tag: u8) -> Option<(u32, u32)> {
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

fn validate_reference_graph(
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

fn validate_type_name(value: &str, context: &str) -> io::Result<()> {
    if !is_valid_dotted_path(value)
        || value.split('.').any(|segment| {
            let mut characters = segment.chars();
            !characters
                .next()
                .is_some_and(|character| character == '_' || character.is_alphabetic())
                || characters.any(|character| character != '_' && !character.is_alphanumeric())
        })
    {
        return Err(invalid_data(format!(
            "{context} has invalid dotted type name {value:?}"
        )));
    }
    Ok(())
}

fn validate_reference_defaults(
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

fn validate_dynamic_reference_default(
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

fn json_dotted_value<'a>(value: &'a JsonValue, path: &str) -> Option<&'a JsonValue> {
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

fn is_null_reference_default(value: &JsonValue) -> bool {
    value.is_null() || value.as_u64() == Some(0)
}

fn invalid_reference_aggregate_default(field: &DynamicFieldEntry) -> io::Error {
    invalid_data(format!(
        "declaration default for reference-bearing aggregate field {} does not match its layout",
        field.name
    ))
}

fn validate_script_paths(
    fields: &[FieldEntry],
    dynamic_fields: &[DynamicFieldEntry],
) -> io::Result<()> {
    let mut accepted = Vec::new();
    for field in fields {
        validate_path_and_aliases(&field.name, &field.aliases, "fixed field")?;
        accepted.push(field.name.as_str());
        accepted.extend(field.aliases.iter().map(String::as_str));
    }
    for field in dynamic_fields {
        validate_path_and_aliases(&field.name, &field.aliases, "dynamic field")?;
        accepted.push(field.name.as_str());
        accepted.extend(field.aliases.iter().map(String::as_str));
    }
    if let Some(path) = accepted
        .iter()
        .copied()
        .find(|path| uses_reserved_script_metadata_path(path))
    {
        return Err(invalid_data(format!(
            "script fields contain accepted path {path:?} in the reserved script metadata namespace {RESERVED_SCRIPT_METADATA_PATH:?}"
        )));
    }
    validate_accepted_paths(&accepted, "script fields")
}

fn uses_reserved_script_metadata_path(path: &str) -> bool {
    path == RESERVED_SCRIPT_METADATA_PATH
        || path
            .strip_prefix(RESERVED_SCRIPT_METADATA_PATH)
            .is_some_and(|suffix| suffix.starts_with('.'))
}

fn validate_path_and_aliases(canonical: &str, aliases: &[String], label: &str) -> io::Result<()> {
    if !is_valid_dotted_path(canonical) {
        return Err(invalid_data(format!(
            "{label} has invalid canonical path {canonical:?}"
        )));
    }
    if aliases
        .windows(2)
        .any(|pair| ordinal_compare(pair[0].as_str(), pair[1].as_str()) != std::cmp::Ordering::Less)
    {
        return Err(invalid_data(format!(
            "{label} aliases must be strictly ordinal ascending"
        )));
    }
    for alias in aliases {
        if !is_valid_dotted_path(alias) {
            return Err(invalid_data(format!(
                "{label} has invalid alias path {alias:?}"
            )));
        }
        if alias == canonical {
            return Err(invalid_data(format!(
                "{label} alias {alias:?} equals its canonical path"
            )));
        }
    }
    Ok(())
}

fn ordinal_compare(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn validate_accepted_paths(paths: &[&str], label: &str) -> io::Result<()> {
    for (index, path) in paths.iter().enumerate() {
        for candidate in &paths[index + 1..] {
            if path == candidate {
                return Err(invalid_data(format!(
                    "{label} accepted path {path:?} is claimed more than once"
                )));
            }
            if is_path_prefix(path, candidate) || is_path_prefix(candidate, path) {
                return Err(invalid_data(format!(
                    "{label} accepted paths {path:?} and {candidate:?} have a prefix collision"
                )));
            }
        }
    }
    Ok(())
}

fn is_path_prefix(prefix: &str, path: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|suffix| suffix.starts_with('.'))
}

fn validate_default_keys(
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

fn invalid_data(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn validate_dynamic_field_tags(field: &DynamicFieldEntry) -> io::Result<()> {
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

fn is_supported_dynamic_scalar_tag(tag: u8) -> bool {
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

fn is_supported_dictionary_key_tag(tag: u8, layout: &[AggregateLeaf]) -> bool {
    (tag == DYNAMIC_TAG_AGGREGATE && !layout.is_empty())
        || (is_supported_dynamic_scalar_tag(tag)
            && !matches!(
                tag,
                FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF | FIELD_TAG_REFERENCE_RID
            ))
}

fn validate_dynamic_role(tag: u8, layout: &[AggregateLeaf]) -> Result<(), String> {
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

fn validate_aggregate_layout(layout: &[AggregateLeaf]) -> Result<(), String> {
    let mut paths = Vec::new();
    for leaf in layout {
        validate_path_and_aliases(&leaf.path, &leaf.aliases, "aggregate leaf")
            .map_err(|error| error.to_string())?;
        paths.push(leaf.path.as_str());
        paths.extend(leaf.aliases.iter().map(String::as_str));
        if !is_supported_dynamic_scalar_tag(leaf.tag) {
            return Err(format!(
                "leaf {} uses unsupported scalar tag {}",
                leaf.path, leaf.tag
            ));
        }
    }
    validate_accepted_paths(&paths, "aggregate layout").map_err(|error| error.to_string())
}

fn is_valid_dotted_path(path: &str) -> bool {
    !path.is_empty() && path.split('.').all(|segment| !segment.is_empty())
}

fn has_native_declaration_default(field: &DynamicFieldEntry) -> bool {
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

fn encode_fixed_defaults(
    defaults: &serde_json::Map<String, JsonValue>,
    fields: &[FieldEntry],
    blob_size: usize,
) -> io::Result<Vec<u8>> {
    let mut blob = vec![0u8; blob_size];
    for field in fields {
        let value = defaults.get(&field.name).ok_or_else(|| {
            invalid_default(field, "is missing from the declaration-default object")
        })?;
        let offset = field.ecs_offset as usize;
        match field.type_tag {
            0 => {
                let value = json_f64(value, field)?;
                let value = value as f32;
                if !value.is_finite() {
                    return Err(invalid_default(field, "is outside the finite f32 range"));
                }
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            1 => {
                let value = value
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be an i32"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            2 => {
                let value = value
                    .as_bool()
                    .ok_or_else(|| invalid_default(field, "must be a boolean"))?;
                write_fixed(&mut blob, offset, &[u8::from(value)], field)?;
            }
            3 => {
                let value = json_f64(value, field)?;
                if !value.is_finite() {
                    return Err(invalid_default(field, "must be a finite f64"));
                }
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            4 => {
                let value = value
                    .as_i64()
                    .ok_or_else(|| invalid_default(field, "must be an i64"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            5 => {
                let value = value
                    .as_i64()
                    .and_then(|value| i16::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be an i16"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            6 => {
                let value = value
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be a u32"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            7 => {
                let value = value
                    .as_u64()
                    .ok_or_else(|| invalid_default(field, "must be a u64"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            8 => encode_float_vector(value, field, 2, &mut blob, offset)?,
            9 => encode_float_vector(value, field, 3, &mut blob, offset)?,
            10 | 11 => encode_float_vector(value, field, 4, &mut blob, offset)?,
            12 => {
                let value = value
                    .as_u64()
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be a u8"))?;
                write_fixed(&mut blob, offset, &[value], field)?;
            }
            DYNAMIC_TAG_I8 => {
                let value = value
                    .as_i64()
                    .and_then(|value| i8::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be an i8"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => {
                let value = value
                    .as_u64()
                    .and_then(|value| u16::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be a u16"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
                if value.is_null() {
                    write_fixed(&mut blob, offset, &[0; 16], field)?;
                } else {
                    let text = value
                        .as_str()
                        .ok_or_else(|| invalid_default(field, "must be null or a UUID string"))?;
                    if text.is_empty() {
                        write_fixed(&mut blob, offset, &[0; 16], field)?;
                    } else {
                        let uuid = uuid::Uuid::parse_str(text)
                            .map_err(|_| invalid_default(field, "contains an invalid UUID"))?;
                        write_fixed(&mut blob, offset, uuid.as_bytes(), field)?;
                    }
                }
            }
            FIELD_TAG_REFERENCE_RID => {
                if !is_null_reference_default(value) {
                    return Err(invalid_default(field, "must be null or RID zero"));
                }
                write_fixed(&mut blob, offset, &0u64.to_le_bytes(), field)?;
            }
            tag => {
                return Err(invalid_default(
                    field,
                    &format!("uses unsupported fixed type tag {tag}"),
                ));
            }
        }
    }
    Ok(blob)
}

fn encode_float_vector(
    value: &JsonValue,
    field: &FieldEntry,
    component_count: usize,
    blob: &mut [u8],
    offset: usize,
) -> io::Result<()> {
    let values = value
        .as_array()
        .filter(|values| values.len() == component_count)
        .ok_or_else(|| {
            invalid_default(
                field,
                &format!("must be an array of exactly {component_count} numbers"),
            )
        })?;
    let mut encoded = Vec::with_capacity(component_count * 4);
    for value in values {
        let value = json_f64(value, field)? as f32;
        if !value.is_finite() {
            return Err(invalid_default(
                field,
                "contains a component outside the finite f32 range",
            ));
        }
        encoded.extend_from_slice(&value.to_le_bytes());
    }
    write_fixed(blob, offset, &encoded, field)
}

fn json_f64(value: &JsonValue, field: &FieldEntry) -> io::Result<f64> {
    value
        .as_f64()
        .ok_or_else(|| invalid_default(field, "must be a JSON number"))
}

fn write_fixed(blob: &mut [u8], offset: usize, bytes: &[u8], field: &FieldEntry) -> io::Result<()> {
    let end = offset
        .checked_add(bytes.len())
        .filter(|end| *end <= blob.len())
        .ok_or_else(|| invalid_default(field, "does not fit in the declared fixed blob layout"))?;
    blob[offset..end].copy_from_slice(bytes);
    Ok(())
}

fn invalid_default(field: &FieldEntry, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "declaration default for fixed field {} {reason}",
            field.name
        ),
    )
}

fn dynamic_default_to_toml(
    value: &JsonValue,
    field: &DynamicFieldEntry,
) -> io::Result<toml::Value> {
    if value.is_null() {
        return Ok(null_toml_value());
    }

    match field.kind {
        DynamicFieldKind::Scalar => json_role_to_toml(value, field.value_tag, &field.value_layout),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            let values = value.as_array().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "declaration default for {} must be an array or null",
                        field.name
                    ),
                )
            })?;
            values
                .iter()
                .map(|value| json_role_to_toml(value, field.element_tag, &field.element_layout))
                .collect::<io::Result<Vec<_>>>()
                .map(toml::Value::Array)
        }
        DynamicFieldKind::Dictionary => {
            let pairs = value.as_array().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "declaration default for {} must be an array or null",
                        field.name
                    ),
                )
            })?;
            pairs
                .iter()
                .map(|pair| {
                    let pair = pair
                        .as_array()
                        .filter(|pair| pair.len() == 2)
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!(
                                    "declaration default for {} has an invalid pair",
                                    field.name
                                ),
                            )
                        })?;
                    Ok(dictionary_row(
                        json_role_to_toml(&pair[0], field.key_tag, &field.key_layout)?,
                        json_role_to_toml(&pair[1], field.value_tag, &field.value_layout)?,
                    ))
                })
                .collect::<io::Result<Vec<_>>>()
                .map(toml::Value::Array)
        }
    }
}

fn json_role_to_toml(
    value: &JsonValue,
    tag: u8,
    layout: &[AggregateLeaf],
) -> io::Result<toml::Value> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return json_scalar_to_toml(value, tag);
    }
    json_aggregate_to_toml(value, layout)
}

fn json_aggregate_to_toml(value: &JsonValue, layout: &[AggregateLeaf]) -> io::Result<toml::Value> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid_dynamic_scalar(DYNAMIC_TAG_AGGREGATE, "must be an object"))?;
    let mut flattened = std::collections::BTreeMap::new();
    flatten_json_object(object, "", &mut flattened)?;
    if flattened.len() != layout.len() {
        return Err(invalid_dynamic_scalar(
            DYNAMIC_TAG_AGGREGATE,
            "must contain exactly the declared aggregate leaves",
        ));
    }

    let mut table = toml::Table::new();
    for leaf in layout {
        let leaf_value = flattened.get(leaf.path.as_str()).ok_or_else(|| {
            invalid_dynamic_scalar(
                DYNAMIC_TAG_AGGREGATE,
                &format!("is missing aggregate leaf {}", leaf.path),
            )
        })?;
        table.insert(
            leaf.path.clone(),
            json_scalar_to_toml(leaf_value, leaf.tag)?,
        );
    }
    Ok(toml::Value::Table(table))
}

fn flatten_json_object<'a>(
    object: &'a serde_json::Map<String, JsonValue>,
    prefix: &str,
    flattened: &mut std::collections::BTreeMap<String, &'a JsonValue>,
) -> io::Result<()> {
    for (name, value) in object {
        if name.is_empty() {
            return Err(invalid_dynamic_scalar(
                DYNAMIC_TAG_AGGREGATE,
                "contains an empty member name",
            ));
        }
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        if let Some(nested) = value.as_object() {
            flatten_json_object(nested, &path, flattened)?;
        } else if flattened.insert(path.clone(), value).is_some() {
            return Err(invalid_dynamic_scalar(
                DYNAMIC_TAG_AGGREGATE,
                &format!("contains duplicate aggregate leaf {path}"),
            ));
        }
    }
    Ok(())
}

fn json_scalar_to_toml(value: &JsonValue, tag: u8) -> io::Result<toml::Value> {
    if value.is_null() {
        return if matches!(
            tag,
            DYNAMIC_TAG_STRING | FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF | FIELD_TAG_REFERENCE_RID
        ) {
            Ok(null_toml_value())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("null is not valid for dynamic scalar tag {tag}"),
            ))
        };
    }

    match tag {
        DYNAMIC_TAG_F32 => {
            let value = value.as_f64().filter(|value| (*value as f32).is_finite());
            value
                .map(toml::Value::Float)
                .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a finite f32"))
        }
        DYNAMIC_TAG_I32 => integer_in_range::<i32>(value, tag),
        DYNAMIC_TAG_BOOL => value
            .as_bool()
            .map(toml::Value::Boolean)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a boolean")),
        DYNAMIC_TAG_F64 => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(toml::Value::Float)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a finite f64")),
        DYNAMIC_TAG_I64 => value
            .as_i64()
            .map(toml::Value::Integer)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be an i64")),
        DYNAMIC_TAG_I16 => integer_in_range::<i16>(value, tag),
        DYNAMIC_TAG_U32 => unsigned_in_range::<u32>(value, tag),
        DYNAMIC_TAG_U64 => value
            .as_u64()
            .map(super::types::u64_to_toml)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a u64")),
        DYNAMIC_TAG_VECTOR2 => json_float_vector_to_toml(value, tag, 2),
        DYNAMIC_TAG_VECTOR3 => json_float_vector_to_toml(value, tag, 3),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => json_float_vector_to_toml(value, tag, 4),
        DYNAMIC_TAG_U8 => unsigned_in_range::<u8>(value, tag),
        DYNAMIC_TAG_STRING => value
            .as_str()
            .map(|value| toml::Value::String(value.to_owned()))
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a string")),
        DYNAMIC_TAG_I8 => integer_in_range::<i8>(value, tag),
        DYNAMIC_TAG_U16 => unsigned_in_range::<u16>(value, tag),
        DYNAMIC_TAG_CHAR => unsigned_in_range::<u16>(value, tag),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
            let text = value
                .as_str()
                .ok_or_else(|| invalid_dynamic_scalar(tag, "must be null or a UUID string"))?;
            if !text.is_empty() {
                uuid::Uuid::parse_str(text)
                    .map_err(|_| invalid_dynamic_scalar(tag, "contains an invalid UUID"))?;
            }
            Ok(toml::Value::String(text.to_owned()))
        }
        FIELD_TAG_REFERENCE_RID => {
            let rid = value
                .as_u64()
                .filter(|rid| *rid <= MAX_REFERENCE_RID)
                .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a reference RID"))?;
            Ok(toml::Value::Integer(rid as i64))
        }
        _ => Err(invalid_dynamic_scalar(tag, "uses an unsupported tag")),
    }
}

fn json_float_vector_to_toml(
    value: &JsonValue,
    tag: u8,
    component_count: usize,
) -> io::Result<toml::Value> {
    let components = value
        .as_array()
        .filter(|components| components.len() == component_count)
        .ok_or_else(|| {
            invalid_dynamic_scalar(
                tag,
                &format!("must be an array of exactly {component_count} numbers"),
            )
        })?;
    let mut values = Vec::with_capacity(component_count);
    for component in components {
        let component = component
            .as_f64()
            .map(|component| component as f32)
            .filter(|component| component.is_finite())
            .ok_or_else(|| {
                invalid_dynamic_scalar(tag, "contains a component outside the finite f32 range")
            })?;
        values.push(toml::Value::Float(component as f64));
    }
    Ok(toml::Value::Array(values))
}

fn integer_in_range<T>(value: &JsonValue, tag: u8) -> io::Result<toml::Value>
where
    T: TryFrom<i64>,
{
    value
        .as_i64()
        .filter(|value| T::try_from(*value).is_ok())
        .map(toml::Value::Integer)
        .ok_or_else(|| invalid_dynamic_scalar(tag, "is outside the signed integer range"))
}

fn unsigned_in_range<T>(value: &JsonValue, tag: u8) -> io::Result<toml::Value>
where
    T: TryFrom<u64>,
{
    value
        .as_u64()
        .filter(|value| T::try_from(*value).is_ok())
        .and_then(|value| i64::try_from(value).ok())
        .map(toml::Value::Integer)
        .ok_or_else(|| invalid_dynamic_scalar(tag, "is outside the unsigned integer range"))
}

fn invalid_dynamic_scalar(tag: u8, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("declaration default for dynamic scalar tag {tag} {reason}"),
    )
}

fn read_aggregate_layout(
    cursor: &mut io::Cursor<&[u8]>,
    contract_count: usize,
) -> io::Result<AggregateLayout> {
    let leaf_count = read_u16_le(cursor)? as usize;
    let mut leaves = Vec::with_capacity(leaf_count);
    let mut references = Vec::new();
    for _ in 0..leaf_count {
        let mut tag = [0u8; 1];
        cursor.read_exact(&mut tag)?;
        let contract_id = read_contract_id(cursor, tag[0], contract_count, "aggregate leaf")?;
        let path = read_string(cursor)?;
        let aliases = read_alias_vector(cursor)?;
        if let Some(contract_id) = contract_id {
            references.push((path.clone(), contract_id));
        }
        leaves.push(AggregateLeaf {
            path,
            tag: tag[0],
            aliases,
        });
    }
    Ok((leaves, references))
}

fn read_alias_vector(r: &mut impl Read) -> io::Result<Vec<String>> {
    let count = read_u16_le(r)? as usize;
    let mut aliases = Vec::with_capacity(count);
    for _ in 0..count {
        aliases.push(read_string(r)?);
    }
    Ok(aliases)
}

fn read_string(r: &mut impl Read) -> io::Result<String> {
    let length = read_u16_le(r)? as usize;
    let mut bytes = vec![0u8; length];
    r.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn read_u16_le(r: &mut impl Read) -> io::Result<u16> {
    let mut buf = [0u8; 2];
    r.read_exact(&mut buf)?;
    Ok(u16::from_le_bytes(buf))
}

fn read_u32_le(r: &mut impl Read) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_u64_le(r: &mut impl Read) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

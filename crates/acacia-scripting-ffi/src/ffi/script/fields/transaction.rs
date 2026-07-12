use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::{
    element_fixed_size, validate_dynamic_field_payload, FieldMapResource, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{DynamicFieldValue, DynamicScriptFields};
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, StatusCode};

use super::reject_generic_reference_write;

const TRANSACTION_HEADER_LEN: usize = 12;
const ENTRY_HEADER_LEN: usize = 16;
const TRANSACTION_MAGIC: &[u8; 4] = b"ACRW";
const TRANSACTION_VERSION: u16 = 1;
const STORAGE_FIXED: u8 = 0;
const STORAGE_DYNAMIC: u8 = 1;
const FIXED_KIND: u8 = u8::MAX;

#[derive(Debug)]
struct RootWrite<'a> {
    storage: u8,
    kind: u8,
    element_or_fixed_tag: u8,
    key_tag: u8,
    value_tag: u8,
    encoding: u8,
    expected_offset: u16,
    name: &'a str,
    payload: &'a [u8],
}

fn invalid_transaction(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

fn read_u16(bytes: &[u8], position: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(position..position + 2)?.try_into().ok()?,
    ))
}

fn read_u32(bytes: &[u8], position: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(position..position + 4)?.try_into().ok()?,
    ))
}

fn parse_transaction(bytes: &[u8]) -> Result<Vec<RootWrite<'_>>, StatusCode> {
    if bytes.len() < TRANSACTION_HEADER_LEN || bytes.get(..4) != Some(TRANSACTION_MAGIC) {
        return Err(invalid_transaction(
            "invalid aggregate-root transaction header",
        ));
    }
    if read_u16(bytes, 4) != Some(TRANSACTION_VERSION) || read_u16(bytes, 6) != Some(0) {
        return Err(invalid_transaction(
            "unsupported aggregate-root transaction version",
        ));
    }
    let count = read_u32(bytes, 8)
        .and_then(|count| usize::try_from(count).ok())
        .ok_or_else(|| invalid_transaction("invalid aggregate-root transaction count"))?;
    if count > (bytes.len() - TRANSACTION_HEADER_LEN) / ENTRY_HEADER_LEN {
        return Err(invalid_transaction(
            "aggregate-root transaction entry count is truncated",
        ));
    }

    let mut writes = Vec::with_capacity(count);
    let mut position = TRANSACTION_HEADER_LEN;
    for _ in 0..count {
        let header = bytes
            .get(position..position + ENTRY_HEADER_LEN)
            .ok_or_else(|| invalid_transaction("aggregate-root transaction entry is truncated"))?;
        position += ENTRY_HEADER_LEN;

        let storage = header[0];
        if !matches!(storage, STORAGE_FIXED | STORAGE_DYNAMIC) {
            return Err(invalid_transaction(
                "aggregate-root transaction has an invalid storage kind",
            ));
        }
        let expected_offset = u16::from_le_bytes([header[6], header[7]]);
        let name_len = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
        let payload_len = u32::from_le_bytes(header[12..16].try_into().unwrap()) as usize;
        let name_end = position
            .checked_add(name_len)
            .ok_or_else(|| invalid_transaction("aggregate-root field name length overflow"))?;
        let payload_end = name_end
            .checked_add(payload_len)
            .ok_or_else(|| invalid_transaction("aggregate-root payload length overflow"))?;
        let name = std::str::from_utf8(
            bytes
                .get(position..name_end)
                .ok_or_else(|| invalid_transaction("aggregate-root field name is truncated"))?,
        )
        .map_err(|_| invalid_transaction("aggregate-root field name is not valid UTF-8"))?;
        if name.is_empty() {
            return Err(invalid_transaction("aggregate-root field name is empty"));
        }
        let payload = bytes
            .get(name_end..payload_end)
            .ok_or_else(|| invalid_transaction("aggregate-root field payload is truncated"))?;
        position = payload_end;

        if writes
            .iter()
            .any(|write: &RootWrite<'_>| write.name == name)
        {
            return Err(invalid_transaction(
                "aggregate-root transaction contains a duplicate field",
            ));
        }
        writes.push(RootWrite {
            storage,
            kind: header[1],
            element_or_fixed_tag: header[2],
            key_tag: header[3],
            value_tag: header[4],
            encoding: header[5],
            expected_offset,
            name,
            payload,
        });
    }
    if position != bytes.len() {
        return Err(invalid_transaction(
            "aggregate-root transaction has trailing bytes",
        ));
    }
    Ok(writes)
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_commit_aggregate_root_fields(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    transaction_ptr: *const u8,
    transaction_len: i32,
) -> StatusCode {
    if transaction_len < 0 || (transaction_len > 0 && transaction_ptr.is_null()) {
        return invalid_transaction("invalid aggregate-root transaction pointer or length");
    }
    let transaction = if transaction_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(transaction_ptr, transaction_len as usize) }
    };
    let writes = match parse_transaction(transaction) {
        Ok(writes) => writes,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let entity = acacia_core::Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let type_id = ScriptTypeId::from(type_id);
        let (script_component_id, blob_component_id, blob_size) = {
            let Some(type_map) = world.get_resource::<ScriptTypeMap>() else {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            };
            let Some(script_component_id) = type_map.component_id(type_id) else {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            };
            (
                script_component_id,
                type_map.field_blob_component_id(type_id),
                type_map.field_blob_size(type_id),
            )
        };
        if !world.has_component_by_id(entity, script_component_id) {
            set_last_error("script not found on entity");
            return StatusCode::ScriptNotFound;
        }

        let has_fixed = writes.iter().any(|write| write.storage == STORAGE_FIXED);
        let has_dynamic = writes.iter().any(|write| write.storage == STORAGE_DYNAMIC);
        let mut fixed_blob = if has_fixed {
            let Some(blob_component_id) = blob_component_id else {
                return invalid_transaction("aggregate-root fixed field has no registered blob");
            };
            let mut blob = vec![0; blob_size];
            if unsafe {
                world.get_component_bytes_by_id(
                    entity,
                    blob_component_id,
                    blob.as_mut_ptr(),
                    blob.len(),
                )
            } != Some(blob.len())
            {
                set_last_error("script field blob is not present on this entity");
                return StatusCode::ComponentNotFound;
            }
            Some(blob)
        } else {
            None
        };
        if has_dynamic && world.get_component::<DynamicScriptFields>(entity).is_none() {
            set_last_error("dynamic script fields are not present on this entity");
            return StatusCode::ComponentNotFound;
        }

        {
            let Some(field_map_entry) = world
                .get_resource::<FieldMapResource>()
                .and_then(|map| map.get_by_id(type_id.0))
            else {
                set_last_error("script type has no field-map entry");
                return StatusCode::InternalError;
            };
            for write in &writes {
                if write.encoding != 0 {
                    return invalid_transaction("aggregate-root field has an unsupported encoding");
                }
                if write.storage == STORAGE_FIXED {
                    if write.kind != FIXED_KIND || write.key_tag != 0 || write.value_tag != 0 {
                        return invalid_transaction(
                            "aggregate-root fixed-field signature is malformed",
                        );
                    }
                    let Some(field) = field_map_entry
                        .fields
                        .iter()
                        .find(|field| field.name == write.name)
                    else {
                        return invalid_transaction(
                            "aggregate-root fixed field is absent from the field map",
                        );
                    };
                    if field.type_tag != write.element_or_fixed_tag
                        || field.ecs_offset != write.expected_offset
                    {
                        return invalid_transaction(
                            "aggregate-root fixed-field signature does not match the field map",
                        );
                    }
                    if field.type_tag == FIELD_TAG_REFERENCE_RID {
                        return invalid_transaction(
                            "serialized-reference fields must be written through the atomic reference mutation API",
                        );
                    }
                    let Some(width) = element_fixed_size(field.type_tag) else {
                        return invalid_transaction(
                            "aggregate-root fixed field has an unsupported type tag",
                        );
                    };
                    if write.payload.len() != width {
                        return invalid_transaction(
                            "aggregate-root fixed field has the wrong payload width",
                        );
                    }
                    let start = usize::from(field.ecs_offset);
                    let end = match start.checked_add(width) {
                        Some(end)
                            if end <= field_map_entry.blob_size as usize && end <= blob_size =>
                        {
                            end
                        }
                        _ => {
                            return invalid_transaction(
                                "aggregate-root fixed field exceeds its blob layout",
                            )
                        }
                    };
                    fixed_blob.as_mut().unwrap()[start..end].copy_from_slice(write.payload);
                } else {
                    if write.expected_offset != 0 {
                        return invalid_transaction(
                            "aggregate-root dynamic-field offset must be zero",
                        );
                    }
                    let Some(field) = field_map_entry
                        .dynamic_fields
                        .iter()
                        .find(|field| field.name == write.name)
                    else {
                        return invalid_transaction(
                            "aggregate-root dynamic field is absent from the field map",
                        );
                    };
                    if field.kind as u8 != write.kind
                        || field.element_tag != write.element_or_fixed_tag
                        || field.key_tag != write.key_tag
                        || field.value_tag != write.value_tag
                    {
                        return invalid_transaction(
                            "aggregate-root dynamic-field signature does not match the field map",
                        );
                    }
                    if let Err(status) = reject_generic_reference_write(field) {
                        return status;
                    }
                    if !validate_dynamic_field_payload(write.payload, field) {
                        return invalid_transaction(
                            "aggregate-root dynamic field violates its wire layout",
                        );
                    }
                }
            }
        }

        let fixed_target = if let Some(blob_component_id) = blob_component_id.filter(|_| has_fixed)
        {
            match unsafe { world.get_component_ptr_mut_by_id(entity, blob_component_id) } {
                Some(pointer) => Some(pointer),
                None => {
                    set_last_error("script field blob is not present on this entity");
                    return StatusCode::ComponentNotFound;
                }
            }
        } else {
            None
        };
        let staged_dynamic = writes
            .iter()
            .filter(|write| write.storage == STORAGE_DYNAMIC)
            .map(|write| {
                (
                    write.name.to_owned(),
                    DynamicFieldValue::binary(write.payload.to_vec()),
                )
            })
            .collect();
        if has_dynamic {
            world
                .get_component_mut::<DynamicScriptFields>(entity)
                .expect("dynamic script fields were validated before commit")
                .set_batch(type_id.0, staged_dynamic);
        }
        if let (Some(target), Some(blob)) = (fixed_target, fixed_blob.as_ref()) {
            unsafe { std::ptr::copy_nonoverlapping(blob.as_ptr(), target, blob.len()) };
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transaction(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = TRANSACTION_MAGIC.to_vec();
        bytes.extend_from_slice(&TRANSACTION_VERSION.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for (name, payload) in entries {
            bytes.extend_from_slice(&[STORAGE_DYNAMIC, 0, 0, 0, 13, 0, 0, 0]);
            bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(payload);
        }
        bytes
    }

    #[test]
    fn parser_rejects_duplicate_fields_and_trailing_bytes() {
        let payload = (-1i32).to_le_bytes();
        assert_eq!(
            parse_transaction(&transaction(&[("Name", &payload), ("Name", &payload)])).unwrap_err(),
            StatusCode::InvalidArgument
        );
        let mut trailing = transaction(&[("Name", &payload)]);
        trailing.push(0);
        assert_eq!(
            parse_transaction(&trailing).unwrap_err(),
            StatusCode::InvalidArgument
        );
    }
}

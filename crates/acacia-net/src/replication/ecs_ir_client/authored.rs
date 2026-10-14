use acacia_scripting_core::field_map::{
    dynamic_value_to_binary, try_apply_value_table_to_blob, FieldBlobEntry,
};
use acacia_scripting_core::{DynamicFieldValue, DynamicScriptFields, PendingScriptFields};

use super::EcsIrClientApplyError;

pub(super) fn seed(
    pending: &PendingScriptFields,
    name: &str,
    fields: &FieldBlobEntry,
    fixed: &mut [u8],
    dynamic: &mut DynamicScriptFields,
) -> Result<(), EcsIrClientApplyError> {
    let Some(bytes) = pending.scripts.get(name) else {
        return Ok(());
    };
    let values = acacia_scripting_core::field_tlv::decode_value_table(bytes)
        .map_err(|error| EcsIrClientApplyError::AuthoredFields(error.to_string()))?;
    try_apply_value_table_to_blob(&values, &fields.fields, fixed)
        .map_err(EcsIrClientApplyError::AuthoredFields)?;
    for field in &fields.dynamic_fields {
        if let Some(value) = values.get(&field.name) {
            let bytes = dynamic_value_to_binary(value, field).ok_or_else(|| {
                EcsIrClientApplyError::AuthoredFields(format!(
                    "invalid field {name}.{}",
                    field.name
                ))
            })?;
            dynamic.set(
                fields.type_id,
                field.name.clone(),
                DynamicFieldValue::binary(bytes),
            );
        }
    }
    Ok(())
}

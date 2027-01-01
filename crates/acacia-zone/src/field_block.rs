use std::sync::Arc;

use acacia_core::{SettingBlock, SettingOverride, SettingSchema, SettingValue};

use crate::{ZoneError, ZoneErrorCode, ZoneType};

impl TryFrom<&ZoneType<SettingBlock>> for SettingBlock {
    type Error = ZoneError;
    fn try_from(binding: &ZoneType<SettingBlock>) -> Result<Self, Self::Error> {
        binding.checked_slot()?;
        Ok(Self::new(binding.schema_arc().clone())?)
    }
}

#[doc(hidden)]
pub struct CachedZoneSchema {
    pub schema: Arc<SettingSchema>,
    pub error: Option<ZoneError>,
}

#[doc(hidden)]
pub fn cache_zone_schema(schema: SettingSchema) -> CachedZoneSchema {
    let error = schema.validate().err().map(ZoneError::from);
    CachedZoneSchema {
        schema: Arc::new(schema),
        error,
    }
}

/// The refusal of a block whose value for `field` is none the derived type
/// `type_name` can hold.
#[doc(hidden)]
pub fn derived_value_error(type_name: &str, field: &str, message: &str) -> ZoneError {
    ZoneError::new(ZoneErrorCode::InvalidValue, message).context(type_name, Some(field))
}

#[doc(hidden)]
pub fn encode_derived_block(
    cached: &CachedZoneSchema,
    values: Vec<SettingOverride<SettingValue>>,
) -> Result<SettingBlock, ZoneError> {
    if let Some(error) = &cached.error {
        return Err(error.clone());
    }
    Ok(SettingBlock::with_values(cached.schema.clone(), values)?)
}

#[doc(hidden)]
pub fn verify_derived_block<'a>(
    cached: &CachedZoneSchema,
    block: &'a SettingBlock,
) -> Result<&'a [SettingOverride<SettingValue>], ZoneError> {
    if (!Arc::ptr_eq(block.schema_arc(), &cached.schema) && block.schema() != cached.schema.as_ref())
        || block.values().len() != cached.schema.fields.len()
    {
        return Err(
            ZoneError::new(ZoneErrorCode::SchemaConflict, "codec schema differs from field block")
                .context(&cached.schema.type_name, None),
        );
    }
    Ok(block.values())
}

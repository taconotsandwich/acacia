use std::sync::Arc;

use crate::{ZoneError, ZoneErrorCode, ZoneFieldValue, ZoneSchema, ZoneType, ZoneValue};

#[derive(Debug, Clone, PartialEq)]
pub struct ZoneFieldBlock {
    pub(crate) schema: Arc<ZoneSchema>,
    pub(crate) values: Vec<ZoneValue<ZoneFieldValue>>,
}

impl ZoneFieldBlock {
    pub fn new(binding: &ZoneType<Self>) -> Result<Self, ZoneError> {
        binding.checked_slot()?;
        Ok(Self::defaults(binding.schema_arc().clone()))
    }

    pub fn schema(&self) -> &ZoneSchema {
        &self.schema
    }

    pub fn get(&self, name: &str) -> Result<ZoneValue<ZoneFieldValue>, ZoneError> {
        Ok(self.values[self.field_index(name)?].clone())
    }

    pub fn set(&mut self, name: &str, value: ZoneValue<ZoneFieldValue>) -> Result<(), ZoneError> {
        let index = self.field_index(name)?;
        self.schema.fields[index]
            .validate_value(&value.value)
            .map_err(|e| e.context(&self.schema.type_name, Some(name)))?;
        self.values[index] = value;
        Ok(())
    }

    fn field_index(&self, name: &str) -> Result<usize, ZoneError> {
        self.schema.fields.iter().position(|f| f.name == name).ok_or_else(|| {
            ZoneError::new(ZoneErrorCode::UnknownField, "unknown field").context(&self.schema.type_name, Some(name))
        })
    }

    pub(crate) fn defaults(schema: Arc<ZoneSchema>) -> Self {
        let values = schema
            .fields
            .iter()
            .map(|f| ZoneValue::inherit(f.default_value.clone()))
            .collect();
        Self { schema, values }
    }
}

impl TryFrom<(ZoneSchema, Vec<ZoneValue<ZoneFieldValue>>)> for ZoneFieldBlock {
    type Error = ZoneError;
    fn try_from((schema, values): (ZoneSchema, Vec<ZoneValue<ZoneFieldValue>>)) -> Result<Self, Self::Error> {
        schema.validate()?;
        if schema.fields.len() != values.len() {
            return Err(
                ZoneError::new(ZoneErrorCode::InvalidValue, "field count differs from schema")
                    .context(&schema.type_name, None),
            );
        }
        for (field, value) in schema.fields.iter().zip(&values) {
            field
                .validate_value(&value.value)
                .map_err(|e| e.context(&schema.type_name, Some(&field.name)))?;
        }
        Ok(Self {
            schema: Arc::new(schema),
            values,
        })
    }
}

#[doc(hidden)]
pub struct CachedZoneSchema {
    pub schema: Arc<ZoneSchema>,
    pub error: Option<ZoneError>,
}

#[doc(hidden)]
pub fn cache_zone_schema(schema: ZoneSchema) -> CachedZoneSchema {
    let error = schema.validate().err();
    CachedZoneSchema {
        schema: Arc::new(schema),
        error,
    }
}

#[doc(hidden)]
pub fn encode_derived_block(
    cached: &CachedZoneSchema,
    values: Vec<ZoneValue<ZoneFieldValue>>,
) -> Result<ZoneFieldBlock, ZoneError> {
    if let Some(error) = &cached.error {
        return Err(error.clone());
    }
    if cached.schema.fields.len() != values.len() {
        return Err(
            ZoneError::new(ZoneErrorCode::InvalidValue, "field count differs from schema")
                .context(&cached.schema.type_name, None),
        );
    }
    for (field, value) in cached.schema.fields.iter().zip(&values) {
        field
            .validate_value(&value.value)
            .map_err(|e| e.context(&cached.schema.type_name, Some(&field.name)))?;
    }
    Ok(ZoneFieldBlock {
        schema: cached.schema.clone(),
        values,
    })
}

#[doc(hidden)]
pub fn verify_derived_block<'a>(
    cached: &CachedZoneSchema,
    block: &'a ZoneFieldBlock,
) -> Result<&'a [ZoneValue<ZoneFieldValue>], ZoneError> {
    if (!Arc::ptr_eq(&block.schema, &cached.schema) && block.schema() != cached.schema.as_ref())
        || block.values.len() != cached.schema.fields.len()
    {
        return Err(
            ZoneError::new(ZoneErrorCode::SchemaConflict, "codec schema differs from field block")
                .context(&cached.schema.type_name, None),
        );
    }
    Ok(&block.values)
}

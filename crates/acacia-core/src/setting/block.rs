use alloc::sync::Arc;
use alloc::vec::Vec;

use super::error::{SettingError, SettingErrorCode};
use super::schema::SettingSchema;
use super::value::{SettingOverride, SettingValue};

/// One override layer's values for a schema: one [`SettingOverride`] per
/// field, in schema order. Zone profiles, renderer settings and quality
/// levels all hold their values in it.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingBlock {
    schema: Arc<SettingSchema>,
    values: Vec<SettingOverride<SettingValue>>,
}

impl SettingBlock {
    /// A block with every field inheriting its schema default.
    pub fn new(schema: Arc<SettingSchema>) -> Result<Self, SettingError> {
        schema.validate()?;
        let values = schema
            .fields
            .iter()
            .map(|f| SettingOverride::inherit(f.default_value.clone()))
            .collect();
        Ok(Self { schema, values })
    }

    /// A block holding `values`, one per field of `schema` in order. The
    /// schema must already have passed [`SettingSchema::validate`]; each
    /// value is checked against its field.
    pub fn with_values(
        schema: Arc<SettingSchema>,
        values: Vec<SettingOverride<SettingValue>>,
    ) -> Result<Self, SettingError> {
        if schema.fields.len() != values.len() {
            return Err(
                SettingError::new(SettingErrorCode::InvalidValue, "field count differs from schema")
                    .context(&schema.type_name, None),
            );
        }
        for (field, value) in schema.fields.iter().zip(&values) {
            field
                .validate_value(&value.value)
                .map_err(|e| e.context(&schema.type_name, Some(&field.name)))?;
        }
        Ok(Self { schema, values })
    }

    pub fn schema(&self) -> &SettingSchema {
        &self.schema
    }

    pub fn schema_arc(&self) -> &Arc<SettingSchema> {
        &self.schema
    }

    /// The values in schema field order.
    pub fn values(&self) -> &[SettingOverride<SettingValue>] {
        &self.values
    }

    /// The values in schema field order, for evaluation that writes values it
    /// has already validated.
    pub(crate) fn values_mut(&mut self) -> &mut [SettingOverride<SettingValue>] {
        &mut self.values
    }

    /// The setting called `name`, current or former.
    pub fn get(&self, name: &str) -> Result<SettingOverride<SettingValue>, SettingError> {
        Ok(self.values[self.field_index(name)?].clone())
    }

    /// Replaces the setting called `name`, current or former, after checking
    /// the value against its field.
    pub fn set(&mut self, name: &str, value: SettingOverride<SettingValue>) -> Result<(), SettingError> {
        let index = self.field_index(name)?;
        self.schema.fields[index]
            .validate_value(&value.value)
            .map_err(|e| e.context(&self.schema.type_name, Some(name)))?;
        self.values[index] = value;
        Ok(())
    }

    fn field_index(&self, name: &str) -> Result<usize, SettingError> {
        self.schema.field_index(name).ok_or_else(|| {
            SettingError::new(SettingErrorCode::UnknownField, "unknown field")
                .context(&self.schema.type_name, Some(name))
        })
    }
}

impl TryFrom<(SettingSchema, Vec<SettingOverride<SettingValue>>)> for SettingBlock {
    type Error = SettingError;
    fn try_from((schema, values): (SettingSchema, Vec<SettingOverride<SettingValue>>)) -> Result<Self, SettingError> {
        schema.validate()?;
        Self::with_values(Arc::new(schema), values)
    }
}

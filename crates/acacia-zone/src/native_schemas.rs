use acacia_core::{SettingField, SettingSchema};
use acacia_scripting_core::zone_schema_records::ZoneSchemaDeclaration;
use serde::{Deserialize, Serialize};

use crate::{ZoneError, ZoneErrorCode, ZoneOverrideRegistry, ZoneResolveMode};

/// The encoded form of a registered type: its schema with its resolve mode
/// beside it. Native records, the C ABI and managed registration all carry
/// this shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchemaBody {
    pub type_name: String,
    pub resolve_mode: ZoneResolveMode,
    pub fields: Vec<SettingField>,
}

impl SchemaBody {
    pub fn new(schema: &SettingSchema, resolve_mode: ZoneResolveMode) -> Self {
        Self {
            type_name: schema.type_name.clone(),
            resolve_mode,
            fields: schema.fields.clone(),
        }
    }

    pub fn into_parts(self) -> (SettingSchema, ZoneResolveMode) {
        (
            SettingSchema {
                type_name: self.type_name,
                fields: self.fields,
            },
            self.resolve_mode,
        )
    }
}

impl ZoneOverrideRegistry {
    pub(crate) fn register_schema_records(
        &self,
        owner: &str,
        records: &[ZoneSchemaDeclaration],
    ) -> Result<(), ZoneError> {
        let inventory = self.state.read().expect("zone registry poisoned").inventory.clone();
        let batch = self.begin_registration(owner)?;
        for record in records {
            let value = acacia_binary::binary_value::decode(&record.schema)
                .map_err(|e| ZoneError::new(ZoneErrorCode::InvalidSchema, e.to_string()))?;
            let body: SchemaBody = acacia_binary::from_value(value)
                .map_err(|e| ZoneError::new(ZoneErrorCode::InvalidSchema, e.to_string()))?;
            let (schema, resolve_mode) = body.into_parts();
            schema.validate()?;
            if let Some(existing_owner) = inventory.owners.get(&schema.type_name)
                && existing_owner != owner
            {
                let slot = inventory.slot(&schema.type_name).expect("owned schema has a slot");
                if existing_owner == &record.owner
                    && inventory.schemas[slot].as_ref() == &schema
                    && inventory.modes[slot] == resolve_mode
                {
                    continue;
                }
                return Err(
                    ZoneError::new(ZoneErrorCode::SchemaConflict, "native schema name has another owner")
                        .context(&schema.type_name, None),
                );
            }
            batch.register_schema(schema, resolve_mode)?;
        }
        batch.commit()
    }
}

#[doc(hidden)]
pub mod __private {
    pub use acacia_core::{
        AssetId, SettingBlend, SettingBlock, SettingField, SettingOverride, SettingSchema, SettingValue,
        SettingValueKind,
    };
    pub use acacia_scripting_core::zone_schema_records::{NATIVE_ZONE_SCHEMAS, ZoneSchemaError, ZoneSchemaRecord};
    pub use linkme;
    pub use std::sync::OnceLock;
    pub use std::vec::Vec;

    pub use super::SchemaBody;
    pub use crate::field_block::{
        CachedZoneSchema, cache_zone_schema, derived_value_error, encode_derived_block, verify_derived_block,
    };
    pub use crate::{ZoneError, ZoneErrorCode, ZoneOverride, ZoneResolveMode};

    pub fn schema_bytes<T: crate::ZoneOverride>() -> Result<Vec<u8>, ZoneSchemaError> {
        let schema = T::schema();
        schema
            .validate()
            .map_err(|e| ZoneSchemaError::InvalidSchema(e.to_string()))?;
        let body = SchemaBody::new(&schema, T::resolve_mode());
        let value = acacia_binary::to_value(body).map_err(|e| ZoneSchemaError::Encode(e.to_string()))?;
        acacia_binary::binary_value::encode(&value).map_err(|e| ZoneSchemaError::Encode(e.to_string()))
    }
}

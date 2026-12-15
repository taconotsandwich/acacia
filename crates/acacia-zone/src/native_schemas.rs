use acacia_scripting_core::zone_schema_records::ZoneSchemaDeclaration;

use crate::{ZoneError, ZoneErrorCode, ZoneOverrideRegistry, ZoneSchema};

impl ZoneOverrideRegistry {
    pub fn register_schema_records(&self, owner: &str, records: &[ZoneSchemaDeclaration]) -> Result<(), ZoneError> {
        let inventory = self.state.read().expect("zone registry poisoned").inventory.clone();
        let batch = self.begin_registration(owner)?;
        for record in records {
            let value = acacia_binary::binary_value::decode(&record.schema)
                .map_err(|e| ZoneError::new(ZoneErrorCode::InvalidSchema, e.to_string()))?;
            let schema: ZoneSchema = acacia_binary::from_value(value)
                .map_err(|e| ZoneError::new(ZoneErrorCode::InvalidSchema, e.to_string()))?;
            schema.validate()?;
            if let Some(existing_owner) = inventory.owners.get(&schema.type_name)
                && existing_owner != owner
            {
                let slot = inventory.slot(&schema.type_name).expect("owned schema has a slot");
                if existing_owner == &record.owner && inventory.schemas[slot].as_ref() == &schema {
                    continue;
                }
                return Err(
                    ZoneError::new(ZoneErrorCode::SchemaConflict, "native schema name has another owner")
                        .context(&schema.type_name, None),
                );
            }
            batch.register_schema(schema)?;
        }
        batch.commit()
    }
}

#[doc(hidden)]
pub mod __private {
    pub use acacia_core::AssetId;
    pub use acacia_scripting_core::zone_schema_records::{NATIVE_ZONE_SCHEMAS, ZoneSchemaError, ZoneSchemaRecord};
    pub use linkme;
    pub use std::sync::OnceLock;
    pub use std::vec::Vec;

    pub use crate::field_block::{CachedZoneSchema, cache_zone_schema, encode_derived_block, verify_derived_block};

    pub fn schema_bytes<T: crate::ZoneOverride>() -> Result<Vec<u8>, ZoneSchemaError> {
        let schema = T::schema();
        schema
            .validate()
            .map_err(|e| ZoneSchemaError::InvalidSchema(e.to_string()))?;
        let value = acacia_binary::to_value(schema).map_err(|e| ZoneSchemaError::Encode(e.to_string()))?;
        acacia_binary::binary_value::encode(&value).map_err(|e| ZoneSchemaError::Encode(e.to_string()))
    }
}

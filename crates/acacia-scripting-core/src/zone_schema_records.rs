use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// Schema of the managed zone override manifest consumed by build and editor tooling.
pub const MANAGED_ZONE_MANIFEST_SCHEMA: u32 = 0;

/// Error returned when validating or encoding a native zone override schema record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZoneSchemaError {
    InvalidSchema(String),
    Encode(String),
}

impl core::fmt::Display for ZoneSchemaError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidSchema(detail) | Self::Encode(detail) => f.write_str(detail),
        }
    }
}

impl core::error::Error for ZoneSchemaError {}

pub struct ZoneSchemaRecord {
    pub owner: &'static str,
    pub encode: fn() -> Result<Vec<u8>, ZoneSchemaError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneSchemaDeclaration {
    pub owner: String,
    pub schema: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
#[linkme::distributed_slice]
pub static NATIVE_ZONE_SCHEMAS: [ZoneSchemaRecord] = [..];

/// Empty fallback on `wasm32` targets where linker sections are unsupported.
#[cfg(target_arch = "wasm32")]
pub static NATIVE_ZONE_SCHEMAS: [ZoneSchemaRecord; 0] = [];

pub fn collect_zone_schemas() -> Result<Vec<ZoneSchemaDeclaration>, ZoneSchemaError> {
    let mut declarations = NATIVE_ZONE_SCHEMAS
        .iter()
        .map(|record| {
            (record.encode)().map(|schema| ZoneSchemaDeclaration {
                owner: record.owner.into(),
                schema,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    declarations.sort_by(|left, right| left.owner.cmp(&right.owner).then(left.schema.cmp(&right.schema)));
    Ok(declarations)
}

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

pub struct ZoneSchemaRecord {
    pub owner: &'static str,
    pub encode: fn() -> Result<Vec<u8>, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneSchemaDeclaration {
    pub owner: String,
    pub schema: Vec<u8>,
}

#[linkme::distributed_slice]
pub static NATIVE_ZONE_SCHEMAS: [ZoneSchemaRecord] = [..];

pub fn collect_zone_schemas() -> Result<Vec<ZoneSchemaDeclaration>, String> {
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

//! JSON mirrors for the managed and native data-manifest writers.

use acacia_api_desc::{FieldDescriptor, FieldType};
use serde::Deserialize;

use crate::project::{
    DATA_MANIFEST_FILE, DATA_MANIFEST_SCHEMA_V1, NATIVE_DATA_MANIFEST_FILE,
    NATIVE_DATA_MANIFEST_SCHEMA_V1,
};

use super::{DataAssetManifest, DataFieldDescriptor, DataManifestError, DataTypeSchema};

pub(super) fn decode_managed(text: &str) -> Result<DataAssetManifest, DataManifestError> {
    let file: ManagedManifestFile = parse(text, DATA_MANIFEST_FILE)?;
    require_version(
        DATA_MANIFEST_FILE,
        file.schema_version,
        DATA_MANIFEST_SCHEMA_V1,
    )?;
    let types = file
        .types
        .into_iter()
        .map(|raw| DataTypeSchema {
            full_name: raw.full_name,
            name: raw.name,
            type_id: raw.type_id,
            catalog_id: None,
            fields: raw
                .fields
                .into_iter()
                .map(|field| DataFieldDescriptor {
                    key: field.toml_key,
                    ty: field.ty,
                    default: None,
                })
                .collect(),
        })
        .collect();
    Ok(DataAssetManifest { types })
}

pub(super) fn decode_native(text: &str) -> Result<DataAssetManifest, DataManifestError> {
    let file: NativeManifestFile = parse(text, NATIVE_DATA_MANIFEST_FILE)?;
    require_version(
        NATIVE_DATA_MANIFEST_FILE,
        file.schema_version,
        NATIVE_DATA_MANIFEST_SCHEMA_V1,
    )?;
    let types = file
        .types
        .into_iter()
        .map(|raw| DataTypeSchema {
            full_name: raw.full_name,
            name: raw.name,
            type_id: raw.type_id,
            catalog_id: Some(raw.catalog_id),
            fields: raw
                .fields
                .into_iter()
                .map(|field| DataFieldDescriptor {
                    key: field.name,
                    ty: field.ty,
                    default: None,
                })
                .collect(),
        })
        .collect();
    Ok(DataAssetManifest { types })
}

fn parse<'a, T>(text: &'a str, manifest: &'static str) -> Result<T, DataManifestError>
where
    T: Deserialize<'a>,
{
    serde_json::from_str(text).map_err(|error| DataManifestError::Parse {
        manifest,
        message: error.to_string(),
    })
}

fn require_version(
    manifest: &'static str,
    found: u32,
    expected: u32,
) -> Result<(), DataManifestError> {
    if found == expected {
        return Ok(());
    }
    Err(DataManifestError::UnsupportedVersion {
        manifest,
        found,
        expected,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManagedManifestFile {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    #[serde(default)]
    types: Vec<ManagedTypeRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManagedTypeRaw {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(default)]
    fields: Vec<ManagedFieldRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManagedFieldRaw {
    #[serde(rename = "name")]
    _name: String,
    #[serde(rename = "tomlKey")]
    toml_key: String,
    #[serde(rename = "type")]
    ty: FieldType,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeManifestFile {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    types: Vec<NativeTypeRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeTypeRaw {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(rename = "catalogId")]
    catalog_id: String,
    fields: Vec<FieldDescriptor>,
}

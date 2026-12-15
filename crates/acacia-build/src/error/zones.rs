use std::path::PathBuf;

use acacia_core::AssetId;
use acacia_zone::ZoneError;

/// Zone profile decoding, schema registration, and dependency validation failures.
#[derive(Debug, thiserror::Error)]
pub enum ZoneBuildError {
    #[error("zone profile '{path}' is invalid for this build's enabled zone schemas: {source}")]
    DecodeProfile {
        path: String,
        #[source]
        source: ZoneError,
    },

    #[error("zone schema '{type_name}': {source}")]
    BindSchema {
        type_name: String,
        #[source]
        source: ZoneError,
    },

    #[error("zone profile '{path}': {source}")]
    ReadProfileField {
        path: String,
        #[source]
        source: ZoneError,
    },

    #[error(
        "zone profile '{path}' field '{type_name}.{field}' references asset {asset_id}, which was not packed \
         into any content group or is editor-only"
    )]
    UnpackedAssetReference {
        path: String,
        type_name: String,
        field: String,
        asset_id: AssetId,
    },

    #[error(
        "zone profile '{path}' field '{type_name}.{field}' requires asset type '{expected}', but asset \
         {asset_id} has type '{actual}'"
    )]
    AssetTypeMismatch {
        path: String,
        type_name: String,
        field: String,
        expected: String,
        asset_id: AssetId,
        actual: String,
    },

    #[error("zone profile '{path}' field '{type_name}.{field}' requires a non-empty audio bus name")]
    EmptyAudioBusName {
        path: String,
        type_name: String,
        field: String,
    },

    #[error("zone profile '{path}' field '{type_name}.{field}' references unknown audio bus '{bus}'")]
    UnknownAudioBus {
        path: String,
        type_name: String,
        field: String,
        bus: String,
    },

    #[error("{context}: {source}")]
    RegisterSchema {
        context: String,
        #[source]
        source: ZoneError,
    },

    #[error("failed to read managed zone schema manifest {}: {source}", path.display())]
    ReadManagedSchemaManifest {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid managed zone schema manifest {}: {source}", path.display())]
    ParseManagedSchemaManifest {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error(
        "managed zone schema manifest {} has unsupported schemaVersion {actual}; expected {expected}",
        path.display()
    )]
    UnsupportedManagedSchemaVersion { path: PathBuf, actual: u32, expected: u32 },

    #[error("invalid managed zone schema '{type_name}' in {}: {source}", path.display())]
    InvalidManagedSchema {
        type_name: String,
        path: PathBuf,
        #[source]
        source: ZoneError,
    },
}

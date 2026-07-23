#[cfg(any(feature = "authoring", test))]
pub mod acaciadata;
pub mod error;
pub mod group;
pub mod hash;
pub mod importer;
pub mod importer_settings;
pub mod kind;
pub mod manifest;
pub mod node_instance;
pub mod registry;
pub mod target;
pub mod uri;

#[cfg(any(feature = "authoring", test))]
pub use acaciadata::{
    parse_type_header as parse_acaciadata_type_header,
    read_type_header as read_acaciadata_type_header,
};
pub use error::AssetRegistryError;
pub use group::{
    encode_asset_group_v1, AssetGroupCompressionV1, AssetGroupRecordV1, AssetGroupV1,
    EncodedAssetGroupV1, ASSET_GROUP_V1,
};
pub use hash::{hash_bytes, hash_file};
pub use importer::{
    project_import_cache_dir, project_import_manifest_path, target_cache_path, ImportAnalysis,
    ImportContext, ImportOutput, ImportResult, ImportStage, Importer, ImporterMetadata,
};
pub use importer_settings::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettings,
    ImporterSettingsError, ImporterSettingsSchema,
};
pub use kind::{asset_kind_for_extension, asset_type_for_path, model_source_extensions};
#[cfg(any(feature = "authoring", test))]
pub use manifest::{import_record_outputs_are_valid, read_import_output};
pub use manifest::{
    normalize_manifest_path, DependencySnapshot, FingerprintInput, ImportManifest, ImportRecord,
    ManifestKey, ManifestOutput, IMPORT_MANIFEST_SCHEMA,
};
#[cfg(any(feature = "authoring", test))]
pub use node_instance::resolve_node_instance_source;
pub use node_instance::{NodeInstanceAsset, ResolvedNodeInstanceSource};
pub use registry::{AssetRegistry, RegistryEntry};
pub use target::{validate_target_cache_key, ImportRole, ImportTarget, TextureFormatOverride};
pub use uri::{resolve_assets_uri, AssetKey, AssetUriError};

#[cfg(any(feature = "authoring", test))]
pub mod acaciadata;
pub mod error;
pub mod group;
#[cfg(any(feature = "authoring", test))]
pub mod hash;
#[cfg(any(feature = "authoring", test))]
pub mod import_action;
#[cfg(any(feature = "authoring", test))]
pub mod importer;
#[cfg(any(feature = "authoring", test))]
pub mod importer_settings;
#[cfg(any(feature = "authoring", test))]
pub mod kind;
#[cfg(any(feature = "authoring", test))]
pub mod manifest;
#[cfg(any(feature = "authoring", test))]
mod manifest_storage;
pub mod node_instance;
#[cfg(any(feature = "authoring", test))]
pub mod registry;
#[cfg(any(feature = "authoring", test))]
pub mod target;
pub mod uri;

#[cfg(any(feature = "authoring", test))]
pub use acaciadata::{
    parse_type_header as parse_acaciadata_type_header,
    read_type_header as read_acaciadata_type_header,
};
pub use error::AssetRegistryError;
#[cfg(any(feature = "authoring", test))]
pub use group::{encode_asset_group_v1, EncodedAssetGroupV1};
pub use group::{AssetGroupCompressionV1, AssetGroupRecordV1, AssetGroupV1, ASSET_GROUP_V1};
#[cfg(any(feature = "authoring", test))]
pub use hash::{hash_bytes, hash_file};
#[cfg(any(feature = "authoring", test))]
pub use import_action::{
    invoke_importer, ImportAnalysis, ImportAnalysisError, ImportAnalyzeRequest,
    ImportAnalyzeRequestError, ImportExecuteRequest, ImportExecuteRequestError, ImportOutput,
    ImportResult, ImportValidateSettingsRequest, ImporterRequest, ImporterResponse,
};
#[cfg(any(feature = "authoring", test))]
pub use importer::{
    normalize_importer_extension, project_import_cache_dir, target_cache_dir, target_cache_path,
    target_import_manifest_path, ImportStage, Importer, ImporterCatalog, ImporterCatalogEntry,
    ImporterCatalogError, ImporterMetadata,
};
#[cfg(any(feature = "authoring", test))]
pub use importer_settings::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettings,
    ImporterSettingsError, ImporterSettingsSchema,
};
#[cfg(any(feature = "authoring", test))]
pub use kind::{asset_kind_for_extension, asset_type_for_path, model_source_extensions};
#[cfg(any(feature = "authoring", test))]
pub use manifest::{import_record_outputs_are_valid, read_import_output};
#[cfg(any(feature = "authoring", test))]
pub use manifest::{
    normalize_manifest_path, DependencySnapshot, FingerprintInput, ImportManifest, ImportRecord,
    ManifestOutput, IMPORT_MANIFEST_SCHEMA,
};
#[cfg(any(feature = "authoring", test))]
pub use manifest_storage::{read_target_import_manifest, write_target_import_manifest};
#[cfg(any(feature = "authoring", test))]
pub use node_instance::resolve_node_instance_source;
#[cfg(any(feature = "authoring", test))]
pub use node_instance::{
    load_project_asset_registry, NodeInstanceAsset, ProjectNodeInstanceSourceResolver,
    ResolvedNodeInstanceSource,
};
#[cfg(any(feature = "authoring", test))]
pub use registry::{AssetRegistry, ImporterBinding, RegistryEntry, REGISTRY_SCHEMA};
#[cfg(any(feature = "authoring", test))]
pub use target::{ImportRole, ImportTarget, TextureFormatOverride};
pub use uri::{resolve_assets_uri, AssetKey, AssetUriError};

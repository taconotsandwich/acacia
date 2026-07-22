#[cfg(any(feature = "authoring", test))]
pub mod acaciadata;
pub mod error;
pub mod group;
pub mod hash;
pub mod importer;
pub mod kind;
pub mod manifest;
pub mod node_instance;
pub mod profile;
pub mod registry;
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
    profile_cache_path, project_import_cache_dir, project_import_manifest_path, ImportAnalysis,
    ImportContext, ImportOutput, ImportResult, ImportStage, Importer, ImporterMetadata,
};
pub use kind::{asset_kind_for_extension, asset_type_for_path, model_source_extensions};
#[cfg(any(feature = "authoring", test))]
pub use manifest::{import_record_outputs_are_valid, read_import_output};
pub use manifest::{
    normalize_manifest_path, DependencySnapshot, FingerprintInput, ImportManifest, ImportRecord,
    ManifestKey, ManifestOutput, IMPORT_MANIFEST_SCHEMA,
};
#[cfg(any(feature = "authoring", test))]
pub use node_instance::{read_imported_subasset, resolve_node_instance_source};
pub use node_instance::{subasset_paths_match, NodeInstanceAsset};
pub use profile::validate_profile_cache_key;
pub use profile::{PlatformProfile, TextureFormatOverride};
pub use registry::{AssetRegistry, RegistryEntry};
pub use uri::{resolve_assets_uri, AssetKey, AssetUriError};

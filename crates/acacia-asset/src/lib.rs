#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod acaciadata;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod durable_fs;
pub mod error;
pub mod group;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod hash;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod import_action;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod importer;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod importer_settings;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod kind;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod manifest;
pub mod node_instance;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod project_import_store;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod registry;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod target;
pub mod uri;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use acaciadata::{
    parse_type_header as parse_acaciadata_type_header,
    read_type_header as read_acaciadata_type_header,
};
pub use error::AssetRegistryError;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use group::{encode_asset_group_v1, EncodedAssetGroupV1};
pub use group::{AssetGroupCompressionV1, AssetGroupRecordV1, AssetGroupV1, ASSET_GROUP_V1};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use hash::{hash_bytes, hash_file, Sha256Digest, Sha256DigestParseError};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use import_action::{
    invoke_importer, ImportActionIdentity, ImportActionIdentityError, ImportAnalysis,
    ImportAnalysisError, ImportAnalyzeRequest, ImportAnalyzeRequestError, ImportAssetDependency,
    ImportExecuteRequest, ImportExecuteRequestError, ImportOutput, ImportPrimaryInput,
    ImportResult, ImportSourceInput, ImportValidateSettingsRequest, ImporterActionIdentity,
    ImporterImplementation, ImporterRequest, ImporterResponse,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use importer::{
    normalize_importer_extension, validate_engine_identity, ImportProgressSink,
    ImportProgressUpdate, ImportProgressUpdateError, ImportStage, Importer, ImporterCatalog,
    ImporterCatalogEntry, ImporterCatalogError, ImporterDeclaration, ImporterMetadata,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use importer_settings::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettings,
    ImporterSettingsError, ImporterSettingsSchema,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use kind::{asset_kind_for_extension, asset_type_for_path, model_source_extensions};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use manifest::{ImportManifest, ImportRecord, ManifestOutput, IMPORT_MANIFEST_SCHEMA};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::resolve_node_instance_source;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::ProjectNodeInstanceSourceResolver;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::ResolvedNodeInstanceSource;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use project_import_store::{
    ProjectImportCommitFailure, ProjectImportCommitLease, ProjectImportPreparedOutput,
    ProjectImportPreparedSavepoint, ProjectImportSavepoint, ProjectImportStore, ProjectImportWrite,
    ProjectImportWriteFence, PublishedBaseline,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use registry::{AssetRegistry, ImporterBinding, RegistryEntry, REGISTRY_SCHEMA};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use target::{ImportRole, ImportTarget, TextureFormatOverride};
#[cfg(feature = "std")]
pub use uri::resolve_assets_uri;
pub use uri::{AssetKey, AssetUriError};

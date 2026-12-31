#![forbid(unsafe_code)]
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
pub use acaciadata::{read_type_header as read_acaciadata_type_header, type_header as acaciadata_type_header};
pub use error::AssetRegistryError;
pub use group::{ASSET_GROUP_VERSION, AssetGroup, AssetGroupRecord};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use group::{EncodedAssetGroup, encode_asset_group};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use hash::{Sha256Digest, Sha256DigestParseError, hash_bytes, hash_file, hash_reader};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use import_action::{
    ImportActionIdentity, ImportActionIdentityError, ImportAnalysis, ImportAnalysisError, ImportAnalyzeRequest,
    ImportAnalyzeRequestError, ImportAssetDependency, ImportExecuteRequest, ImportExecuteRequestError, ImportOutput,
    ImportPrimaryInput, ImportResult, ImportSourceInput, ImportValidateSettingsRequest, ImporterActionIdentity,
    ImporterImplementation, ImporterRequest, ImporterResponse, invoke_importer,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use importer::{
    DroppedAssetImporterSetting, ImportProgressSink, ImportProgressUpdate, ImportProgressUpdateError, Importer,
    ImporterCatalog, ImporterCatalogEntry, ImporterCatalogError, ImporterDeclaration, ImporterMetadata,
    normalize_importer_extension, validate_engine_identity,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use importer_settings::{
    DroppedImporterSetting, ImporterSettingField, ImporterSettingType, ImporterSettings, ImporterSettingsError,
    ImporterSettingsSchema, ReconciledImporterSettings,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use kind::{asset_kind_for_extension, asset_type_for_path, model_source_extensions};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use manifest::{
    CompiledArtifactRef, CompiledOutput, CompiledOutputState, CompiledShaderLibrary, IMPORT_MANIFEST_SCHEMA,
    ImportManifest, ImportRecord, ManifestOutput,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::ProjectNodeInstanceSourceResolver;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::ResolvedNodeInstanceSource;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use node_instance::resolve_node_instance_source;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use project_import_store::{
    FailedLoad, ProjectImportCommitFailure, ProjectImportCommitLease, ProjectImportPreparedOutput,
    ProjectImportPreparedSavepoint, ProjectImportSavepoint, ProjectImportStore, ProjectImportWrite,
    ProjectImportWriteFence, PublishedBaseline, same_file_identity,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use registry::{AssetRegistry, ImporterBinding, REGISTRY_SCHEMA, RegistryEntry};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use target::{ImportRole, ImportTarget, RuntimeRole, TextureFormatOverride};
#[cfg(feature = "std")]
pub use uri::resolve_assets_uri;
pub use uri::{AssetKey, AssetUriError};

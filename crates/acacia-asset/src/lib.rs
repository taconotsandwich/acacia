pub mod acaciadata;
pub mod error;
pub mod group;
pub mod hash;
pub mod importer;
pub mod manifest;
pub mod persistence;
pub mod profile;
pub mod registry;
pub mod uri;

pub use acaciadata::{
    parse_type_header as parse_acaciadata_type_header,
    read_type_header as read_acaciadata_type_header,
};
pub use error::AssetRegistryError;
pub use group::{AssetRecord, GroupCompression, GroupFile, GroupPacker};
pub use hash::{hash_bytes, hash_file};
pub use importer::{ImportContext, ImportOutput, ImportResult, Importer};
pub use manifest::{ImportManifest, ManifestEntry, ManifestKey};
#[cfg(target_arch = "wasm32")]
pub use persistence::LocalStorageBackend;
pub use persistence::{
    decode_fields, encode_fields, ConsolePersistenceProvider, ConsoleSdkBackend, FieldType,
    PersistenceBackend, PersistenceEncryption, PersistenceError, PersistenceIntegrity,
    PersistenceManager, PersistenceProtection, ProtectedBackend, SaveDocument, SaveSlotInfo,
};
pub use profile::{PlatformProfile, TextureFormatOverride};
pub use registry::{AssetRegistry, RegistryEntry};
pub use uri::{resolve_assets_uri, AssetKey, AssetUriError};

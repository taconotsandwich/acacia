pub mod binary_catalog;
pub mod binary_manifest;
pub mod catalog;
pub mod compress;
pub mod development;
pub mod error;
pub mod eviction;
pub mod group_handle;
pub mod handle;
pub mod hot_reload;
pub mod loader;
pub mod plugin;
pub mod provider;
pub mod server;

// The AVAL binary codec lives in the cycle-free `acacia-binary` leaf crate.
// Re-export it so existing `acacia_loader::binary_value::*` call sites and the
// internal `crate::binary_io::*` primitive paths keep resolving unchanged.
pub(crate) use acacia_binary::binary_io;
pub use acacia_binary::binary_value;

pub use binary_catalog::{generate_catalog, BinaryCatalog};
pub use binary_manifest::{
    GraphicsManifest, GraphicsPreference, RuntimeManifest, SoftwareAdapterPolicy,
};
pub use catalog::{
    Catalog, CatalogEntry, ComposableCatalog, Compression, GroupDescriptor, GroupId, TomlCatalog,
};
pub use compress::{compress, compress_with_level, decompress, DEFAULT_ZSTD_LEVEL, MAX_ZSTD_LEVEL};
pub use development::{DevelopmentCatalog, DevelopmentProvider};
pub use error::AssetError;
pub use eviction::{AssetMemoryConfig, LruPool, MemoryPressureEvent, PriorityTier};
pub use group_handle::GroupHandle;
pub use handle::{Handle, HandleState, UntypedHandle};
pub use hot_reload::{hot_reload_system, HotReloadRequest};
pub use loader::{
    AssetLoader, BinaryAsset, BinaryAssetLoader, LoadContext, TextAsset, TextAssetLoader,
};
pub use plugin::AssetLoaderPlugin;
#[cfg(not(target_arch = "wasm32"))]
pub use provider::AsyncAssetProvider;
#[cfg(all(not(target_arch = "wasm32"), feature = "http"))]
pub use provider::HttpProvider;
pub use provider::{AssetProvider, LocalProvider, MemoryProvider, PackedMemoryProvider};
pub use server::{AssetEvent, AssetServer};

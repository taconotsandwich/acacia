pub mod binary_catalog;
pub mod binary_manifest;
pub mod catalog;
pub mod compress;
#[cfg(feature = "development")]
pub mod development;
pub mod error;
pub mod eviction;
pub mod group_handle;
pub mod handle;
#[cfg(feature = "hot-reload")]
pub mod hot_reload;
pub mod loader;
pub mod plugin;
pub mod provider;
pub mod server;

#[cfg(any(feature = "authoring", test))]
pub use binary_catalog::generate_catalog;
pub use binary_catalog::BinaryCatalog;
pub use binary_manifest::{
    GraphicsManifest, GraphicsPreference, RuntimeManifest, SoftwareAdapterPolicy,
};
#[cfg(any(feature = "authoring", test))]
pub use catalog::TomlCatalog;
pub use catalog::{
    Catalog, CatalogEntry, ComposableCatalog, Compression, GroupDescriptor, GroupId,
};
pub use compress::decompress;
#[cfg(any(feature = "authoring", test))]
pub use compress::{compress, compress_with_level, DEFAULT_ZSTD_LEVEL, MAX_ZSTD_LEVEL};
#[cfg(feature = "development")]
pub use development::{DevelopmentCatalog, DevelopmentProvider};
pub use error::AssetError;
pub use eviction::{AssetMemoryConfig, LruPool, MemoryPressureEvent, PriorityTier};
pub use group_handle::GroupHandle;
pub use handle::{Handle, HandleState, UntypedHandle};
#[cfg(feature = "hot-reload")]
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

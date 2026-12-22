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

#[cfg(feature = "std")]
pub mod binary_catalog;
pub mod binary_manifest;
#[cfg(feature = "std")]
pub mod catalog;
#[cfg(feature = "std")]
pub mod compress;
pub mod content_image;
#[cfg(feature = "development")]
pub mod development;
pub mod error;
#[cfg(feature = "std")]
pub mod eviction;
pub mod group_handle;
pub mod handle;
mod memory;
pub use memory::{ResidentFootprint, ResidentMemory, ResidentMemorySnapshot};
#[cfg(feature = "hot-reload")]
pub mod hot_reload;
#[cfg(feature = "std")]
pub mod inspection;
pub mod loader;
#[cfg(feature = "std")]
pub mod plugin;
#[cfg(feature = "std")]
pub mod provider;
#[cfg(feature = "std")]
mod registry;
#[cfg(feature = "std")]
pub mod server;
mod startup_world;

#[cfg(feature = "std")]
pub use binary_catalog::BinaryCatalog;
#[cfg(all(feature = "std", any(feature = "authoring", test)))]
pub use binary_catalog::generate_catalog;
pub use binary_manifest::{BakedQualityLevel, BakedRenderer, GraphicsManifest, RendererManifest, RuntimeManifest};
#[cfg(all(feature = "std", any(feature = "authoring", test)))]
pub use catalog::TomlCatalog;
#[cfg(feature = "std")]
pub use catalog::{Catalog, CatalogEntry, ComposableCatalog, GroupDescriptor, GroupId};
#[cfg(feature = "std")]
pub use compress::decompress;
#[cfg(all(feature = "std", any(feature = "authoring", test)))]
pub use compress::{DEFAULT_ZSTD_LEVEL, MAX_ZSTD_LEVEL, compress, compress_with_level};
#[cfg(any(feature = "authoring", test))]
pub use content_image::ContentImageBuilder;
pub use content_image::{ContentImage, ContentImageError, ImageEntry};
#[cfg(feature = "development")]
pub use development::{DevelopmentCatalog, DevelopmentProvider};
pub use error::AssetError;
#[cfg(feature = "std")]
pub use eviction::{AssetMemoryConfig, LruPool, MemoryPressureEvent, PriorityTier};
pub use group_handle::GroupHandle;
pub use handle::{Handle, UntypedHandle};
#[cfg(feature = "hot-reload")]
pub use hot_reload::{HotReloadRequest, hot_reload_system};
pub use loader::{ArtifactReader, AssetLoader, Bytes, BytesLoader, LoadContext, Text, TextLoader};
#[cfg(feature = "std")]
pub use plugin::AssetLoaderPlugin;
#[cfg(all(feature = "std", not(target_arch = "wasm32")))]
pub use provider::AsyncAssetProvider;
#[cfg(all(feature = "std", not(target_arch = "wasm32"), feature = "http"))]
pub use provider::HttpProvider;
#[cfg(feature = "std")]
pub use provider::{AssetProvider, LocalProvider, MemoryProvider, PackedMemoryProvider};
#[cfg(feature = "std")]
pub use server::{AssetEvent, AssetServer};
pub use startup_world::{StartupWorldError, StartupWorldPaths};

pub mod engine;
pub mod script;

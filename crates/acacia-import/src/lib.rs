#[cfg(feature = "acacia-graph")]
mod acaciadata_graph;
pub mod acaciadata_importer;
#[cfg(feature = "acacia-render2d")]
pub mod aseprite_importer;
#[cfg(any(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
pub mod atex_texture_encoder;
#[cfg(feature = "acacia-audio")]
pub mod audio_importer;
#[cfg(feature = "acacia-render")]
pub mod compression;
pub mod copy_importer;
pub mod debounce;
#[cfg(feature = "acacia-import-fbx")]
pub mod fbx_importer;
#[cfg(feature = "acacia-import-gltf")]
pub mod gltf_importer;
#[cfg(feature = "acacia-render")]
pub mod image_importer;
#[cfg(feature = "acacia-render3d")]
pub mod mesh_importer;
pub mod native_importer;
pub mod node_importer;
#[cfg(feature = "acacia-import-obj")]
pub mod obj_importer;
pub mod pipeline;
pub mod plugin;
pub mod project_catalog;
pub mod registry;
pub mod rename_detect;
#[cfg(feature = "acacia-render")]
pub mod shader_importer;
#[cfg(feature = "acacia-render2d")]
pub mod sprite_atlas_importer;
#[cfg(feature = "acacia-render2d")]
pub mod sprite_emit;
pub mod sprite_settings;
#[cfg(feature = "acacia-render2d")]
pub mod sprite_sheet_importer;
#[cfg(feature = "acacia-render2d")]
pub mod sprite_slicing;
pub mod systems;
#[cfg(feature = "acacia-terrain")]
pub mod terrain_data_importer;
#[cfg(feature = "acacia-terrain")]
pub mod terrain_settings;
#[cfg(feature = "acacia-render2d")]
pub mod tile_data_importer;
#[cfg(feature = "acacia-render2d")]
pub mod tiled_map;
#[cfg(feature = "acacia-render2d")]
pub mod tiled_map_importer;
#[cfg(feature = "acacia-render2d")]
mod tiled_object;
#[cfg(feature = "acacia-render2d")]
pub mod tiled_tileset;
#[cfg(feature = "acacia-render2d")]
mod tiled_tileset_emit;
#[cfg(feature = "acacia-render2d")]
pub mod tileset_importer;
#[cfg(feature = "acacia-render2d")]
pub mod tileset_settings;
#[cfg(feature = "acacia-render2d")]
pub mod tileset_slicing;
#[cfg(feature = "acacia-ui")]
pub mod ui_document_importer;
#[cfg(feature = "acacia-video")]
pub mod video_importer;
pub mod watcher;

pub use acacia_asset::ImporterMetadata;
#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
pub use acaciadata_importer::AcaciaDataImporter;
#[cfg(feature = "acacia-render2d")]
pub use aseprite_importer::AsepriteImporter;
#[cfg(any(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
pub use atex_texture_encoder::AtexTextureEncoder;
#[cfg(feature = "acacia-audio")]
pub use audio_importer::AudioImporter;
pub use copy_importer::CopyImporter;
pub use debounce::EventDebouncer;
#[cfg(feature = "acacia-import-fbx")]
pub use fbx_importer::FbxImporter;
#[cfg(feature = "acacia-import-gltf")]
pub use gltf_importer::GltfImporter;
#[cfg(feature = "acacia-render")]
pub use image_importer::ImageImporter;
pub use native_importer::NativeImporterAdapter;
pub use node_importer::{NodeImporter, NODE_IMPORTER_FINGERPRINT};
#[cfg(feature = "acacia-import-obj")]
pub use obj_importer::ObjImporter;
pub use pipeline::{
    compose_importer_fingerprint_salt, compute_input_fingerprint, ArtifactChange,
    ArtifactChangeKind, ImportOptions, ImportOutcome, ImportPipeline,
};
pub use plugin::AssetWatcherPlugin;
pub use project_catalog::{
    project_importer_registry, HostPluginRole, ProjectImporterCatalogError,
};
pub use registry::{ImporterRegistrationError, ImporterRegistry, ImporterResolutionError};
#[cfg(feature = "acacia-render")]
pub use shader_importer::ShaderImporter;
#[cfg(feature = "acacia-render2d")]
pub use sprite_atlas_importer::SpriteAtlasImporter;
#[cfg(feature = "acacia-render2d")]
pub use sprite_sheet_importer::SpriteSheetImporter;
pub use systems::poll_watcher_system;
#[cfg(feature = "acacia-terrain")]
pub use terrain_data_importer::{TerrainTileImporter, TERRAIN_TILE_IMPORTER_V1};
#[cfg(feature = "acacia-terrain")]
pub use terrain_settings::{TerrainHeightmapFormat, TerrainImportRole, TerrainImportSettings};
#[cfg(feature = "acacia-render2d")]
pub use tile_data_importer::TileDataImporter;
#[cfg(feature = "acacia-render2d")]
pub use tiled_map::{
    from_str as tiled_from_str, from_tmj_str, from_tmx_str, EmbeddedTileset, Layer, ObjectLayer,
    ObjectShape, Orientation, PropertyValue, RenderOrder, TileDef, TileLayer, TiledMap,
    TiledObject, TiledParseError, TilesetImage, TilesetRef,
};
#[cfg(feature = "acacia-render2d")]
pub use tiled_map_importer::{TiledMapImporter, TILED_MAP_IMPORTER_FINGERPRINT};
#[cfg(feature = "acacia-render2d")]
pub use tiled_tileset::{
    from_str as tiled_tileset_from_str, from_tsj_str, from_tsx_str, TiledTileset,
};
#[cfg(feature = "acacia-render2d")]
pub use tileset_importer::{TilesetImporter, TILESET_IMPORTER_FINGERPRINT};
#[cfg(feature = "acacia-render2d")]
pub use tileset_settings::{
    merge_with_defaults, GridParams, SimpleCollision, SlicingMode, TileCollisionSettings,
    TileOverride, TilesetColorSpace, TilesetFilter, TilesetImportSettings, TilesetSettingsError,
    TilesetSliceSettings, TilesetTextureSettings, TilesetWrap,
};
#[cfg(feature = "acacia-render2d")]
pub use tileset_slicing::{slice_grid, to_stored_tileset, SlicedTile};
#[cfg(feature = "acacia-ui")]
pub use ui_document_importer::{UIDocumentImporter, UI_DOCUMENT_IMPORTER_V1};
pub use watcher::{AssetWatcher, WatchEvent};

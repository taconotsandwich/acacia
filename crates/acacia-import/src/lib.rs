#[cfg(feature = "acacia-graph")]
mod acaciadata_graph;
pub mod acaciadata_importer;
#[cfg(any(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
pub mod atex_texture_encoder;
#[cfg(feature = "acacia-audio")]
pub mod audio_importer;
pub mod copy_importer;
pub mod debounce;
mod evaluation;
#[cfg(feature = "acacia-import-fbx")]
pub mod fbx_importer;
#[cfg(feature = "acacia-import-gltf")]
pub mod gltf_importer;
#[cfg(feature = "acacia-render")]
mod image_import_settings;
#[cfg(feature = "acacia-render")]
pub mod image_importer;
#[cfg(feature = "acacia-render3d")]
pub mod mesh_importer;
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
pub mod sprite_sheet_importer;
pub mod systems;
#[cfg(feature = "acacia-terrain")]
pub mod terrain_data_importer;
#[cfg(feature = "acacia-tilemap")]
pub mod tile_data_importer;
#[cfg(feature = "acacia-tilemap")]
pub mod tiled_map;
#[cfg(feature = "acacia-tilemap")]
pub mod tiled_map_importer;
#[cfg(feature = "acacia-tilemap")]
mod tiled_object;
#[cfg(feature = "acacia-tilemap")]
pub mod tiled_tileset;
#[cfg(feature = "acacia-tilemap")]
mod tiled_tileset_emit;
#[cfg(feature = "acacia-tilemap")]
pub mod tileset_importer;
#[cfg(feature = "acacia-tilemap")]
pub mod tileset_settings;
#[cfg(feature = "acacia-tilemap")]
pub mod tileset_slicing;
#[cfg(feature = "acacia-ui")]
pub mod ui_document_importer;
#[cfg(feature = "acacia-video")]
pub mod video_importer;
pub mod watcher;

#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::BTreeMap;
    use std::path::Path;

    use acacia_asset::{
        hash_file, AssetKey, ImportActionIdentity, ImportAnalyzeRequest, ImportExecuteRequest,
        ImportPrimaryInput, ImportTarget, ImporterActionIdentity, ImporterImplementation,
        ImporterSettings,
    };
    use acacia_core::AssetId;

    pub(crate) fn execute_request(
        asset_id: AssetId,
        source_path: impl Into<String>,
        output_dir: impl Into<String>,
        settings: ImporterSettings,
    ) -> ImportExecuteRequest {
        let source_path = source_path.into();
        let asset_root = Path::new(&source_path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy()
            .to_string();
        execute_request_for(
            asset_id,
            source_path,
            output_dir,
            asset_root,
            settings,
            ImportTarget::default(),
        )
    }

    pub(crate) fn execute_request_for(
        asset_id: AssetId,
        source_path: impl Into<String>,
        output_dir: impl Into<String>,
        asset_root: impl Into<String>,
        settings: ImporterSettings,
        target: ImportTarget,
    ) -> ImportExecuteRequest {
        let source_path = Path::new(&source_path.into())
            .canonicalize()
            .expect("canonical test source")
            .to_string_lossy()
            .into_owned();
        let asset_root = Path::new(&asset_root.into())
            .canonicalize()
            .expect("canonical test asset root")
            .to_string_lossy()
            .into_owned();
        let relative_source = Path::new(&source_path)
            .strip_prefix(Path::new(&asset_root))
            .expect("test source must be below its asset root");
        let relative_source = relative_source
            .to_str()
            .expect("test source path must be UTF-8");
        #[cfg(not(windows))]
        assert!(
            !relative_source.contains('\\'),
            "test source path must not contain a Unix backslash"
        );
        #[cfg(windows)]
        let relative_source = relative_source.replace('\\', "/");
        let source_key = AssetKey::project(format!("assets/{relative_source}")).unwrap();
        let primary = ImportPrimaryInput::new(
            asset_id,
            source_key,
            hash_file(Path::new(&source_path)).expect("hash test source"),
        )
        .unwrap();
        let importer = ImporterActionIdentity::new(
            "test.fixture",
            "test",
            "test-fixture",
            "acacia-core",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap();
        let action =
            ImportActionIdentity::new(primary, Vec::new(), Vec::new(), settings, target, importer)
                .unwrap();
        ImportExecuteRequest::new(action, source_path, output_dir, asset_root).unwrap()
    }

    pub(crate) fn analyze_request(
        source_path: impl Into<String>,
        asset_dir: impl Into<String>,
    ) -> ImportAnalyzeRequest {
        let asset_id = AssetId::new();
        let source_key = AssetKey::project(format!("assets/test-{asset_id}.source")).unwrap();
        ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            source_path,
            asset_dir,
            ImporterSettings::empty(),
            ImportTarget::default(),
            BTreeMap::from([(source_key, asset_id)]),
        )
        .unwrap()
    }
}

pub use acacia_asset::ImporterCatalogError;
pub use acacia_asset::ImporterMetadata;
pub use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureContractError, ImportFailureKind,
    ImportFailurePhase,
};
#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
pub use acaciadata_importer::AcaciaDataImporter;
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
pub use evaluation::{ImportEvaluation, ImportEvaluationStatus};
#[cfg(feature = "acacia-import-fbx")]
pub use fbx_importer::FbxImporter;
#[cfg(feature = "acacia-import-gltf")]
pub use gltf_importer::GltfImporter;
#[cfg(feature = "acacia-render")]
pub use image_importer::ImageImporter;
pub use node_importer::{NodeImporter, NODE_IMPORTER_ALGORITHM};
#[cfg(feature = "acacia-import-obj")]
pub use obj_importer::ObjImporter;
pub use pipeline::{
    ArtifactChange, ArtifactChangeKind, ImportOptions, ImportOutcome, ImportPipeline,
};
pub use plugin::AssetWatcherPlugin;
pub use project_catalog::{project_importer_registry, HostPluginRole};
pub use registry::{ActionMaterializationFailure, ImporterRegistry, ImporterResolutionError};
#[cfg(feature = "acacia-render")]
pub use shader_importer::ShaderImporter;
#[cfg(feature = "acacia-render2d")]
pub use sprite_atlas_importer::SpriteAtlasImporter;
#[cfg(feature = "acacia-render2d")]
pub use sprite_sheet_importer::SpriteSheetImporter;
pub use systems::poll_watcher_system;
#[cfg(feature = "acacia-terrain")]
pub use terrain_data_importer::{TerrainTileImporter, TERRAIN_TILE_IMPORTER_V1};
#[cfg(feature = "acacia-tilemap")]
pub use tile_data_importer::TileDataImporter;
#[cfg(feature = "acacia-tilemap")]
pub use tiled_map::{
    from_str as tiled_from_str, from_tmj_str, from_tmx_str, EmbeddedTileset, Layer, ObjectLayer,
    ObjectShape, Orientation, PropertyValue, RenderOrder, TileDef, TileLayer, TiledMap,
    TiledObject, TiledParseError, TilesetImage, TilesetRef,
};
#[cfg(feature = "acacia-tilemap")]
pub use tiled_map_importer::{TiledMapImporter, TILED_MAP_IMPORTER_ALGORITHM};
#[cfg(feature = "acacia-tilemap")]
pub use tiled_tileset::{
    from_str as tiled_tileset_from_str, from_tsj_str, from_tsx_str, TiledTileset,
};
#[cfg(feature = "acacia-tilemap")]
pub use tileset_importer::{TilesetImporter, TILESET_IMPORTER_ALGORITHM};
#[cfg(feature = "acacia-tilemap")]
pub use tileset_settings::{
    merge_with_defaults, GridParams, SimpleCollision, SlicingMode, TileCollisionSettings,
    TileOverride, TilesetColorSpace, TilesetFilter, TilesetImportSettings, TilesetSettingsError,
    TilesetSliceSettings, TilesetTextureSettings, TilesetWrap,
};
#[cfg(feature = "acacia-tilemap")]
pub use tileset_slicing::{slice_grid, to_stored_tileset, SlicedTile};
#[cfg(feature = "acacia-ui")]
pub use ui_document_importer::{UIDocumentImporter, UI_DOCUMENT_IMPORTER_V1};
pub use watcher::{AssetWatcher, WatchEvent};

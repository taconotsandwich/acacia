#[cfg(all(feature = "acacia-graph", any(test, feature = "import-worker")))]
mod acaciadata_graph;
#[cfg(any(test, feature = "import-worker"))]
mod acaciadata_importer;
pub(crate) mod action_cache;
#[cfg(all(
    any(
        feature = "acacia-import-gltf",
        feature = "acacia-import-fbx",
        feature = "acacia-import-obj"
    ),
    any(test, feature = "import-worker")
))]
mod atex_texture_encoder;
#[cfg(all(feature = "acacia-audio", any(test, feature = "import-worker")))]
mod audio_importer;
#[cfg(any(test, feature = "import-worker"))]
mod copy_importer;
pub mod debounce;
mod evaluation;
#[cfg(all(feature = "acacia-import-fbx", any(test, feature = "import-worker")))]
mod fbx_importer;
#[cfg(all(feature = "acacia-import-gltf", any(test, feature = "import-worker")))]
mod gltf_importer;
#[cfg(all(feature = "acacia-render", any(test, feature = "import-worker")))]
mod image_import_settings;
#[cfg(all(feature = "acacia-render", any(test, feature = "import-worker")))]
mod image_importer;
#[cfg(all(test, feature = "import-worker-fixtures"))]
mod integration_tests;
#[cfg(all(feature = "acacia-render3d", any(test, feature = "import-worker")))]
mod mesh_importer;
#[cfg(any(test, feature = "import-worker"))]
mod node_importer;
#[cfg(all(feature = "acacia-import-obj", any(test, feature = "import-worker")))]
mod obj_importer;
mod pipeline;
pub mod plugin;
mod project_catalog;
mod project_service;
mod registry;
pub mod rename_detect;
#[cfg(all(feature = "acacia-render", any(test, feature = "import-worker")))]
mod shader_importer;
#[cfg(all(feature = "acacia-render2d", any(test, feature = "import-worker")))]
mod sprite_atlas_importer;
#[cfg(all(feature = "acacia-render2d", any(test, feature = "import-worker")))]
mod sprite_sheet_importer;
pub mod systems;
#[cfg(all(feature = "acacia-terrain", any(test, feature = "import-worker")))]
mod terrain_data_importer;
#[cfg(all(feature = "acacia-tilemap", any(test, feature = "import-worker")))]
mod tile_data_importer;
#[cfg(feature = "acacia-tilemap")]
pub mod tiled_map;
#[cfg(all(feature = "acacia-tilemap", any(test, feature = "import-worker")))]
mod tiled_map_importer;
#[cfg(feature = "acacia-tilemap")]
mod tiled_object;
#[cfg(feature = "acacia-tilemap")]
pub mod tiled_tileset;
#[cfg(all(feature = "acacia-tilemap", any(test, feature = "import-worker")))]
mod tiled_tileset_emit;
#[cfg(all(feature = "acacia-tilemap", any(test, feature = "import-worker")))]
mod tileset_importer;
#[cfg(feature = "acacia-tilemap")]
pub mod tileset_settings;
#[cfg(feature = "acacia-tilemap")]
pub mod tileset_slicing;
#[cfg(all(feature = "acacia-ui", any(test, feature = "import-worker")))]
mod ui_document_importer;
#[cfg(all(feature = "acacia-video", any(test, feature = "import-worker")))]
mod video_importer;
pub mod watcher;
mod worker;

#[cfg(feature = "import-worker")]
pub use worker::{run_stdio as run_import_worker_stdio, WorkerProcessError};
#[cfg(feature = "import-worker-fixtures")]
pub use worker::{WorkerPoolConfig, WorkerPoolConfigError};

#[cfg(feature = "import-worker-fixtures")]
pub fn start_project_import_service_fixture(
    project_root: impl AsRef<std::path::Path>,
    executable: &std::path::Path,
    initialization: &acacia_import_protocol::WorkerInitialization,
    config: WorkerPoolConfig,
) -> Result<ProjectImportService, ImportFailure> {
    ProjectImportService::fixture(project_root, executable, initialization, config)
}

#[cfg(test)]
pub(crate) mod test_support {
    #[cfg(any(feature = "acacia-tilemap", feature = "acacia-graph"))]
    use std::collections::BTreeMap;
    use std::path::Path;

    #[cfg(any(feature = "acacia-tilemap", feature = "acacia-graph"))]
    use acacia_asset::ImportAnalyzeRequest;
    use acacia_asset::{
        hash_file, AssetKey, ImportActionIdentity, ImportExecuteRequest, ImportPrimaryInput,
        ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
    };
    use acacia_core::AssetId;

    #[cfg(feature = "import-worker-fixtures")]
    pub(crate) fn fixture_importer_registry(
        target: ImportTarget,
        engine_packages: &[&str],
    ) -> crate::registry::ImporterRegistry {
        let executable = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker");
        let packages = std::iter::once("acacia-core")
            .chain(engine_packages.iter().copied())
            .map(str::to_string)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let initialization = acacia_import_protocol::WorkerInitialization::new(
            "acacia-test-engine",
            target,
            packages,
            Vec::new(),
        )
        .expect("fixture worker initialization");
        crate::registry::ImporterRegistry::start_worker(
            std::path::Path::new(&executable),
            &initialization,
        )
        .expect("start fixture importer registry")
    }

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

    #[cfg(any(feature = "acacia-tilemap", feature = "acacia-graph"))]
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
#[cfg(all(any(feature = "acacia-animation", feature = "acacia-render2d"), test))]
pub(crate) use acaciadata_importer::AcaciaDataImporter;
#[cfg(test)]
pub(crate) use copy_importer::CopyImporter;
pub use debounce::EventDebouncer;
pub use evaluation::{ImportEvaluation, ImportEvaluationStatus};
pub use pipeline::{
    ArtifactChange, ArtifactChangeKind, ImportBatchAction, ImportBatchActionCompletion,
    ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOptions,
    ImportOutcome,
};
pub use plugin::AssetWatcherPlugin;
pub use project_catalog::HostPluginRole;
pub use project_service::{
    ProjectGenerationActivation, ProjectImportService, ProjectImportTransaction,
};
pub use systems::poll_watcher_system;
#[cfg(feature = "acacia-tilemap")]
pub use tiled_map::{
    from_str as tiled_from_str, from_tmj_str, from_tmx_str, EmbeddedTileset, Layer, ObjectLayer,
    ObjectShape, Orientation, PropertyValue, RenderOrder, TileDef, TileLayer, TiledMap,
    TiledObject, TiledParseError, TilesetImage, TilesetRef,
};
#[cfg(feature = "acacia-tilemap")]
pub use tiled_tileset::{
    from_str as tiled_tileset_from_str, from_tsj_str, from_tsx_str, TiledTileset,
};
#[cfg(feature = "acacia-tilemap")]
pub use tileset_settings::{
    merge_with_defaults, GridParams, SimpleCollision, SlicingMode, TileCollisionSettings,
    TileOverride, TilesetColorSpace, TilesetFilter, TilesetImportSettings, TilesetSettingsError,
    TilesetSliceSettings, TilesetTextureSettings, TilesetWrap,
};
#[cfg(feature = "acacia-tilemap")]
pub use tileset_slicing::{slice_grid, to_stored_tileset, SlicedTile};
pub use watcher::{AssetWatcher, WatchEvent};

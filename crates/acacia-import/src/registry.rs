use std::collections::HashMap;
use std::path::{Path, PathBuf};

mod builtins;
#[cfg(test)]
mod catalog_tests;

use acacia_asset::{
    normalize_importer_extension, validate_engine_identity, AssetRegistry, AssetRegistryError,
    ImportActionIdentity, ImportAnalyzeRequest, ImportManifest, ImportTarget,
    ImportValidateSettingsRequest, Importer, ImporterBinding, ImporterCatalog,
    ImporterCatalogEntry, ImporterCatalogError, ImporterImplementation, RegistryEntry,
};

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ImporterResolutionError {
    #[error("source `{path}` has no file extension")]
    MissingExtension { path: PathBuf },
    #[error("source `{path}` has a non-UTF-8 file extension")]
    NonUtf8Extension { path: PathBuf },
    #[error("file extension `{extension}` is malformed")]
    MalformedExtension { extension: String },
    #[error("no importer owns file extension `{extension}`")]
    UnknownExtension { extension: String },
    #[error("no importer is registered with id `{id}`")]
    UnknownImporterId { id: String },
}

#[derive(Debug, thiserror::Error)]
pub enum ActionMaterializationFailure {
    #[error(transparent)]
    ImporterUnavailable(AssetRegistryError),
    #[error(transparent)]
    ImporterRejected(AssetRegistryError),
    #[error(transparent)]
    InvalidAction(AssetRegistryError),
}

pub struct ImporterRegistry {
    engine_identity: String,
    importers: Vec<Box<dyn Importer>>,
    catalog: ImporterCatalog,
    id_map: HashMap<String, usize>,
}

impl ImporterRegistry {
    pub fn new(engine_identity: impl Into<String>) -> Result<Self, ImporterCatalogError> {
        let engine_identity = engine_identity.into();
        validate_engine_identity(&engine_identity)?;
        Ok(Self {
            engine_identity,
            importers: Vec::new(),
            catalog: ImporterCatalog::empty(),
            id_map: HashMap::new(),
        })
    }

    pub fn register(
        &mut self,
        importer: impl Importer,
        implementation: ImporterImplementation,
    ) -> Result<(), ImporterCatalogError> {
        let candidate =
            ImporterCatalogEntry::from_importer(&importer, implementation, &self.engine_identity)?;
        let id = candidate.metadata().id.clone();
        let mut entries = self.catalog.importers().to_vec();
        entries.push(candidate);
        let catalog = ImporterCatalog::new(entries)?;
        let metadata = catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().id == id)
            .expect("validated catalog must contain the candidate importer")
            .metadata();

        let idx = self.importers.len();
        self.importers.push(Box::new(importer));
        self.id_map.insert(metadata.id.clone(), idx);
        self.catalog = catalog;
        Ok(())
    }

    pub(super) fn register_builtin(&mut self, importer: impl Importer) {
        self.register(importer, ImporterImplementation::BuiltIn)
            .expect("built-in importer metadata must form a valid, collision-free catalog");
    }

    pub fn resolve(&self, path: &Path) -> Result<&dyn Importer, ImporterResolutionError> {
        let owner = self.catalog_entry_for_source(path)?;
        self.resolve_by_id(&owner.metadata().id)
    }

    pub(crate) fn catalog_entry_for_source(
        &self,
        path: &Path,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        let extension =
            path.extension()
                .ok_or_else(|| ImporterResolutionError::MissingExtension {
                    path: path.to_path_buf(),
                })?;
        let extension =
            extension
                .to_str()
                .ok_or_else(|| ImporterResolutionError::NonUtf8Extension {
                    path: path.to_path_buf(),
                })?;
        self.catalog_entry_for_extension(extension)
    }

    pub fn resolve_extension(
        &self,
        extension: &str,
    ) -> Result<&dyn Importer, ImporterResolutionError> {
        let owner = self.catalog_entry_for_extension(extension)?;
        self.resolve_by_id(&owner.metadata().id)
    }

    fn catalog_entry_for_extension(
        &self,
        extension: &str,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        let normalized = normalize_importer_extension(extension).ok_or_else(|| {
            ImporterResolutionError::MalformedExtension {
                extension: extension.to_string(),
            }
        })?;
        self.catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().extensions.contains(&normalized))
            .ok_or(ImporterResolutionError::UnknownExtension {
                extension: normalized,
            })
    }

    pub fn resolve_by_id(&self, id: &str) -> Result<&dyn Importer, ImporterResolutionError> {
        let idx = self
            .id_map
            .get(id)
            .ok_or_else(|| ImporterResolutionError::UnknownImporterId { id: id.to_string() })?;
        Ok(self.importers[*idx].as_ref())
    }

    pub fn catalog_entry_by_id(
        &self,
        id: &str,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        self.catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().id == id)
            .ok_or_else(|| ImporterResolutionError::UnknownImporterId { id: id.to_string() })
    }

    pub fn default_binding_for_source(
        &self,
        path: &Path,
    ) -> Result<ImporterBinding, AssetRegistryError> {
        self.catalog.default_binding_for_source(path)
    }

    pub fn validate_registry(&self, registry: &AssetRegistry) -> Result<(), AssetRegistryError> {
        self.catalog.validate_registry(registry)
    }

    pub fn validate_registry_entry(&self, entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
        self.catalog.validate_registry_entry(entry)
    }

    pub fn replace_importer_settings(
        &self,
        registry: &mut AssetRegistry,
        id: acacia_core::AssetId,
        settings: acacia_asset::ImporterSettings,
    ) -> Result<(), AssetRegistryError> {
        self.catalog
            .replace_registry_importer_settings(registry, id, settings)
    }

    pub fn materialize_action(
        &self,
        importer_id: &str,
        request: &ImportAnalyzeRequest,
        manifest: &ImportManifest,
    ) -> Result<ImportActionIdentity, ActionMaterializationFailure> {
        let entry = self
            .catalog_entry_by_id(importer_id)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))
            .map_err(ActionMaterializationFailure::ImporterUnavailable)?;
        if manifest.target() != request.target() {
            return Err(ActionMaterializationFailure::InvalidAction(
                AssetRegistryError::Import(format!(
                    "import action target `{}` does not match manifest target `{}`",
                    serde_json::to_string(request.target()).expect("import target must serialize"),
                    serde_json::to_string(manifest.target()).expect("import target must serialize")
                )),
            ));
        }
        let validated = crate::pipeline::validate_action_request(request)
            .map_err(ActionMaterializationFailure::InvalidAction)?;
        entry
            .settings_schema()
            .validate(request.settings())
            .map_err(AssetRegistryError::from)
            .map_err(ActionMaterializationFailure::InvalidAction)?;
        let importer = self
            .resolve_by_id(importer_id)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))
            .map_err(ActionMaterializationFailure::ImporterUnavailable)?;
        importer
            .validate_settings(&ImportValidateSettingsRequest {
                settings: request.settings().clone(),
            })
            .map_err(ActionMaterializationFailure::ImporterRejected)?;
        let analysis = importer
            .analyze(request)
            .map_err(ActionMaterializationFailure::ImporterRejected)?;
        analysis
            .validate_for(request)
            .map_err(AssetRegistryError::from)
            .map_err(ActionMaterializationFailure::InvalidAction)?;
        crate::pipeline::materialize_import_action(request, &analysis, entry, manifest, validated)
            .map_err(ActionMaterializationFailure::InvalidAction)
    }

    pub fn register_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<acacia_core::AssetId, AssetRegistryError> {
        self.catalog
            .register_imported_source(registry, path, type_name)
    }

    pub fn configure_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
        settings: acacia_asset::ImporterSettings,
    ) -> Result<acacia_core::AssetId, AssetRegistryError> {
        self.catalog
            .configure_imported_source(registry, path, type_name, settings)
    }

    pub fn has_importer_for_file(&self, path: &Path) -> bool {
        self.resolve(path).is_ok()
    }

    pub fn catalog(&self) -> &ImporterCatalog {
        &self.catalog
    }

    pub fn engine_identity(&self) -> &str {
        &self.engine_identity
    }

    /// Build an `ImportPipeline` from this registry, transferring all
    /// importers into the pipeline. Uses the default editor target.
    pub fn into_pipeline(
        self,
        project_root: impl Into<std::path::PathBuf>,
    ) -> crate::pipeline::ImportPipeline {
        self.into_pipeline_with_target(project_root, ImportTarget::default())
    }

    /// Build an `ImportPipeline` for an exact import target.
    pub fn into_pipeline_with_target(
        self,
        project_root: impl Into<std::path::PathBuf>,
        target: ImportTarget,
    ) -> crate::pipeline::ImportPipeline {
        crate::pipeline::ImportPipeline::with_importer_registry(project_root, target, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copy_importer::CopyImporter;
    #[cfg(feature = "acacia-import-gltf")]
    use crate::gltf_importer::GltfImporter;
    #[cfg(feature = "acacia-render")]
    use crate::image_importer::ImageImporter;
    use std::path::PathBuf;

    #[cfg(any(feature = "acacia-import-gltf", feature = "acacia-render"))]
    fn supports_extension(importer: &dyn Importer, extension: &str) -> bool {
        importer
            .metadata()
            .extensions
            .iter()
            .any(|candidate| candidate == extension)
    }

    #[test]
    fn builtins_registration_is_split_by_package_domain() {
        let builtins_src = include_str!("registry/builtins.rs");
        let packages_src = include_str!("registry/builtins/packages.rs");

        assert!(
            builtins_src.contains("packages::register_enabled_importers"),
            "built-in importer registry root must delegate package importer registration"
        );
        for token in [
            "register_render_importers",
            "register_render2d_importers",
            "register_render3d_importers",
            "register_acaciadata_importer",
            "register_gltf_importer",
            "register_fbx_importer",
            "register_obj_importer",
            "register_audio_importers",
            "register_video_importers",
            "register_terrain_importers",
            "register_ui_importers",
        ] {
            assert!(
                packages_src.contains(token),
                "package importer registry module must own `{token}`"
            );
            assert!(
                !builtins_src.contains(token),
                "built-in importer registry root must not own `{token}`"
            );
        }
    }

    #[test]
    fn unknown_extension_is_rejected() {
        let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
        registry
            .register(CopyImporter, ImporterImplementation::BuiltIn)
            .expect("register copy importer");
        assert_eq!(
            registry
                .resolve(Path::new("archive.zip"))
                .err()
                .expect("zip should be unsupported"),
            ImporterResolutionError::UnknownExtension {
                extension: "zip".to_string()
            }
        );
    }

    #[cfg(feature = "acacia-import-gltf")]
    #[test]
    fn registered_importer_returned_for_known_extension() {
        let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
        registry
            .register(CopyImporter, ImporterImplementation::BuiltIn)
            .expect("register copy importer");
        registry
            .register(GltfImporter::default(), ImporterImplementation::BuiltIn)
            .expect("register glTF importer");
        let importer = registry.resolve(Path::new("model.glb")).unwrap();
        assert!(supports_extension(importer, "glb"));
        assert!(supports_extension(importer, "gltf"));
        assert_eq!(
            registry
                .resolve_by_id("gltf")
                .map(|importer| importer.metadata().id),
            Ok("gltf".to_owned())
        );
    }

    #[cfg(feature = "acacia-render")]
    #[test]
    fn case_insensitive_extension_lookup() {
        let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
        registry
            .register(CopyImporter, ImporterImplementation::BuiltIn)
            .expect("register copy importer");
        registry
            .register(ImageImporter::default(), ImporterImplementation::BuiltIn)
            .expect("register image importer");
        let importer = registry.resolve(Path::new("photo.PNG")).unwrap();
        assert!(supports_extension(importer, "png"));
    }

    #[cfg(all(
        feature = "acacia-render",
        feature = "acacia-render2d",
        feature = "acacia-tilemap",
        feature = "acacia-render3d",
        feature = "acacia-import-gltf",
        feature = "acacia-import-fbx",
        feature = "acacia-import-obj",
        feature = "acacia-animation",
        feature = "acacia-audio",
        feature = "acacia-terrain",
        feature = "acacia-ui"
    ))]
    #[test]
    fn with_defaults_has_all_importers() {
        let registry = ImporterRegistry::with_defaults("acacia-test-engine").unwrap();

        let glb = registry.resolve(Path::new("a.glb")).unwrap();
        assert!(supports_extension(glb, "glb"));

        let fbx = registry.resolve(Path::new("character.fbx")).unwrap();
        assert!(supports_extension(fbx, "fbx"));

        let obj = registry.resolve(Path::new("prop.obj")).unwrap();
        assert!(supports_extension(obj, "obj"));
        assert_eq!(
            registry
                .resolve_by_id("obj")
                .map(|importer| importer.metadata().id),
            Ok("obj".to_owned())
        );

        let png = registry.resolve(Path::new("b.png")).unwrap();
        assert!(supports_extension(png, "png"));

        let hdr = registry.resolve(Path::new("sky.hdr")).unwrap();
        assert!(supports_extension(hdr, "hdr"));

        let txt = registry.resolve(Path::new("c.txt")).unwrap();
        assert!(supports_extension(txt, "txt"));

        let wgsl = registry.resolve(Path::new("d.wgsl")).unwrap();
        assert!(supports_extension(wgsl, "wgsl"));

        let wav = registry.resolve(Path::new("e.wav")).unwrap();
        assert!(supports_extension(wav, "wav"));

        let ogg = registry.resolve(Path::new("f.ogg")).unwrap();
        assert!(supports_extension(ogg, "ogg"));

        let tileset_import = registry
            .resolve(Path::new("terrain.tilesetimport"))
            .unwrap();
        assert!(supports_extension(tileset_import, "tilesetimport"));

        let tmx = registry.resolve(Path::new("level.tmx")).unwrap();
        assert!(supports_extension(tmx, "tmx"));
        assert_eq!(
            tmx.metadata().algorithm_version,
            crate::TILED_MAP_IMPORTER_ALGORITHM,
            "tmx should map to TiledMapImporter"
        );

        let terrain = registry.resolve(Path::new("world.terrain-tile")).unwrap();
        assert!(supports_extension(terrain, "terrain-tile"));
        assert_eq!(
            terrain.metadata().algorithm_version,
            crate::TERRAIN_TILE_IMPORTER_V1,
            "terrain-tile should map to TerrainTileImporter"
        );

        let tmj = registry.resolve(Path::new("level.tmj")).unwrap();
        assert!(supports_extension(tmj, "tmj"));
        assert_eq!(
            tmj.metadata().algorithm_version,
            crate::TILED_MAP_IMPORTER_ALGORITHM,
            "tmj should map to TiledMapImporter"
        );

        let html = registry.resolve(Path::new("ui/hud.html")).unwrap();
        assert!(supports_extension(html, "html"));
        assert_eq!(
            html.metadata().algorithm_version,
            crate::UI_DOCUMENT_IMPORTER_V1,
            "html should map to UIDocumentImporter"
        );

        let ids = registry
            .catalog()
            .importers()
            .iter()
            .map(|entry| entry.metadata().id.clone())
            .collect::<Vec<_>>();
        assert!(ids.contains(&"copy".to_string()));
        assert!(ids.contains(&"image".to_string()));
        assert!(ids.contains(&"shader".to_string()));
    }

    #[cfg(feature = "acacia-ui")]
    #[test]
    fn registry_with_packages_only_registers_enabled_package_importers() {
        let registry = ImporterRegistry::with_package_filter("acacia-test-engine", |p| {
            matches!(
                p,
                "acacia-core" | "acacia-input" | "acacia-render" | "acacia-ui"
            )
        })
        .unwrap();

        assert!(registry.has_importer_for_file(Path::new("ui/hud.html")));
        assert!(registry.has_importer_for_file(Path::new("copy.txt")));
        assert!(registry.has_importer_for_file(Path::new("data.acaciadata")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));
        assert!(!registry.has_importer_for_file(Path::new("model.fbx")));
        assert!(!registry.has_importer_for_file(Path::new("sound.wav")));
        assert!(!registry.has_importer_for_file(Path::new("world.terrain-tile")));

        let ids = registry
            .catalog()
            .importers()
            .iter()
            .map(|entry| entry.metadata().id.clone())
            .collect::<Vec<_>>();
        assert!(!ids.contains(&"tiled-map".to_string()));
        assert!(!ids.contains(&"fbx".to_string()));
        assert!(!ids.contains(&"audio".to_string()));
        assert!(ids.contains(&"acaciadata".to_string()));
        assert!(!ids.contains(&"terrain-tile".to_string()));
    }

    #[cfg(feature = "acacia-animation")]
    #[test]
    fn registry_with_animation_package_registers_acaciadata_importer() {
        let registry = ImporterRegistry::with_package_filter("acacia-test-engine", |p| {
            matches!(p, "acacia-core" | "acacia-animation")
        })
        .unwrap();

        assert!(registry.has_importer_for_file(Path::new("data.acaciadata")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));

        let ids = registry
            .catalog()
            .importers()
            .iter()
            .map(|entry| entry.metadata().id.clone())
            .collect::<Vec<_>>();
        assert!(ids.contains(&"acaciadata".to_string()));
    }

    #[cfg(feature = "acacia-terrain")]
    #[test]
    fn registry_with_terrain_package_registers_terrain_importer() {
        let registry = ImporterRegistry::with_package_filter("acacia-test-engine", |p| {
            matches!(
                p,
                "acacia-core" | "acacia-render" | "acacia-render3d" | "acacia-terrain"
            )
        })
        .unwrap();
        assert!(registry.has_importer_for_file(Path::new("world.terrain-tile")));
        assert!(!registry.has_importer_for_file(Path::new("model.fbx")));
        assert!(!registry.has_importer_for_file(Path::new("model.glb")));
        assert!(!registry.has_importer_for_file(Path::new("model.obj")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));
    }

    #[cfg(all(
        feature = "acacia-render3d",
        feature = "acacia-import-gltf",
        feature = "acacia-import-fbx",
        feature = "acacia-import-obj"
    ))]
    #[test]
    fn model_format_packages_register_independently() {
        let render3d = ImporterRegistry::with_package_filter("acacia-test-engine", |package| {
            matches!(package, "acacia-core" | "acacia-render" | "acacia-render3d")
        })
        .unwrap();
        assert!(!render3d.has_importer_for_file(Path::new("model.gltf")));
        assert!(!render3d.has_importer_for_file(Path::new("model.fbx")));
        assert!(!render3d.has_importer_for_file(Path::new("model.obj")));

        for (package, extension) in [
            ("acacia-import-gltf", "gltf"),
            ("acacia-import-fbx", "fbx"),
            ("acacia-import-obj", "obj"),
        ] {
            let registry = ImporterRegistry::with_package_filter("acacia-test-engine", |enabled| {
                matches!(enabled, "acacia-core" | "acacia-render" | "acacia-render3d")
                    || enabled == package
            })
            .unwrap();
            assert!(registry.has_importer_for_file(Path::new(&format!("model.{extension}"))));
            for other in ["gltf", "fbx", "obj"] {
                if other != extension {
                    assert!(!registry.has_importer_for_file(Path::new(&format!("model.{other}"))));
                }
            }
        }
    }

    #[test]
    fn into_pipeline_creates_working_pipeline() {
        let id = acacia_core::AssetId::new();
        let cache_dir = std::env::temp_dir().join(format!("acacia-reg-test-c-{}", id));
        let asset_dir = cache_dir.join("assets");
        std::fs::create_dir_all(&cache_dir).expect("create cache dir");
        std::fs::create_dir_all(&asset_dir).expect("create asset dir");

        let source = asset_dir.join("data.txt");
        std::fs::write(&source, b"some text data").expect("write source");

        let registry = ImporterRegistry::with_defaults("acacia-test-engine").unwrap();
        let mut pipeline = registry.into_pipeline(&cache_dir);
        let result = pipeline.import_file(&source);
        assert!(result.is_ok(), "pipeline from registry should import txt");

        std::fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn file_with_no_extension_is_rejected() {
        let registry = ImporterRegistry::with_defaults("acacia-test-engine").unwrap();
        let path = PathBuf::from("Makefile");
        assert_eq!(
            registry
                .resolve(&path)
                .err()
                .expect("extensionless source should be unsupported"),
            ImporterResolutionError::MissingExtension { path }
        );
    }
}

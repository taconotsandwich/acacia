use std::collections::HashMap;
use std::path::Path;

#[cfg(feature = "acacia-render")]
use acacia_asset::TextureFormatOverride;
use acacia_asset::{Importer, PlatformProfile};
use acacia_engine_packages::ResolvedEnginePackages;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImporterDescriptor {
    pub id: String,
    pub extensions: Vec<String>,
    pub is_fallback: bool,
}

/// Registry that maps file extensions to their importer implementations.
///
/// Each extension is mapped to an index into the `importers` vec. When no
/// specific importer is registered for a given extension, the fallback
/// importer is returned.
pub struct ImporterRegistry {
    importers: Vec<Box<dyn Importer>>,
    extension_map: HashMap<String, usize>,
    fallback_idx: usize,
}

impl ImporterRegistry {
    /// Create a new registry with the given fallback importer.
    ///
    /// The fallback is used for any file extension that has no specific
    /// importer registered.
    pub fn new(fallback: impl Importer) -> Self {
        let importers = vec![Box::new(fallback) as Box<dyn Importer>];
        Self {
            importers,
            extension_map: HashMap::new(),
            fallback_idx: 0,
        }
    }

    /// Register an importer for one or more extensions.
    ///
    /// The importer is stored once and all its declared extensions are mapped
    /// to it. Extensions are stored in lowercase for case-insensitive lookup.
    pub fn register(&mut self, importer: impl Importer) {
        let idx = self.importers.len();
        let extensions: Vec<String> = importer
            .extensions()
            .iter()
            .map(|e| e.to_lowercase())
            .collect();
        self.importers.push(Box::new(importer));
        for ext in extensions {
            self.extension_map.insert(ext, idx);
        }
    }

    /// Get the importer for a file based on its extension.
    ///
    /// Falls back to the default importer if no specific one is registered.
    pub fn get_for_file(&self, path: &Path) -> &dyn Importer {
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if let Some(&idx) = self.extension_map.get(&ext.to_lowercase()) {
                return self.importers[idx].as_ref();
            }
        }
        self.importers[self.fallback_idx].as_ref()
    }

    pub fn get_by_id(&self, id: &str) -> Option<&dyn Importer> {
        self.importers
            .iter()
            .find(|importer| importer.id() == id)
            .map(|importer| importer.as_ref())
    }

    pub fn has_importer_for_file(&self, path: &Path) -> bool {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        self.extension_map.contains_key(&ext.to_lowercase())
            || self.importers[self.fallback_idx]
                .extensions()
                .contains(&ext)
    }

    /// Return all registered importers (including the fallback).
    pub fn all_importers(&self) -> &[Box<dyn Importer>] {
        &self.importers
    }

    pub fn descriptors(&self) -> Vec<ImporterDescriptor> {
        self.importers
            .iter()
            .enumerate()
            .map(|(idx, importer)| ImporterDescriptor {
                id: importer.id().to_string(),
                extensions: importer
                    .extensions()
                    .iter()
                    .map(|extension| (*extension).to_string())
                    .collect(),
                is_fallback: idx == self.fallback_idx,
            })
            .collect()
    }

    /// Create a registry pre-populated with all built-in importers, using the
    /// default `desktop` profile to seed importers that consume per-platform
    /// settings.
    pub fn with_defaults() -> Self {
        Self::with_profile(PlatformProfile::default())
    }

    /// Create a registry tuned for a specific platform profile. Importers
    /// that consume per-platform overrides (currently only `ImageImporter`)
    /// are seeded with the profile's texture-format and size-cap values.
    pub fn with_profile(profile: PlatformProfile) -> Self {
        Self::with_profile_and_filter(profile, |_| true)
    }

    pub fn with_profile_and_packages(
        profile: PlatformProfile,
        packages: &ResolvedEnginePackages,
    ) -> Self {
        Self::with_profile_and_filter(profile, |package| packages.contains(package))
    }

    fn with_profile_and_filter(
        profile: PlatformProfile,
        package_enabled: impl Fn(&str) -> bool,
    ) -> Self {
        let mut registry = Self::new(crate::copy_importer::CopyImporter);
        #[cfg(feature = "acacia-render")]
        let texture_format = if matches!(profile.texture_format, TextureFormatOverride::Original) {
            crate::compression::format_for_profile(&profile.name)
        } else {
            profile.texture_format
        };
        #[cfg(not(feature = "acacia-render"))]
        let _ = &profile;
        #[cfg(not(any(
            feature = "acacia-render",
            feature = "acacia-render2d",
            feature = "acacia-render3d",
            feature = "acacia-audio",
            feature = "acacia-video",
            feature = "acacia-terrain",
            feature = "acacia-ui",
            feature = "acacia-animation"
        )))]
        let _ = &package_enabled;
        #[cfg(feature = "acacia-render")]
        if package_enabled("acacia-render") {
            registry.register(crate::image_importer::ImageImporter {
                max_texture_size: profile.max_texture_size,
                texture_format,
                ..crate::image_importer::ImageImporter::default()
            });
            registry.register(crate::shader_importer::ShaderImporter);
        }
        #[cfg(feature = "acacia-render3d")]
        if package_enabled("acacia-render3d") {
            registry.register(crate::gltf_importer::GltfImporter);
            registry.register(crate::mesh_importer::MeshImporter);
        }
        #[cfg(all(feature = "acacia-render3d", feature = "acacia-animation"))]
        if package_enabled("acacia-render3d") && package_enabled("acacia-animation") {
            registry.register(crate::fbx_importer::FbxImporter);
        }
        #[cfg(feature = "acacia-audio")]
        if package_enabled("acacia-audio") {
            registry.register(crate::audio_importer::AudioImporter);
        }
        #[cfg(feature = "acacia-video")]
        if package_enabled("acacia-video") {
            registry.register(crate::video_importer::VideoImporter);
        }
        #[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
        if package_enabled("acacia-animation") || package_enabled("acacia-render2d") {
            registry.register(crate::acaciadata_importer::AcaciaDataImporter);
        }
        #[cfg(feature = "acacia-render2d")]
        if package_enabled("acacia-render2d") {
            registry.register(crate::sprite_atlas_importer::SpriteAtlasImporter);
            registry.register(crate::sprite_sheet_importer::SpriteSheetImporter);
            registry.register(crate::aseprite_importer::AsepriteImporter);
            registry.register(crate::tileset_importer::TilesetImporter);
            registry.register(crate::tiled_map_importer::TiledMapImporter);
            registry.register(crate::tile_data_importer::TileDataImporter);
        }
        #[cfg(feature = "acacia-terrain")]
        if package_enabled("acacia-terrain") {
            registry.register(crate::terrain_data_importer::TerrainDataImporter);
        }
        #[cfg(feature = "acacia-ui")]
        if package_enabled("acacia-ui") {
            registry.register(crate::ui_document_importer::UIDocumentImporter);
        }
        registry.register(crate::node_importer::NodeImporter);
        registry
    }

    /// Build an `ImportPipeline` from this registry, transferring all
    /// importers into the pipeline. Uses the default `desktop` profile.
    pub fn into_pipeline(
        self,
        asset_dir: impl Into<std::path::PathBuf>,
        cache_dir: impl Into<std::path::PathBuf>,
    ) -> crate::pipeline::ImportPipeline {
        self.into_pipeline_with_profile(asset_dir, cache_dir, PlatformProfile::default())
    }

    /// Build an `ImportPipeline` targeted at a specific platform profile.
    pub fn into_pipeline_with_profile(
        self,
        asset_dir: impl Into<std::path::PathBuf>,
        cache_dir: impl Into<std::path::PathBuf>,
        profile: PlatformProfile,
    ) -> crate::pipeline::ImportPipeline {
        let mut pipeline =
            crate::pipeline::ImportPipeline::with_profile(asset_dir, cache_dir, profile);
        for importer in self.importers {
            pipeline.register_importer_boxed(importer);
        }
        pipeline
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copy_importer::CopyImporter;
    use crate::gltf_importer::GltfImporter;
    use crate::image_importer::ImageImporter;
    use std::path::PathBuf;

    #[test]
    fn fallback_returned_for_unknown_extension() {
        let registry = ImporterRegistry::new(CopyImporter);
        let importer = registry.get_for_file(Path::new("archive.zip"));
        assert!(importer.extensions().contains(&"txt"));
    }

    #[test]
    fn registered_importer_returned_for_known_extension() {
        let mut registry = ImporterRegistry::new(CopyImporter);
        registry.register(GltfImporter);
        let importer = registry.get_for_file(Path::new("model.glb"));
        assert!(importer.extensions().contains(&"glb"));
        assert!(importer.extensions().contains(&"gltf"));
        assert_eq!(registry.get_by_id("gltf").map(Importer::id), Some("gltf"));
    }

    #[test]
    fn case_insensitive_extension_lookup() {
        let mut registry = ImporterRegistry::new(CopyImporter);
        registry.register(ImageImporter::default());
        let importer = registry.get_for_file(Path::new("photo.PNG"));
        assert!(importer.extensions().contains(&"png"));
    }

    #[test]
    fn with_defaults_has_all_importers() {
        let registry = ImporterRegistry::with_defaults();

        let glb = registry.get_for_file(Path::new("a.glb"));
        assert!(glb.extensions().contains(&"glb"));

        let fbx = registry.get_for_file(Path::new("character.fbx"));
        assert!(fbx.extensions().contains(&"fbx"));

        let png = registry.get_for_file(Path::new("b.png"));
        assert!(png.extensions().contains(&"png"));

        let hdr = registry.get_for_file(Path::new("sky.hdr"));
        assert!(hdr.extensions().contains(&"hdr"));

        let txt = registry.get_for_file(Path::new("c.txt"));
        assert!(txt.extensions().contains(&"txt"));

        let wgsl = registry.get_for_file(Path::new("d.wgsl"));
        assert!(wgsl.extensions().contains(&"wgsl"));

        let wav = registry.get_for_file(Path::new("e.wav"));
        assert!(wav.extensions().contains(&"wav"));

        let ogg = registry.get_for_file(Path::new("f.ogg"));
        assert!(ogg.extensions().contains(&"ogg"));

        let tileset_import = registry.get_for_file(Path::new("terrain.tilesetimport"));
        assert!(tileset_import.extensions().contains(&"tilesetimport"));

        let tmx = registry.get_for_file(Path::new("level.tmx"));
        assert!(tmx.extensions().contains(&"tmx"));
        assert_eq!(
            tmx.version(),
            crate::TILED_MAP_IMPORTER_VERSION,
            "tmx should map to TiledMapImporter"
        );

        let terrain = registry.get_for_file(Path::new("world.terrain"));
        assert!(terrain.extensions().contains(&"terrain"));
        assert_eq!(
            terrain.version(),
            crate::TERRAIN_DATA_IMPORTER_VERSION,
            "terrain should map to TerrainDataImporter"
        );

        let tmj = registry.get_for_file(Path::new("level.tmj"));
        assert!(tmj.extensions().contains(&"tmj"));
        assert_eq!(
            tmj.version(),
            crate::TILED_MAP_IMPORTER_VERSION,
            "tmj should map to TiledMapImporter"
        );

        let html = registry.get_for_file(Path::new("ui/hud.html"));
        assert!(html.extensions().contains(&"html"));
        assert_eq!(
            html.version(),
            crate::UI_DOCUMENT_IMPORTER_VERSION,
            "html should map to UIDocumentImporter"
        );

        let ids = registry
            .descriptors()
            .into_iter()
            .map(|descriptor| descriptor.id)
            .collect::<Vec<_>>();
        assert!(ids.contains(&"copy".to_string()));
        assert!(ids.contains(&"image".to_string()));
        assert!(ids.contains(&"shader".to_string()));
    }

    #[test]
    fn registry_with_packages_only_registers_enabled_package_importers() {
        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-ui"]).unwrap();
        let registry =
            ImporterRegistry::with_profile_and_packages(PlatformProfile::default(), &packages);

        assert!(registry.has_importer_for_file(Path::new("ui/hud.html")));
        assert!(registry.has_importer_for_file(Path::new("copy.txt")));
        assert!(!registry.has_importer_for_file(Path::new("data.acaciadata")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));
        assert!(!registry.has_importer_for_file(Path::new("model.fbx")));
        assert!(!registry.has_importer_for_file(Path::new("sound.wav")));
        assert!(!registry.has_importer_for_file(Path::new("world.terrain")));

        let ids = registry
            .descriptors()
            .into_iter()
            .map(|descriptor| descriptor.id)
            .collect::<Vec<_>>();
        assert!(!ids.contains(&"tiled-map".to_string()));
        assert!(!ids.contains(&"fbx".to_string()));
        assert!(!ids.contains(&"audio".to_string()));
        assert!(!ids.contains(&"acaciadata".to_string()));
        assert!(!ids.contains(&"terrain-data".to_string()));
    }

    #[test]
    fn registry_with_animation_package_registers_acaciadata_importer() {
        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-animation"]).unwrap();
        let registry =
            ImporterRegistry::with_profile_and_packages(PlatformProfile::default(), &packages);

        assert!(registry.has_importer_for_file(Path::new("data.acaciadata")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));

        let ids = registry
            .descriptors()
            .into_iter()
            .map(|descriptor| descriptor.id)
            .collect::<Vec<_>>();
        assert!(ids.contains(&"acaciadata".to_string()));
    }

    #[test]
    fn registry_with_terrain_package_registers_terrain_importer() {
        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-terrain"]).unwrap();
        let registry =
            ImporterRegistry::with_profile_and_packages(PlatformProfile::default(), &packages);
        assert!(registry.has_importer_for_file(Path::new("world.terrain")));
        assert!(!registry.has_importer_for_file(Path::new("model.fbx")));
        assert!(registry.has_importer_for_file(Path::new("model.glb")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));
    }

    #[test]
    fn into_pipeline_creates_working_pipeline() {
        let id = acacia_core::AssetId::new();
        let asset_dir = std::env::temp_dir().join(format!("acacia-reg-test-a-{}", id));
        let cache_dir = std::env::temp_dir().join(format!("acacia-reg-test-c-{}", id));
        std::fs::create_dir_all(&asset_dir).expect("create asset dir");
        std::fs::create_dir_all(&cache_dir).expect("create cache dir");

        let source = asset_dir.join("data.txt");
        std::fs::write(&source, b"some text data").expect("write source");

        let registry = ImporterRegistry::with_defaults();
        let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
        let result = pipeline.import_file(&source);
        assert!(result.is_ok(), "pipeline from registry should import txt");

        std::fs::remove_dir_all(&asset_dir).ok();
        std::fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn file_with_no_extension_uses_fallback() {
        let registry = ImporterRegistry::with_defaults();
        let importer = registry.get_for_file(&PathBuf::from("Makefile"));
        assert!(importer.extensions().contains(&"txt"));
    }
}

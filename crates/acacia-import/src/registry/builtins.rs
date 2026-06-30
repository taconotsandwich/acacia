use acacia_asset::PlatformProfile;
#[cfg(feature = "acacia-render")]
use acacia_asset::TextureFormatOverride;
use acacia_engine_packages::ResolvedEnginePackages;

use super::ImporterRegistry;

impl ImporterRegistry {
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
}

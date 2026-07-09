use acacia_asset::PlatformProfile;
#[cfg(feature = "acacia-render")]
use acacia_asset::TextureFormatOverride;

use crate::registry::ImporterRegistry;

#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
const PACKAGE_ANIMATION: &str = "acacia-animation";
#[cfg(feature = "acacia-audio")]
const PACKAGE_AUDIO: &str = "acacia-audio";
#[cfg(feature = "acacia-render")]
const PACKAGE_RENDER: &str = "acacia-render";
#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
const PACKAGE_RENDER2D: &str = "acacia-render2d";
#[cfg(feature = "acacia-render3d")]
const PACKAGE_RENDER3D: &str = "acacia-render3d";
#[cfg(feature = "acacia-terrain")]
const PACKAGE_TERRAIN: &str = "acacia-terrain";
#[cfg(feature = "acacia-ui")]
const PACKAGE_UI: &str = "acacia-ui";
#[cfg(feature = "acacia-video")]
const PACKAGE_VIDEO: &str = "acacia-video";

pub(super) fn register_enabled_importers(
    registry: &mut ImporterRegistry,
    profile: &PlatformProfile,
    package_enabled: impl Fn(&str) -> bool,
) {
    #[cfg(feature = "acacia-render")]
    register_render_importers(registry, profile, &package_enabled);
    #[cfg(feature = "acacia-render3d")]
    register_render3d_importers(registry, &package_enabled);
    #[cfg(all(feature = "acacia-render3d", feature = "acacia-animation"))]
    register_model_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-audio")]
    register_audio_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-video")]
    register_video_importers(registry, &package_enabled);
    #[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
    register_acaciadata_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-render2d")]
    register_render2d_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-terrain")]
    register_terrain_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-ui")]
    register_ui_importers(registry, &package_enabled);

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
    {
        let _ = registry;
        let _ = profile;
        let _ = &package_enabled;
    }
}

#[cfg(feature = "acacia-render")]
fn register_render_importers(
    registry: &mut ImporterRegistry,
    profile: &PlatformProfile,
    package_enabled: impl Fn(&str) -> bool,
) {
    if !package_enabled(PACKAGE_RENDER) {
        return;
    }
    let texture_format = if matches!(profile.texture_format, TextureFormatOverride::Original) {
        crate::compression::format_for_profile(&profile.name)
    } else {
        profile.texture_format
    };
    registry.register(crate::image_importer::ImageImporter {
        max_texture_size: profile.max_texture_size,
        texture_format,
        ..crate::image_importer::ImageImporter::default()
    });
    registry.register(crate::shader_importer::ShaderImporter);
}

#[cfg(feature = "acacia-render3d")]
fn register_render3d_importers(
    registry: &mut ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if !package_enabled(PACKAGE_RENDER3D) {
        return;
    }
    registry.register(crate::mesh_importer::MeshImporter);
}

// Model importers (glTF, FBX) share the model-import emitter, which produces
// skeleton and animation subassets. They are gated on both the 3D-render and
// animation packages so those subassets always have runtime representations.
#[cfg(all(feature = "acacia-render3d", feature = "acacia-animation"))]
fn register_model_importers(
    registry: &mut ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_RENDER3D) && package_enabled(PACKAGE_ANIMATION) {
        registry.register(crate::gltf_importer::GltfImporter);
        registry.register(crate::fbx_importer::FbxImporter);
    }
}

#[cfg(feature = "acacia-audio")]
fn register_audio_importers(
    registry: &mut ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_AUDIO) {
        registry.register(crate::audio_importer::AudioImporter);
    }
}

#[cfg(feature = "acacia-video")]
fn register_video_importers(
    registry: &mut ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_VIDEO) {
        registry.register(crate::video_importer::VideoImporter);
    }
}

#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
fn register_acaciadata_importers(
    registry: &mut ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_ANIMATION) || package_enabled(PACKAGE_RENDER2D) {
        registry.register(crate::acaciadata_importer::AcaciaDataImporter);
    }
}

#[cfg(feature = "acacia-render2d")]
fn register_render2d_importers(
    registry: &mut ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if !package_enabled(PACKAGE_RENDER2D) {
        return;
    }
    registry.register(crate::sprite_atlas_importer::SpriteAtlasImporter);
    registry.register(crate::sprite_sheet_importer::SpriteSheetImporter);
    registry.register(crate::aseprite_importer::AsepriteImporter);
    registry.register(crate::tileset_importer::TilesetImporter);
    registry.register(crate::tiled_map_importer::TiledMapImporter);
    registry.register(crate::tile_data_importer::TileDataImporter);
}

#[cfg(feature = "acacia-terrain")]
fn register_terrain_importers(
    registry: &mut ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_TERRAIN) {
        registry.register(crate::terrain_data_importer::TerrainDataImporter);
    }
}

#[cfg(feature = "acacia-ui")]
fn register_ui_importers(registry: &mut ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_UI) {
        registry.register(crate::ui_document_importer::UIDocumentImporter);
    }
}

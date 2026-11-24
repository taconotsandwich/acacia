#[cfg(feature = "acacia-graph")]
use acacia_graph::GraphCompilerRegistry;
#[cfg(all(
    feature = "acacia-graph",
    any(
        feature = "acacia-animation3d",
        feature = "acacia-audio",
        feature = "acacia-behavior",
        feature = "acacia-rendering",
        feature = "import-worker-fixtures"
    )
))]
use std::sync::Arc;

use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::TypedDataImporters;

#[cfg(any(
    feature = "acacia-animation3d",
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx"
))]
const PACKAGE_ANIMATION: &str = "acacia-animation3d";
#[cfg(feature = "acacia-animation2d")]
const PACKAGE_ANIMATION2D: &str = "acacia-animation2d";
#[cfg(feature = "acacia-audio")]
const PACKAGE_AUDIO: &str = "acacia-audio";
#[cfg(all(feature = "acacia-graph", feature = "acacia-behavior"))]
const PACKAGE_BEHAVIOR: &str = "acacia-behavior";
#[cfg(feature = "acacia-rendering")]
const PACKAGE_RENDER: &str = "acacia-rendering";
#[cfg(feature = "acacia-graph")]
const PACKAGE_GRAPH: &str = "acacia-graph";
#[cfg(feature = "acacia-rendering2d")]
const PACKAGE_RENDER2D: &str = "acacia-rendering2d";
#[cfg(feature = "acacia-tilemap")]
const PACKAGE_TILEMAP: &str = "acacia-tilemap";
#[cfg(feature = "acacia-rendering3d")]
const PACKAGE_RENDER3D: &str = "acacia-rendering3d";
#[cfg(feature = "acacia-import-gltf")]
const PACKAGE_IMPORT_GLTF: &str = "acacia-import-gltf";
#[cfg(feature = "acacia-import-fbx")]
const PACKAGE_IMPORT_FBX: &str = "acacia-import-fbx";
#[cfg(feature = "acacia-import-obj")]
const PACKAGE_IMPORT_OBJ: &str = "acacia-import-obj";
#[cfg(feature = "acacia-import-aseprite")]
const PACKAGE_IMPORT_ASEPRITE: &str = "acacia-import-aseprite";
#[cfg(feature = "acacia-terrain3d")]
const PACKAGE_TERRAIN: &str = "acacia-terrain3d";
#[cfg(feature = "acacia-tilemap3d")]
const PACKAGE_TILEMAP3D: &str = "acacia-tilemap3d";
#[cfg(feature = "acacia-ui")]
const PACKAGE_UI: &str = "acacia-ui";
#[cfg(feature = "acacia-video")]
const PACKAGE_VIDEO: &str = "acacia-video";

pub(super) fn register_enabled_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    crate::acaciadata_importer::register_unconditional_typed_data(registry);
    #[cfg(feature = "acacia-animation2d")]
    if package_enabled(PACKAGE_ANIMATION2D) {
        crate::acaciadata_importer::register_animation2d_typed_data(registry);
    }
    #[cfg(feature = "acacia-animation3d")]
    if package_enabled(PACKAGE_ANIMATION) {
        crate::acaciadata_importer::register_animation3d_typed_data(registry);
    }
    #[cfg(feature = "acacia-audio")]
    if package_enabled(PACKAGE_AUDIO) {
        crate::acaciadata_importer::register_audio_typed_data(registry);
    }
    #[cfg(feature = "acacia-rendering3d")]
    if package_enabled(PACKAGE_RENDER3D) {
        crate::acaciadata_importer::register_rendering3d_typed_data(registry);
    }
    #[cfg(feature = "acacia-tilemap3d")]
    if package_enabled(PACKAGE_TILEMAP3D) {
        crate::acaciadata_importer::register_tilemap3d_typed_data(registry);
    }
    #[cfg(feature = "acacia-rendering")]
    register_render_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-rendering3d")]
    register_render3d_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-import-gltf")]
    register_gltf_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-import-fbx")]
    register_fbx_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-import-obj")]
    register_obj_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-import-aseprite")]
    register_aseprite_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-audio")]
    register_audio_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-video")]
    register_video_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-rendering2d")]
    register_render2d_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-tilemap")]
    register_tilemap_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-terrain3d")]
    register_terrain_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-ui")]
    register_ui_importers(registry, &package_enabled);

    #[cfg(not(any(
        feature = "acacia-rendering",
        feature = "acacia-rendering2d",
        feature = "acacia-tilemap",
        feature = "acacia-rendering3d",
        feature = "acacia-import-gltf",
        feature = "acacia-import-fbx",
        feature = "acacia-import-obj",
        feature = "acacia-import-aseprite",
        feature = "acacia-audio",
        feature = "acacia-video",
        feature = "acacia-terrain3d",
        feature = "acacia-tilemap3d",
        feature = "acacia-ui",
        feature = "acacia-animation3d"
    )))]
    {
        let _ = registry;
        let _ = &package_enabled;
    }
}

#[cfg(feature = "acacia-rendering")]
fn register_render_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if !package_enabled(PACKAGE_RENDER) {
        return;
    }
    let image_importer = crate::image_importer::ImageImporter::default();
    #[cfg(feature = "acacia-terrain3d")]
    let image_importer = image_importer
        .with_terrain_importer(crate::terrain_data_importer::TerrainSourceImageImporter);
    registry.register_builtin(image_importer);
    registry.register_builtin(crate::shader_importer::ShaderImporter);
}

#[cfg(feature = "acacia-rendering3d")]
fn register_render3d_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if !package_enabled(PACKAGE_RENDER3D) {
        return;
    }
    registry.register_builtin(crate::mesh_importer::MeshImporter);
}

#[cfg(feature = "acacia-import-gltf")]
fn register_gltf_importer(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_IMPORT_GLTF) {
        registry.register_builtin(crate::gltf_importer::GltfImporter::new(package_enabled(
            PACKAGE_ANIMATION,
        )));
    }
}

#[cfg(feature = "acacia-import-fbx")]
fn register_fbx_importer(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_IMPORT_FBX) {
        registry.register_builtin(crate::fbx_importer::FbxImporter::new(package_enabled(
            PACKAGE_ANIMATION,
        )));
    }
}

#[cfg(feature = "acacia-import-obj")]
fn register_obj_importer(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_IMPORT_OBJ) {
        registry.register_builtin(crate::obj_importer::ObjImporter);
    }
}

#[cfg(feature = "acacia-import-aseprite")]
fn register_aseprite_importer(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_IMPORT_ASEPRITE) {
        registry.register_builtin(acacia_aseprite::AsepriteImporter);
    }
}

#[cfg(feature = "acacia-audio")]
fn register_audio_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_AUDIO) {
        registry.register_builtin(crate::audio_importer::AudioImporter);
    }
}

#[cfg(feature = "acacia-video")]
fn register_video_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_VIDEO) {
        acacia_video_import::register(registry);
    }
}

pub(super) fn acaciadata_importer(
    typed: TypedDataImporters,
    package_enabled: impl Fn(&str) -> bool,
) -> crate::acaciadata_importer::AcaciaDataImporter {
    let importer = crate::acaciadata_importer::AcaciaDataImporter::new(typed);
    #[cfg(feature = "acacia-graph")]
    if package_enabled(PACKAGE_GRAPH) {
        return importer.with_graph_compilers(built_in_graph_compilers(package_enabled));
    }
    #[cfg(not(feature = "acacia-graph"))]
    let _ = package_enabled;
    importer
}

#[cfg(feature = "acacia-graph")]
fn built_in_graph_compilers(package_enabled: impl Fn(&str) -> bool) -> GraphCompilerRegistry {
    let mut graph_compilers = GraphCompilerRegistry::new();
    #[cfg(feature = "import-worker-fixtures")]
    graph_compilers
        .register(Arc::new(crate::worker::test_importers::EditorGraphCompiler))
        .expect("the editor fixture Graph compiler domain is unique and valid");
    #[cfg(feature = "import-worker-fixtures")]
    graph_compilers
        .register(Arc::new(
            crate::worker::test_importers::AuthoredGraphCompiler,
        ))
        .expect("the authored fixture Graph compiler domain is unique and valid");
    #[cfg(feature = "acacia-rendering")]
    if package_enabled(PACKAGE_GRAPH) && package_enabled(PACKAGE_RENDER) {
        graph_compilers
            .register(Arc::new(acacia_shader::ShaderGraphCompiler::new()))
            .expect("the built-in Shader Graph compiler domain is unique and valid");
    }
    #[cfg(feature = "acacia-animation3d")]
    if package_enabled(PACKAGE_GRAPH) && package_enabled(PACKAGE_ANIMATION) {
        graph_compilers
            .register(Arc::new(
                acacia_animation3d::graph::authoring::AnimationGraphCompiler::new(),
            ))
            .expect("the built-in Animation Graph compiler domain is unique and valid");
    }
    #[cfg(feature = "acacia-audio")]
    if package_enabled(PACKAGE_GRAPH) && package_enabled(PACKAGE_AUDIO) {
        graph_compilers
            .register(Arc::new(
                acacia_audio_source_graph::authoring::AudioGraphCompiler::new(),
            ))
            .expect("the built-in Audio Graph compiler domain is unique and valid");
    }
    #[cfg(feature = "acacia-behavior")]
    if package_enabled(PACKAGE_GRAPH) && package_enabled(PACKAGE_BEHAVIOR) {
        graph_compilers
            .register(Arc::new(
                acacia_behavior::authoring::BehaviorGraphCompiler::new(),
            ))
            .expect("the built-in Behavior Graph compiler domain is unique and valid");
    }
    graph_compilers
}

#[cfg(feature = "acacia-rendering2d")]
fn register_render2d_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if !package_enabled(PACKAGE_RENDER2D) {
        return;
    }
    registry.register_builtin(crate::sprite_atlas_importer::SpriteAtlasImporter);
    registry.register_builtin(crate::sprite_sheet_importer::SpriteSheetImporter);
}

#[cfg(feature = "acacia-tilemap")]
fn register_tilemap_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if !package_enabled(PACKAGE_TILEMAP) {
        return;
    }
    acacia_tilemap_import::register(registry);
}

#[cfg(feature = "acacia-terrain3d")]
fn register_terrain_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_TERRAIN) {
        registry.register_builtin(crate::terrain_data_importer::TerrainTileImporter);
    }
}

#[cfg(feature = "acacia-ui")]
fn register_ui_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    if package_enabled(PACKAGE_UI) {
        registry.register_builtin(crate::ui_document_importer::UIDocumentImporter);
        registry.register_builtin(crate::vector_image_importer::VectorImageImporter);
    }
}

#[cfg(all(test, feature = "acacia-graph", feature = "acacia-animation3d"))]
#[path = "../../tests/worker/builtins/packages/mod.rs"]
mod tests;

#[cfg(all(test, feature = "acacia-video"))]
#[path = "../../tests/worker/builtins/packages/video.rs"]
mod video_tests;

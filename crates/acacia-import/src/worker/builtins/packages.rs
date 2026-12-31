#[cfg(any(test, feature = "import-worker"))]
use acacia_import_core::ImporterRegistry;
#[cfg(any(test, feature = "import-worker"))]
use acacia_import_core::copy_importer::CopyImporterExtensions;
use acacia_import_core::worker_request_hooks::WorkerRequestHooks;

#[cfg(any(
    all(
        any(test, feature = "import-worker"),
        any(
            feature = "acacia-animation3d",
            feature = "acacia-import-gltf",
            feature = "acacia-import-fbx"
        )
    ),
    all(feature = "acacia-graph", feature = "acacia-animation3d")
))]
const PACKAGE_ANIMATION: &str = "acacia-animation3d";
#[cfg(all(
    any(test, feature = "import-worker", feature = "acacia-graph"),
    feature = "acacia-animation2d"
))]
const PACKAGE_ANIMATION2D: &str = "acacia-animation2d";
#[cfg(all(
    any(test, feature = "import-worker", feature = "acacia-graph"),
    feature = "acacia-audio"
))]
const PACKAGE_AUDIO: &str = "acacia-audio";
#[cfg(all(feature = "acacia-graph", feature = "acacia-behavior"))]
const PACKAGE_BEHAVIOR: &str = "acacia-behavior";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-rendering"))]
const PACKAGE_RENDER: &str = "acacia-rendering";
#[cfg(feature = "acacia-graph")]
const PACKAGE_GRAPH: &str = "acacia-graph";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-rendering2d"))]
const PACKAGE_RENDER2D: &str = "acacia-rendering2d";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-tilemap"))]
const PACKAGE_TILEMAP: &str = "acacia-tilemap";
#[cfg(all(
    any(test, feature = "import-worker", feature = "acacia-graph"),
    feature = "acacia-rendering3d"
))]
const PACKAGE_RENDER3D: &str = "acacia-rendering3d";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-gltf"))]
const PACKAGE_IMPORT_GLTF: &str = "acacia-import-gltf";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-fbx"))]
const PACKAGE_IMPORT_FBX: &str = "acacia-import-fbx";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-obj"))]
const PACKAGE_IMPORT_OBJ: &str = "acacia-import-obj";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-spine"))]
const PACKAGE_IMPORT_SPINE: &str = "acacia-import-spine";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-terrain3d"))]
const PACKAGE_TERRAIN: &str = "acacia-terrain3d";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-tilemap3d"))]
const PACKAGE_TILEMAP3D: &str = "acacia-tilemap3d";
#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-ui"))]
const PACKAGE_UI: &str = "acacia-ui";
#[cfg(all(
    any(test, feature = "import-worker"),
    feature = "acacia-ui",
    feature = "acacia-rendering"
))]
const PACKAGE_PARTICLES_2D: &str = "acacia-particles2d";
#[cfg(all(
    any(test, feature = "import-worker"),
    feature = "acacia-ui",
    feature = "acacia-rendering"
))]
const PACKAGE_PARTICLES_3D: &str = "acacia-particles3d";
#[cfg(feature = "acacia-video")]
const PACKAGE_VIDEO: &str = "acacia-video";

#[cfg(any(test, feature = "import-worker"))]
pub(super) fn register_enabled_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    crate::acaciadata_importer::register_unconditional_typed_data(registry);
    #[cfg(feature = "acacia-graph")]
    register_graph_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-animation2d")]
    if package_enabled(PACKAGE_ANIMATION2D) {
        acacia_animation2d_import::register(registry);
    }
    #[cfg(feature = "acacia-animation3d")]
    if package_enabled(PACKAGE_ANIMATION) {
        acacia_animation3d_import::register(registry);
    }
    #[cfg(feature = "acacia-rendering3d")]
    if package_enabled(PACKAGE_RENDER3D) {
        acacia_rendering3d_import::register(registry);
    }
    #[cfg(feature = "acacia-tilemap3d")]
    if package_enabled(PACKAGE_TILEMAP3D) {
        acacia_tilemap3d_import::register(registry);
    }
    #[cfg(feature = "acacia-rendering")]
    register_render_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-import-gltf")]
    register_gltf_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-import-fbx")]
    register_fbx_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-import-obj")]
    register_obj_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-import-spine")]
    register_spine_importer(registry, &package_enabled);
    #[cfg(feature = "acacia-audio")]
    if package_enabled(PACKAGE_AUDIO) {
        acacia_audio_import::register(registry);
    }
    #[cfg(feature = "acacia-video")]
    register_video_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-rendering2d")]
    if package_enabled(PACKAGE_RENDER2D) {
        acacia_rendering2d_import::register(registry);
    }
    #[cfg(feature = "acacia-tilemap")]
    register_tilemap_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-terrain3d")]
    register_terrain_importers(registry, &package_enabled);
    #[cfg(feature = "acacia-ui")]
    register_ui_importers(registry, &package_enabled);
    #[cfg(all(feature = "acacia-ui", feature = "acacia-rendering"))]
    if package_enabled(PACKAGE_UI) && (package_enabled(PACKAGE_PARTICLES_2D) || package_enabled(PACKAGE_PARTICLES_3D)) {
        acacia_rendering_import::register_ui_authoring();
    }

    #[cfg(not(any(
        feature = "acacia-graph",
        feature = "acacia-rendering",
        feature = "acacia-rendering2d",
        feature = "acacia-tilemap",
        feature = "acacia-rendering3d",
        feature = "acacia-import-gltf",
        feature = "acacia-import-fbx",
        feature = "acacia-import-obj",
        feature = "acacia-import-spine",
        feature = "acacia-audio",
        feature = "acacia-video",
        feature = "acacia-terrain3d",
        feature = "acacia-tilemap3d",
        feature = "acacia-ui",
        feature = "acacia-animation2d",
        feature = "acacia-animation3d"
    )))]
    {
        let _ = registry;
        let _ = &package_enabled;
    }
}

pub(super) fn register_worker_request_hooks(hooks: &mut WorkerRequestHooks, package_enabled: impl Fn(&str) -> bool) {
    #[cfg(feature = "acacia-video")]
    if package_enabled(PACKAGE_VIDEO) {
        acacia_video_import::register_worker_request_hooks(hooks);
    }
    #[cfg(not(feature = "acacia-video"))]
    {
        let _ = hooks;
        let _ = &package_enabled;
    }
}

#[cfg(any(test, feature = "import-worker"))]
pub(super) fn register_copy_importer_extensions(
    extensions: &mut CopyImporterExtensions,
    package_enabled: impl Fn(&str) -> bool,
) {
    #[cfg(feature = "acacia-rendering")]
    if package_enabled(PACKAGE_RENDER) {
        acacia_rendering_import::register_copy_importer_extensions(extensions);
    }
    #[cfg(feature = "acacia-ui")]
    if package_enabled(PACKAGE_UI) {
        acacia_ui_import::register_copy_importer_extensions(extensions);
    }
    #[cfg(not(any(feature = "acacia-rendering", feature = "acacia-ui")))]
    {
        let _ = extensions;
        let _ = &package_enabled;
    }
}

/// The graph domain keys backed by a compiled and enabled `GraphCompiler`,
/// queried from `acacia-graph-import`'s registry without a second domain list.
pub fn compiled_graph_domains(package_enabled: impl Fn(&str) -> bool) -> std::collections::BTreeSet<String> {
    #[cfg(feature = "acacia-graph")]
    {
        acacia_graph_import::compiled_domains(graph_compiler_packages(package_enabled))
            .into_iter()
            .map(|domain| domain.to_string())
            .collect()
    }
    #[cfg(not(feature = "acacia-graph"))]
    {
        let _ = &package_enabled;
        std::collections::BTreeSet::new()
    }
}

#[cfg(feature = "acacia-graph")]
fn graph_compiler_packages(package_enabled: impl Fn(&str) -> bool) -> acacia_graph_import::GraphCompilerPackages {
    if !package_enabled(PACKAGE_GRAPH) {
        return acacia_graph_import::GraphCompilerPackages::default();
    }
    acacia_graph_import::GraphCompilerPackages {
        animation2d: {
            #[cfg(feature = "acacia-animation2d")]
            {
                package_enabled(PACKAGE_ANIMATION2D)
            }
            #[cfg(not(feature = "acacia-animation2d"))]
            {
                false
            }
        },
        animation3d: {
            #[cfg(feature = "acacia-animation3d")]
            {
                package_enabled(PACKAGE_ANIMATION)
            }
            #[cfg(not(feature = "acacia-animation3d"))]
            {
                false
            }
        },
        audio: {
            #[cfg(feature = "acacia-audio")]
            {
                package_enabled(PACKAGE_AUDIO)
            }
            #[cfg(not(feature = "acacia-audio"))]
            {
                false
            }
        },
        behavior: {
            #[cfg(feature = "acacia-behavior")]
            {
                package_enabled(PACKAGE_BEHAVIOR)
            }
            #[cfg(not(feature = "acacia-behavior"))]
            {
                false
            }
        },
        rendering3d: {
            #[cfg(feature = "acacia-rendering3d")]
            {
                package_enabled(PACKAGE_RENDER3D)
            }
            #[cfg(not(feature = "acacia-rendering3d"))]
            {
                false
            }
        },
    }
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-graph"))]
fn register_graph_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    acacia_graph_import::register(registry, graph_compiler_packages(package_enabled));
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-rendering"))]
fn register_render_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if !package_enabled(PACKAGE_RENDER) {
        return;
    }
    #[cfg(feature = "acacia-terrain3d")]
    if package_enabled(PACKAGE_TERRAIN) {
        acacia_rendering_import::register_with_terrain(registry, acacia_terrain3d_import::terrain_image_importer());
    } else {
        acacia_rendering_import::register(registry);
    }
    #[cfg(not(feature = "acacia-terrain3d"))]
    acacia_rendering_import::register(registry);
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-gltf"))]
fn register_gltf_importer(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_IMPORT_GLTF) {
        acacia_gltf::register(registry, package_enabled(PACKAGE_ANIMATION));
    }
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-fbx"))]
fn register_fbx_importer(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_IMPORT_FBX) {
        acacia_fbx::register(registry, package_enabled(PACKAGE_ANIMATION));
    }
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-obj"))]
fn register_obj_importer(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_IMPORT_OBJ) {
        acacia_obj::register(registry);
    }
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-import-spine"))]
fn register_spine_importer(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_IMPORT_SPINE) {
        acacia_import_spine::register(registry);
    }
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-video"))]
fn register_video_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_VIDEO) {
        acacia_video_import::register(registry);
    }
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-tilemap"))]
fn register_tilemap_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if !package_enabled(PACKAGE_TILEMAP) {
        return;
    }
    acacia_tilemap2d_import::register(registry);
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-terrain3d"))]
fn register_terrain_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_TERRAIN) {
        acacia_terrain3d_import::register(registry);
    }
}

#[cfg(all(any(test, feature = "import-worker"), feature = "acacia-ui"))]
fn register_ui_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_UI) {
        acacia_ui_import::register(registry);
    }
}

#[cfg(all(test, feature = "acacia-video"))]
#[path = "../../tests/worker/builtins/packages/video.rs"]
mod video_tests;

#[cfg(all(test, feature = "acacia-graph", feature = "acacia-rendering3d"))]
#[path = "../../tests/worker/builtins/packages/graph.rs"]
mod graph_tests;

#[cfg(all(test, feature = "acacia-animation2d", feature = "acacia-import-spine"))]
#[path = "../../tests/worker/builtins/packages/spine.rs"]
mod spine_tests;

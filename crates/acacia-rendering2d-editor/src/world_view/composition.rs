//! How the World View composes a 2D project's layer as its player does: the
//! `Camera2D` layer before or after the tone map, and the 2D cameras a
//! 2D-only player draws directly.

use std::path::Path;

use acacia_app::App;
use acacia_ecs::{Resource, World};
use acacia_editor_host::world_view::extensions::{WorldViewExtension, WorldViewExtensionProvider};
use acacia_project::manifest::ProjectManifest;
use acacia_render::{
    AcaciaImmediateOverlayFeature, AcaciaRenderer, AcaciaSelectionOutlineFeature, CameraRenderers, CameraSourceKind,
    KindCameras,
};
use acacia_render2d::{AcaciaSpritesFeature, SPRITES_FEATURE_ID};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProjectComposition {
    Direct,
    ToneMapped,
    Overlay,
}

fn project_composition(root: &Path) -> ProjectComposition {
    let Ok(packages) = ProjectManifest::load(root).and_then(|manifest| manifest.resolve_engine_packages()) else {
        return ProjectComposition::Overlay;
    };
    if !packages.contains("acacia-rendering2d") || packages.contains("acacia-rendering3d") {
        ProjectComposition::Overlay
    } else if !packages.contains("acacia-post") {
        ProjectComposition::Direct
    } else if !packages.contains("acacia-lighting2d") {
        ProjectComposition::ToneMapped
    } else {
        ProjectComposition::Overlay
    }
}

fn has_3d_scene(pipeline: &AcaciaRenderer) -> bool {
    pipeline.has_feature("acacia::opaque") || pipeline.has_feature("acacia::gbuffer")
}

struct DirectCameraJobs(KindCameras);
impl Resource for DirectCameraJobs {}

fn configure_project_composition(app: &mut App, root: &Path) {
    let has_3d = app
        .world
        .get_resource::<AcaciaRenderer>()
        .is_some_and(|pipeline| has_3d_scene(&pipeline));
    if app.world.remove_resource::<DirectCameraJobs>().is_some() {
        app.world
            .resource_mut::<CameraRenderers>()
            .remove_kind_cameras(CameraSourceKind::Camera2D);
    }
    if !has_3d {
        app.world
            .resource_mut::<CameraRenderers>()
            .remove_kind(CameraSourceKind::Camera2D);
    }
    if project_composition(root) != ProjectComposition::Direct {
        return;
    }
    let features = app.world.resource::<AcaciaRenderer>().feature_info();
    app.add_plugin(acacia_render2d::InterleavedCamera2DPlugin);
    let mut renderers = app.world.resource_mut::<CameraRenderers>();
    let jobs = if has_3d {
        renderers.remove_kind_cameras(CameraSourceKind::Camera2D)
    } else {
        None
    };
    let pipeline = renderers.kind_renderer_mut(CameraSourceKind::Camera2D).unwrap();
    pipeline.add_feature(Box::new(AcaciaSelectionOutlineFeature));
    pipeline.add_feature(Box::new(AcaciaImmediateOverlayFeature));
    for feature in features {
        pipeline.set_feature_enabled(feature.id, feature.enabled);
    }
    if let Some(jobs) = jobs {
        app.world.insert_resource(DirectCameraJobs(jobs));
    }
}

/// Draw a 2D-only project through its 2D cameras directly, as its player
/// does, while `enabled`; whether the project draws that way.
pub(super) fn select_project_composition(world: &mut World, enabled: bool) -> bool {
    let Some(jobs) = world.get_resource::<DirectCameraJobs>().map(|jobs| jobs.0) else {
        return false;
    };
    let mut renderers = world.resource_mut::<CameraRenderers>();
    if enabled {
        renderers.register_kind_cameras(CameraSourceKind::Camera2D, jobs);
        true
    } else {
        renderers.remove_kind_cameras(CameraSourceKind::Camera2D);
        false
    }
}

/// Draw the `Camera2D` layer into `target`: `hdr` just before the tone map, or
/// `ldr` just after it.
fn place_camera2d_layer(pipeline: &mut AcaciaRenderer, target: &'static str) {
    if !pipeline.has_feature("acacia::tonemap") {
        return;
    }
    let Some(enabled) = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == SPRITES_FEATURE_ID)
        .map(|feature| feature.enabled)
    else {
        return;
    };
    let has_3d = has_3d_scene(pipeline);
    pipeline.remove_feature(SPRITES_FEATURE_ID);
    let sprites = if has_3d {
        AcaciaSpritesFeature::camera_2d_layer(target)
    } else {
        AcaciaSpritesFeature::with_target(target)
    };
    pipeline.add_feature_enabled(Box::new(sprites), enabled);
}

/// Whether the `Camera2D` layer draws into the `hdr` the tone map reads.
pub(super) fn camera2d_layer_tone_mapped(world: &World) -> bool {
    let Some(pipeline) = world.get_resource::<AcaciaRenderer>() else {
        return false;
    };
    matches!(
        (
            pipeline.feature_index(SPRITES_FEATURE_ID),
            pipeline.feature_index("acacia::tonemap"),
        ),
        (Some(layer), Some(tonemap)) if layer < tonemap
    )
}

/// A 2D-only player hosting the shared post effects draws its 2D layer into
/// the `hdr` its tone map reads, unless it lights its sprites, as the
/// runtime composes it with `RenderPlugin2D`. Any other player, and a project
/// without a readable manifest, draws the layer over the tone-mapped image.
fn player_tone_maps_2d_layer(project_root: &Path) -> bool {
    project_composition(project_root) == ProjectComposition::ToneMapped
}

/// Composes the 2D layer as the player of the opened project does.
struct Composition;

impl WorldViewExtension for Composition {
    fn set_project_root(&self, app: &mut App, root: &Path) {
        let target = if player_tone_maps_2d_layer(root) { "hdr" } else { "ldr" };
        if let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
            let post_assembly_kind = if has_3d_scene(&pipeline) {
                CameraSourceKind::Camera3D
            } else {
                CameraSourceKind::Camera2D
            };
            place_camera2d_layer(&mut pipeline, target);
            if let Some(mut renderers) = app.world.get_resource_mut::<CameraRenderers>() {
                renderers.record_kind_post_assembly(post_assembly_kind, "camera2d_layer", move |pipeline| {
                    place_camera2d_layer(pipeline, target);
                });
            }
            configure_project_composition(app, root);
        }
    }
}

const COMPOSITION: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering2d",
    order: 60,
    create: || Box::new(Composition),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(COMPOSITION);
}

use std::path::Path;

use acacia_app::App;
use acacia_ecs::{Resource, World};
use acacia_project::manifest::ProjectManifest;
use acacia_render::config::{
    is_2d_renderer_config, merge_pipeline_config_into, PipelineConfig,
    RenderFeatureConstructorRegistry,
};
use acacia_render::{
    CameraRenderers, CameraSourceKind, ImmediateOverlayFeature, InterleavedCameraJobs,
    RenderPipeline,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ProjectComposition {
    Direct,
    ToneMapped,
    Overlay,
}

pub(super) fn project_composition(root: &Path) -> ProjectComposition {
    let Ok(packages) =
        ProjectManifest::load(root).and_then(|manifest| manifest.resolve_engine_packages())
    else {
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

struct DirectCameraJobs(InterleavedCameraJobs);
impl Resource for DirectCameraJobs {}

pub(super) fn configure_project_composition(app: &mut App, root: &Path) {
    if app.world.remove_resource::<DirectCameraJobs>().is_some() {
        app.world.remove_resource::<InterleavedCameraJobs>();
    }
    if project_composition(root) != ProjectComposition::Direct {
        return;
    }
    let features = app.world.resource::<RenderPipeline>().feature_info();
    app.add_plugin(acacia_render2d::InterleavedCamera2DPlugin);
    let jobs = app
        .world
        .remove_resource::<InterleavedCameraJobs>()
        .unwrap();
    let pipeline = app
        .world
        .resource_mut::<CameraRenderers>()
        .kind_pipeline_mut(CameraSourceKind::Camera2D)
        .unwrap();
    pipeline.add_feature(Box::new(ImmediateOverlayFeature));
    for feature in features {
        pipeline.set_feature_enabled(feature.id, feature.enabled);
    }
    app.world.insert_resource(DirectCameraJobs(jobs));
}

pub(crate) fn select_project_composition(app: &mut App, enabled: bool) -> bool {
    let Some(jobs) = app
        .world
        .get_resource::<DirectCameraJobs>()
        .map(|jobs| jobs.0)
    else {
        return false;
    };
    if enabled {
        app.world.insert_resource(jobs);
        true
    } else {
        app.world.remove_resource::<InterleavedCameraJobs>();
        false
    }
}

pub(crate) fn prepare_scene_renderer(
    world: &World,
    config: &PipelineConfig,
) -> Result<Option<RenderPipeline>, String> {
    if !is_2d_renderer_config(config) || world.get_resource::<DirectCameraJobs>().is_none() {
        return Ok(None);
    }
    let mut pipeline = world
        .resource::<CameraRenderers>()
        .kind_pipeline(CameraSourceKind::Camera2D)
        .unwrap()
        .clone();
    let registry = world.resource::<RenderFeatureConstructorRegistry>();
    merge_pipeline_config_into(config, &mut pipeline, |id, settings, context| {
        registry.construct(id, settings, context)
    })?;
    Ok(Some(pipeline))
}

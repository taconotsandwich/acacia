use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::skybox_load::{SkyboxLoadState, load_skybox_cubemap};

/// PBR rendering plugin. Registers PBR-specific resources and systems.
///
/// PbrPlugin relies on shared infrastructure from UnlitPlugin (material store,
/// GPU mesh store, visibility, draw lists, camera uniforms, tonemap, composite)
/// and light buffer upload from LitPlugin. It adds the GBuffer and deferred
/// lighting features which are already registered by UnlitPlugin's build method.
pub struct PbrPlugin;

impl Plugin for PbrPlugin {
    fn build(&self, app: &mut App) {
        // PBR pipeline resources (PbrPipelineRes, DeferredLightingPipelineRes)
        // and render features (AcaciaGBufferFeature, AcaciaDeferredLightingFeature) are
        // initialized in UnlitPlugin::try_init_gpu and registered in
        // UnlitPlugin::build.

        // Skybox cubemap: load the six face images of the cubemap sky the
        // scene authors (AuthoredSkyCubemap, written by the environment
        // before the frame), assemble the cube texture, and populate the
        // Skybox resource. The environment captures the sky the scene is
        // lit by, this one included, into the image-based lighting.
        app.add_resource(crate::reflections::ReflectionState::default());
        app.schedule
            .add_exclusive_system(Phase::PreRender, crate::reflections::prepare);
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "PrepareBakedIndirect",
            crate::baked_indirect::prepare,
        );
        if let Some(pipeline) = app.world.get_resource_mut::<acacia_render::AcaciaRenderPipeline>() {
            let index = pipeline.feature_index("acacia::light_clusters").unwrap_or(0);
            pipeline.insert_feature(index, Box::new(crate::AcaciaReflectionProbesFeature));
        }
        app.add_resource(SkyboxLoadState::default());
        app.schedule.add_exclusive_system(Phase::PreRender, load_skybox_cubemap);
    }
}

#[cfg(test)]
#[path = "tests/pbr_plugin/mod.rs"]
mod tests;

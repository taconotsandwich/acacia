use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::ibl_build::{build_ibl_from_skybox, IblBuildState};
use crate::skybox_load::{load_skybox_cubemap, SkyboxLoadState};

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
        // and render features (GBufferFeature, DeferredLightingFeature) are
        // initialized in UnlitPlugin::try_init_gpu and registered in
        // UnlitPlugin::build.

        // Skybox cubemap: load the six face images named by the skybox
        // feature asset's settings (SkyboxCubemapConfig, inserted when the
        // render pipeline config is applied), assemble the cube texture,
        // and populate the Skybox resource. Registered before the IBL
        // build so a freshly loaded cubemap is convolved the same frame.
        app.add_resource(SkyboxLoadState::default());
        app.schedule
            .add_exclusive_system(Phase::PreRender, load_skybox_cubemap);

        // Image-based lighting: build the BRDF LUT, prefiltered specular
        // cube, and diffuse irradiance cube from the active skybox so the
        // deferred lighting pass can take its HAS_IBL path. The build is
        // change-detected against the skybox handle (see IblBuildState),
        // so the expensive GPU convolutions run only when the skybox first
        // appears or is reloaded, not every frame.
        app.add_resource(IblBuildState::default());
        app.schedule
            .add_exclusive_system(Phase::PreRender, build_ibl_from_skybox);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbr_plugin_builds() {
        let mut app = App::new();
        app.add_plugin(PbrPlugin);
    }
}

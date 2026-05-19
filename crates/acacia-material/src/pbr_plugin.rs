use acacia_app::{App, Plugin};

/// PBR rendering plugin. Registers PBR-specific resources and systems.
///
/// PbrPlugin relies on shared infrastructure from UnlitPlugin (material store,
/// GPU mesh store, visibility, draw lists, camera uniforms, tonemap, composite)
/// and light buffer upload from LitPlugin. It adds the GBuffer and deferred
/// lighting features which are already registered by UnlitPlugin's build method.
pub struct PbrPlugin;

impl Plugin for PbrPlugin {
    fn build(&self, _app: &mut App) {
        // PBR pipeline resources (PbrPipelineRes, DeferredLightingPipelineRes)
        // and render features (GBufferFeature, DeferredLightingFeature) are
        // currently initialized in UnlitPlugin::try_init_gpu and registered in
        // UnlitPlugin::build. PbrPlugin exists as the designated plugin for
        // PBR-specific registration as the system grows.
        //
        // Future PBR-specific systems (e.g. emissive bloom threshold, normal map
        // tangent generation) will be registered here.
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

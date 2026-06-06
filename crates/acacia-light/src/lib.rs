//! Directional, point, and spot lights. CSM shadows. Environment lighting.
//!
//! Light types are defined in `acacia-render` and re-exported here as the
//! lighting-focused public Rust entrypoint.

pub mod bake;
pub mod ibl_brdf_lut;
pub mod ibl_irradiance;
pub mod ibl_prefilter;

pub use bake::{bake_light_probes, BakeDirectionalLight, BakePointLight, ProbeSample};

use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;

pub use acacia_render::light::{DirectionalLight, PointLight, ShadowCaster, SpotLight};
pub use acacia_render::{
    register_directional_light_descriptor, register_point_light_descriptor,
    register_spot_light_descriptor,
};
pub use ibl_brdf_lut::{IblBrdfLut, BRDF_LUT_SIZE};
pub use ibl_irradiance::{IblDiffuseIrradiance, IRRADIANCE_FACE_SIZE};
pub use ibl_prefilter::{IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};

/// Registers light components and their node serialization descriptors.
///
/// `RenderGraphPlugin` already performs this as part of the full render stack.
/// Use this plugin only when a headless/tooling world wants light authoring
/// components without installing the render graph.
pub struct LightPlugin;

impl Plugin for LightPlugin {
    fn build(&self, app: &mut App) {
        app.world
            .register_component::<DirectionalLight>("DirectionalLight3D");
        app.world.register_component::<PointLight>("PointLight3D");
        app.world.register_component::<SpotLight>("SpotLight3D");
        app.world.register_component::<ShadowCaster>("ShadowCaster");

        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_directional_light_descriptor(registry);
            register_point_light_descriptor(registry);
            register_spot_light_descriptor(registry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_app::App;
    use acacia_node::{NodeComponentRegistry, NodePlugin};

    #[test]
    fn light_plugin_registers_components_and_node_descriptors() {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(LightPlugin);

        assert!(app
            .world
            .component_registry()
            .iter()
            .any(|info| info.name == "DirectionalLight3D"));
        let registry = app.world.resource::<NodeComponentRegistry>();
        assert!(registry.get_by_name("DirectionalLight3D").is_some());
        assert!(registry.get_by_name("PointLight3D").is_some());
        assert!(registry.get_by_name("SpotLight3D").is_some());
    }
}

//! The 3D lighting domain: directional, point, and spot lights, the CSM and
//! local shadow-map data they drive, image-based environment lighting, and the
//! GPU-free light-probe bake.
//!
//! Mirror of `acacia-light2d` for the 3D subsystem: the components and their
//! node descriptors live here, and the renderer (`acacia-render3d`, materials,
//! post) consumes them.

pub mod bake;
pub mod components;
pub mod ibl_brdf_lut;
pub mod ibl_irradiance;
pub mod ibl_prefilter;
pub mod node_descriptors;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod shadow;
pub mod units;

pub use bake::{bake_light_probes, BakeDirectionalLight, BakePointLight, ProbeSample};
pub use components::{DirectionalLight3D, PointLight3D, ShadowCaster3D, SpotLight3D};
pub use ibl_brdf_lut::{IblBrdfLut, BRDF_LUT_SIZE};
pub use ibl_irradiance::{IblDiffuseIrradiance, IRRADIANCE_FACE_SIZE};
pub use ibl_prefilter::{IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
pub use node_descriptors::{
    register_directional_light_descriptor, register_point_light_descriptor,
    register_spot_light_descriptor,
};
pub use shadow::{
    compute_cascade_splits, compute_cascade_view_proj, CascadeData, ShadowAtlas, ShadowBuffer,
    ShadowConfig, ShadowState, MAX_CASCADES,
};
pub use units::{luminous_intensity, luminous_power};

use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;

/// Registers 3D light components and their node serialization descriptors.
///
/// `RenderPlugin3D` installs this plugin as part of the full render stack. Add
/// it directly when a headless/tooling world wants light authoring components
/// without the render graph.
pub struct LightPlugin3D;

impl Plugin for LightPlugin3D {
    fn build(&self, app: &mut App) {
        app.world
            .register_component::<DirectionalLight3D>("DirectionalLight3D");
        app.world.register_component::<PointLight3D>("PointLight3D");
        app.world.register_component::<SpotLight3D>("SpotLight3D");
        app.world
            .register_component::<ShadowCaster3D>("ShadowCaster3D");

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
    fn light3d_plugin_registers_components_and_node_descriptors() {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(LightPlugin3D);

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

//! The 3D lighting domain: directional, point, and spot lights, the CSM and
//! local shadow-map data they drive, image-based environment lighting, and
//! probe volumes with their baked probes.
//!
//! Mirror of `acacia-light2d` for the 3D subsystem: the components and their
//! node descriptors live here, and the renderer (`acacia-render3d`, materials,
//! post) consumes them.

#![forbid(unsafe_code)]

mod area;
mod bake_profile;
mod cloud_shadow;
pub mod components;
#[cfg(any(feature = "authoring", test))]
mod data_source;
pub mod engine;
mod environment_lighting;
mod error;
pub mod ibl_filter;
pub mod ibl_prefilter;
mod ies_encoding;
pub mod lighting_lookup;
mod lightmap_atlas;
mod lightmap_data;
pub mod node_descriptors;
mod probe_atlas;
mod probe_volume;
mod probe_volume_data;
mod reflection;
mod reflection_data;
mod scene_light_buffer;
mod serde_texture_ref;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod shadow;
mod shadows;
pub mod units;

pub use area::{AREA_LIGHT_CUTOFF_LUX, DiscLight, RectLight};
pub use bake_profile::LightingBakeProfile;
pub use cloud_shadow::{CLOUD_SHADOW_COOKIE_SLOT, CloudShadowSun, CloudShadowView, GpuCloudShadow};
pub use components::{AtmosphereLight, DirectionalLight3D, LightBakeMode, PointLight3D, SpotLight3D};
#[cfg(any(feature = "authoring", test))]
pub use data_source::LightingDataSourceError;
pub use environment_lighting::{AtmosphereTransmittance, ENVIRONMENT_SH_COEFFICIENTS, EnvironmentLighting};
pub use error::Light3DError;
pub use ibl_filter::{IblFilter, IblFilterTargets};
pub use ibl_prefilter::{IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
pub use lighting_lookup::{BRDF_LUT_SIZE, LightingLookup};
pub use lightmap_atlas::{GpuLightmap, LightmapAtlasLayout};
pub use lightmap_data::{LIGHTMAP_COEFFICIENT_LAYERS, LightmapData, MAX_LIGHTMAP_SIZE};
pub use node_descriptors::{
    register_directional_light_descriptor, register_point_light_descriptor, register_spot_light_descriptor,
};
pub use probe_atlas::{
    GpuProbeVolume, GpuProbeVolumeTable, MAX_PROBE_VOLUMES, ProbeVolumeAtlas, ProbeVolumeAtlasEntry,
    ProbeVolumeAtlasError, ProbeVolumeAtlasGpu,
};
pub use probe_volume::{ProbeVolume, ProbeVolumeMode, register_probe_volume_descriptor};
pub use probe_volume_data::{PROBE_VOLUME_TEXELS_PER_PROBE, ProbeVolumeData, ProbeVolumeSample};
pub use reflection::{
    ReflectionProbe, ReflectionProbeInfluence, ReflectionProbeMode, ReflectionProbeRequests, ReflectionProbeUpdate,
};
pub use reflection_data::ReflectionProbeData;
pub use scene_light_buffer::SceneLightBuffer;
pub use shadow::{
    CascadeData, LightShadowSlots, MAX_CASCADES, ShadowAtlas, ShadowBias, ShadowBuffer, ShadowConfig, ShadowFilter,
    ShadowState, compute_cascade_splits, compute_cascade_view_proj,
};
pub use shadows::{Shadows, ShadowsError};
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
        app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        app.world.register_component::<PointLight3D>("PointLight3D");
        app.world.register_component::<SpotLight3D>("SpotLight3D");
        app.world.register_component::<RectLight>("RectLight");
        app.world.register_component::<DiscLight>("DiscLight");
        app.world.register_component::<ReflectionProbe>("ReflectionProbe");
        app.world.register_component::<ProbeVolume>("ProbeVolume");
        if app.world.get_resource::<ReflectionProbeRequests>().is_none() {
            app.add_resource(ReflectionProbeRequests::default());
        }
        if app.world.get_resource::<acacia_loader::AssetServer>().is_none() {
            app.add_resource(acacia_loader::AssetServer::new());
        }
        app.world
            .resource_mut::<acacia_loader::AssetServer>()
            .register_loader(reflection_data::ReflectionProbeDataLoader);
        app.world
            .resource_mut::<acacia_loader::AssetServer>()
            .register_loader(probe_volume_data::ProbeVolumeDataLoader);
        app.world
            .resource_mut::<acacia_loader::AssetServer>()
            .register_loader(lightmap_data::LightmapDataLoader);
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_directional_light_descriptor(&mut registry);
            register_point_light_descriptor(&mut registry);
            register_spot_light_descriptor(&mut registry);
            node_descriptors::register_rect_light_descriptor(&mut registry);
            node_descriptors::register_disc_light_descriptor(&mut registry);
            reflection::register_descriptor(&mut registry);
            register_probe_volume_descriptor(&mut registry);
        }
    }
}

pub mod script;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

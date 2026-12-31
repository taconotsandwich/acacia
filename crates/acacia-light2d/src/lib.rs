//! Optional 2D lighting for Acacia games.
//!
//! The lighting pipeline provides component descriptors, per-frame GPU light
//! upload, sprite normal-map rendering, viewport-culling for point lights, and
//! fullscreen shading with distance attenuation and falloff. `ShadowCaster`
//! polygons feed a compute-generated 1D shadow map for each shadowed light.
//!
//! Components:
//! - [`PointLight2D`] — point emitter with radius and falloff.
//! - [`SpotLight2D`] — cone emitter aimed along local `+X` (`WorldTransform2D::right()`).
//! - [`DirectionalLight2D`] — infinite parallel light.
//! - [`AmbientLight`] — constant background light (per-entity component).
//! - [`ShadowCaster`] — closed polygon occluder in local space.
//! - [`LightActive2D`] — marker resource signalling to the sprite renderer that
//!   the light2d pass is installed so it can enable normal-map MRT.
//! - [`LightViewport2D`] — per-frame camera viewport data written by the sprite
//!   layer; used for point-light CPU culling and GPU world-pos reconstruction.
//!
//! Games that want 2D lighting must add [`LightPlugin2D`] explicitly.

#![forbid(unsafe_code)]

mod components;
mod cookies;
pub mod engine;
mod error;
pub mod frame_prep;
pub mod light_buffer;
pub mod node_descriptors;
pub mod render_feature;
mod shader_package;
#[cfg(any(feature = "shader-authoring", test))]
pub mod shader_registry;
pub mod shadow;
pub mod shadow_pass;
mod viewport;

pub use components::{AmbientLight, DirectionalLight2D, PointLight2D, ShadowCaster, SpotLight2D};
pub use cookies::LightCookies2D;
pub use error::Light2DError;
pub use light_buffer::{GpuLight2D, LightBuffer2D, MAX_LIGHTS_2D};
pub use node_descriptors::{
    register_ambient_light_descriptor, register_directional_light_2d_descriptor, register_point_light_2d_descriptor,
    register_shadow_caster_descriptor, register_spot_light_2d_descriptor,
};
pub use render_feature::AcaciaLightRenderFeature2D;
pub use shadow::{GeneratedShadowOccluders2D, ShadowLightKind, ShadowPreparedFrame};
pub use shadow_pass::{AcaciaShadowRenderFeature2D, SHADOW_MAP_2D_NAME, ShadowMap2D};
pub use viewport::{LightActive2D, LightViewport2D};

use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;
use acacia_render::{AcaciaRenderer, CameraRenderers, CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT, PipelineSlot};

const LIGHT2D_FEATURE_ID: &str = "acacia::light2d";

/// Registers 2D light components, node serialization descriptors, the GPU
/// light buffer, the per-frame prepare system, and the render feature.
///
/// Inserts every resource this crate owns: [`LightActive2D`], so downstream
/// systems such as the sprite render feature can detect that the lighting pass
/// is active; [`LightViewport2D`], which the sprite layer writes each frame;
/// [`ShadowPreparedFrame`]; and [`LightCookies2D`].
///
/// Mirror of `acacia_light3d::LightPlugin3D` for the 2D subsystem.
pub struct LightPlugin2D;

impl Plugin for LightPlugin2D {
    fn build(&self, app: &mut App) {
        // Component registration.
        app.world.register_component::<PointLight2D>("PointLight2D");
        app.world.register_component::<SpotLight2D>("SpotLight2D");
        app.world.register_component::<DirectionalLight2D>("DirectionalLight2D");
        app.world.register_component::<AmbientLight>("AmbientLight");
        app.world.register_component::<ShadowCaster>("ShadowCaster");

        // Node-file descriptor registration (no-op when NodeComponentRegistry absent).
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_point_light_2d_descriptor(&mut registry);
            register_spot_light_2d_descriptor(&mut registry);
            register_directional_light_2d_descriptor(&mut registry);
            register_ambient_light_descriptor(&mut registry);
            register_shadow_caster_descriptor(&mut registry);
        }

        // Marker resource so the sprite render feature can detect lighting is active.
        if app.world.get_resource::<LightActive2D>().is_none() {
            app.add_resource(LightActive2D);
        }

        // Per-frame camera viewport read by `prepare_lights_2d` and the light
        // pass. `acacia-render2d`'s output preparation writes it per output —
        // it needs `Camera2D`, which this crate cannot depend on — while this
        // plugin owns the resource and seeds its default.
        if app.world.get_resource::<LightViewport2D>().is_none() {
            app.add_resource(LightViewport2D::default());
        }

        // CPU-side shadow-prep result and runtime generated occluder registry.
        if app.world.get_resource::<ShadowPreparedFrame>().is_none() {
            app.add_resource(ShadowPreparedFrame::default());
        }
        if app.world.get_resource::<GeneratedShadowOccluders2D>().is_none() {
            app.add_resource(GeneratedShadowOccluders2D::new());
        }
        if app.world.get_resource::<LightCookies2D>().is_none() {
            app.add_resource(LightCookies2D::new());
        }

        // Shadow geometry and cookies are shared by every output. Each 2D view
        // then uploads its visible lights with the prepared shadow slot
        // indices and cookie rects.
        shadow::register_shadow_prep_system(app);
        app.schedule.add_exclusive_system_to_set(
            acacia_ecs::Phase::PreRender,
            "PrepareLightCookies2D",
            cookies::prepare_light_cookies_2d,
        );

        // GPU resources (`LightBuffer2D`, `ShadowMap2D`). Created only when a
        // live `GpuDevice` is present; skipped in headless tests. Pattern from
        // `UnlitPlugin::try_init_gpu` at
        // `crates/acacia-material/src/plugin.rs:117-201`.
        try_init_gpu(app);

        // The sprite feature builds the shadow map when this output draws
        // lit sprites, before the light pass consumes it.
        if let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
            add_light_2d_render_features(&mut pipeline);
        }
        if app.world.get_resource::<CameraRenderers>().is_none() {
            app.add_resource(CameraRenderers::default());
        }
        let mut renderers = app.world.resource_mut::<CameraRenderers>();
        renderers.register_kind_initializer(CameraSourceKind::Camera2D, add_light_2d_render_features);
        renderers.register_baseline_hook(add_light_2d_render_features);
    }
}

/// Add the light pass to `pipeline` if not already present, lighting into
/// `ldr` when it has a post chain and into the frame otherwise.
pub fn add_light_2d_render_features(pipeline: &mut AcaciaRenderer) {
    if pipeline.has_feature(LIGHT2D_FEATURE_ID) {
        reconcile_light_2d_render_features(pipeline);
        return;
    }
    let output_target = light2d_output_target(pipeline);
    pipeline.add_feature(Box::new(AcaciaLightRenderFeature2D::with_target(output_target)));
}

/// Reconcile `acacia::light2d`'s target against the complete set of features in
/// `pipeline` when assembly builds the baseline, so plugin registration order
/// cannot pin the pass to the wrong target.
pub(crate) fn reconcile_light_2d_render_features(pipeline: &mut AcaciaRenderer) {
    let Some(info) = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == LIGHT2D_FEATURE_ID)
    else {
        return;
    };
    let desired = light2d_output_target(pipeline);
    let desired_slot = PipelineSlot::Color(desired.to_owned());
    if info.produces.contains(&desired_slot) {
        return;
    }
    pipeline.remove_feature(LIGHT2D_FEATURE_ID);
    pipeline.add_feature_enabled(Box::new(AcaciaLightRenderFeature2D::with_target(desired)), info.enabled);
}

fn light2d_output_target(pipeline: &AcaciaRenderer) -> &'static str {
    if pipeline.has_feature("acacia::composite") || pipeline.has_feature("acacia::tonemap") {
        "ldr"
    } else {
        FRAME_TARGET_GRAPH_OUTPUT
    }
}

/// Create GPU pipeline resources for the light2d stack when a `GpuDevice` is
/// available. When no `GpuDevice` is present (headless tests) this is a no-op
/// and the render features warn-and-return at execute time.
///
/// Inserts:
/// - `LightBuffer2D` — the per-frame light storage stream + bind group.
/// - `ShadowMap2D` — the three shadow-pass storage streams (edges, ranges,
///   per-light position+radius rows).
fn try_init_gpu(app: &mut App) {
    let world = &mut app.world;
    let Some(gpu) = world.get_resource::<acacia_gpu::GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };

    if world.get_resource::<LightBuffer2D>().is_none() {
        match LightBuffer2D::new(&gpu) {
            Ok(light_buffer) => world.insert_resource(light_buffer),
            Err(error) => tracing::warn!("light2d: light buffer layout creation failed: {error}"),
        }
    }
    if world.get_resource::<ShadowMap2D>().is_none() {
        world.insert_resource(ShadowMap2D::new());
    }
}

pub mod script;

#[cfg(test)]
#[path = "tests/plugin.rs"]
mod plugin_tests;

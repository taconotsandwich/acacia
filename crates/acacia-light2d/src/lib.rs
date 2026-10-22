//! Optional 2D lighting for Acacia games.
//!
//! The lighting pipeline provides component descriptors, per-frame GPU light
//! upload, sprite normal-map rendering, viewport-culling for point lights, and
//! fullscreen shading with distance attenuation and falloff. `ShadowCaster2D`
//! polygons feed a compute-generated 1D shadow map for each shadowed light.
//!
//! Components:
//! - [`PointLight2D`] — point emitter with radius and falloff.
//! - [`DirectionalLight2D`] — infinite parallel light.
//! - [`AmbientLight2D`] — constant background light (per-entity component).
//! - [`ShadowCaster2D`] — closed polygon occluder in local space.
//! - [`LightActive2D`] — marker resource signalling to the sprite renderer that
//!   the light2d pass is installed so it can enable normal-map MRT.
//! - [`LightViewport2D`] — per-frame camera viewport data written by the sprite
//!   layer; used for point-light CPU culling and GPU world-pos reconstruction.
//!
//! Games that want 2D lighting must add [`LightPlugin2D`] explicitly.

mod components;
pub mod frame_prep;
pub mod light_buffer;
pub mod node_descriptors;
pub mod render_feature;
mod shader_package;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod shadow;
pub mod shadow_pass;

pub use components::{
    AmbientLight2D, DirectionalLight2D, LightActive2D, LightViewport2D, PointLight2D,
    ShadowCaster2D,
};
pub use light_buffer::{GpuLight2D, LightBuffer2D, MAX_LIGHTS_2D};
pub use node_descriptors::{
    register_ambient_light2d_descriptor, register_directional_light2d_descriptor,
    register_point_light2d_descriptor, register_shadow_caster2d_descriptor,
};
pub use render_feature::LightRenderFeature2D;
pub use shadow::ShadowPreparedFrame;
pub use shadow_pass::{ShadowMap2D, ShadowRenderFeature2D, SHADOW_MAP_2D_NAME};

use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;
use acacia_render::{RenderPipeline, FRAME_TARGET_GRAPH_OUTPUT};

/// Registers 2D light components, node serialization descriptors, the GPU
/// light buffer, the per-frame prepare system, and the render feature.
///
/// Inserts every resource this crate owns: [`LightActive2D`], so downstream
/// systems such as the sprite render feature can detect that the lighting pass
/// is active; [`LightViewport2D`], which the sprite layer writes each frame;
/// and [`ShadowPreparedFrame`].
///
/// Mirror of `acacia_light3d::LightPlugin3D` for the 2D subsystem.
pub struct LightPlugin2D;

impl Plugin for LightPlugin2D {
    fn build(&self, app: &mut App) {
        // Component registration.
        app.world.register_component::<PointLight2D>("PointLight2D");
        app.world
            .register_component::<DirectionalLight2D>("DirectionalLight2D");
        app.world
            .register_component::<AmbientLight2D>("AmbientLight2D");
        app.world
            .register_component::<ShadowCaster2D>("ShadowCaster2D");

        // Node-file descriptor registration (no-op when NodeComponentRegistry absent).
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_point_light2d_descriptor(registry);
            register_directional_light2d_descriptor(registry);
            register_ambient_light2d_descriptor(registry);
            register_shadow_caster2d_descriptor(registry);
        }

        // Marker resource so the sprite render feature can detect lighting is active.
        if app.world.get_resource::<LightActive2D>().is_none() {
            app.add_resource(LightActive2D);
        }

        // Per-frame camera viewport read by `prepare_lights_2d` and the light
        // pass. `acacia-render2d`'s `PrepareLight2DViewport` system writes it —
        // that system needs `Camera2D`, which this crate cannot depend on —
        // but the resource is this crate's, so this plugin seeds the default
        // and the writer keeps using `ResMut` without insert-if-absent logic.
        if app.world.get_resource::<LightViewport2D>().is_none() {
            app.add_resource(LightViewport2D::default());
        }

        // CPU-side shadow-prep result.
        if app.world.get_resource::<ShadowPreparedFrame>().is_none() {
            app.add_resource(ShadowPreparedFrame::default());
        }

        // Per-frame systems. Shadow prep runs first so `prepare_lights_2d`
        // can encode each light's slot index into `GpuLight2D.spot_angles[1]`.
        shadow::register_shadow_prep_system(app);
        frame_prep::register_frame_prep_system(app);

        // GPU resources (`LightBuffer2D`, `ShadowMap2D`). Created only when a
        // live `GpuDevice` + `BufferStore` + `BindGroupStore` are present;
        // skipped in headless tests. Pattern from `UnlitPlugin::try_init_gpu`
        // at `crates/acacia-material/src/plugin.rs:117-201`.
        try_init_gpu(app);

        // Render feature registration (no-op when RenderPipeline is absent, e.g.
        // headless builds). Mirrors RenderPlugin2D at
        // `crates/acacia-render2d/src/render_plugin.rs:24-31`. The shadow pass
        // must register before the light pass so the graph topology orders
        // shadow2d -> light2d when light2d reads `shadow_map_2d`.
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            add_light2d_render_features(pipeline);
        }
    }
}

/// Append the shadow and light passes to `pipeline`, lighting into `ldr` when
/// it has a post chain and into the frame otherwise.
pub fn add_light2d_render_features(pipeline: &mut RenderPipeline) {
    let output_target = light2d_output_target(pipeline);
    pipeline.add_feature(Box::new(ShadowRenderFeature2D));
    pipeline.add_feature(Box::new(LightRenderFeature2D::with_target(output_target)));
}

fn light2d_output_target(pipeline: &RenderPipeline) -> &'static str {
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
/// - `LightBuffer2D` — the per-frame light storage buffer + bind group.
/// - `ShadowMap2D` — the three shadow-pass storage buffers (edges, ranges,
///   per-light position+radius rows).
fn try_init_gpu(app: &mut App) {
    use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice};

    let world = &mut app.world;

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
    {
        return;
    }

    // Remove temporarily to avoid borrow conflicts during construction.
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();

    if world.get_resource::<LightBuffer2D>().is_none() {
        let light_buffer = LightBuffer2D::new(&gpu, &mut buffers, &mut bind_groups);
        world.insert_resource(light_buffer);
    }
    if world.get_resource::<ShadowMap2D>().is_none() {
        let shadow_map = ShadowMap2D::new(&gpu, &mut buffers);
        world.insert_resource(shadow_map);
    }

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
}

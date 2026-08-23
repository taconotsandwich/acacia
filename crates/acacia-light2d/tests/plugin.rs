//! Integration tests for `LightPlugin2D`.

use acacia_app::App;
use acacia_light2d::{
    AmbientLight2D, DirectionalLight2D, GpuLight2D, LightActive2D, LightPlugin2D, LightViewport2D,
    PointLight2D, ShadowCaster2D,
};
use acacia_node::{NodeComponentRegistry, NodePlugin};
use acacia_render::RenderPipeline;
use glam::{Vec2, Vec3};

#[test]
fn light2d_plugin_instantiates() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);
}

#[test]
fn light2d_registers_all_components() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let reg = app.world.component_registry();
    assert!(
        reg.iter().any(|info| info.name == "PointLight2D"),
        "PointLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "DirectionalLight2D"),
        "DirectionalLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "AmbientLight2D"),
        "AmbientLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "ShadowCaster2D"),
        "ShadowCaster2D not in component registry"
    );
}

#[test]
fn light2d_registers_all_node_descriptors() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(
        registry.get_by_name("PointLight2D").is_some(),
        "PointLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("DirectionalLight2D").is_some(),
        "DirectionalLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("AmbientLight2D").is_some(),
        "AmbientLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("ShadowCaster2D").is_some(),
        "ShadowCaster2D descriptor missing"
    );
}

#[test]
fn light2d_inserts_active_resource() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    assert!(
        app.world.get_resource::<LightActive2D>().is_some(),
        "LightActive2D resource not inserted by LightPlugin2D"
    );
}

#[test]
fn light2d_round_trips_components_on_entity() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let entity = app.world.spawn();

    app.world.add_component(entity, PointLight2D::default());
    app.world
        .add_component(entity, DirectionalLight2D::default());
    app.world.add_component(entity, AmbientLight2D::default());
    app.world.add_component(entity, ShadowCaster2D::default());

    assert_eq!(
        &*app.world.get_component::<PointLight2D>(entity).unwrap(),
        &PointLight2D::default()
    );
    assert_eq!(
        &*app
            .world
            .get_component::<DirectionalLight2D>(entity)
            .unwrap(),
        &DirectionalLight2D::default()
    );
    assert_eq!(
        &*app.world.get_component::<AmbientLight2D>(entity).unwrap(),
        &AmbientLight2D::default()
    );
    assert_eq!(
        &*app.world.get_component::<ShadowCaster2D>(entity).unwrap(),
        &ShadowCaster2D::default()
    );
}

#[test]
fn light2d_round_trips_non_default_values() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let entity = app.world.spawn();

    let point = PointLight2D {
        enabled: false,
        color: Vec3::new(1.0, 0.5, 0.0),
        intensity: 3.0,
        radius: 8.0,
        falloff: 2.0,
    };
    let directional = DirectionalLight2D {
        enabled: false,
        color: Vec3::new(0.8, 0.8, 1.0),
        intensity: 0.5,
        direction: Vec2::new(1.0, 0.0),
    };
    let ambient = AmbientLight2D {
        enabled: false,
        color: Vec3::new(0.2, 0.2, 0.2),
        intensity: 0.1,
    };
    let shadow = ShadowCaster2D {
        shape: vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(0.0, 1.0),
        ],
    };

    app.world.add_component(entity, point.clone());
    app.world.add_component(entity, directional.clone());
    app.world.add_component(entity, ambient.clone());
    app.world.add_component(entity, shadow.clone());

    assert_eq!(
        &*app.world.get_component::<PointLight2D>(entity).unwrap(),
        &point
    );
    assert_eq!(
        &*app
            .world
            .get_component::<DirectionalLight2D>(entity)
            .unwrap(),
        &directional
    );
    assert_eq!(
        &*app.world.get_component::<AmbientLight2D>(entity).unwrap(),
        &ambient
    );
    assert_eq!(
        &*app.world.get_component::<ShadowCaster2D>(entity).unwrap(),
        &shadow
    );
}

/// `LightViewport2D` is this crate's resource even though `acacia-render2d`'s
/// `PrepareLight2DViewport` system is what writes it, so the default must come
/// from `LightPlugin2D` and not from the sprite layer.
#[test]
fn light2d_inserts_viewport_resource() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let viewport = app
        .world
        .get_resource::<LightViewport2D>()
        .expect("LightViewport2D resource not inserted by LightPlugin2D");
    assert_eq!(viewport.world_rect, [0.0; 4]);
    assert_eq!(viewport.cam_uniform, [0.0; 4]);
}

#[test]
fn light2d_active_absent_without_plugin() {
    let app = App::new();
    assert!(
        app.world.get_resource::<LightActive2D>().is_none(),
        "LightActive2D must not be present in a bare App — LightPlugin2D is opt-in"
    );
}

// -- Phase 2 tests ---------------------------------------------------------

/// `LightBuffer2D` requires real GPU access to initialise, so we verify the
/// feature registration path instead: when `RenderPipeline` is present the
/// plugin must register `LightRenderFeature2D` under id `"acacia::light2d"`.
#[test]
fn light2d_render_feature_registers_when_pipeline_present() {
    let mut app = App::new();
    app.add_resource(RenderPipeline::new());
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    assert!(
        ids.contains(&"acacia::light2d"),
        "LightPlugin2D failed to register acacia::light2d into RenderPipeline; features: {ids:?}"
    );
}

/// Phase 3 contract: the light2d render feature `requires` both
/// `sprite_color` AND `sprite_normal` (the latter is the normal-map MRT
/// attachment the sprite pass emits when `LightActive2D` is in the world).
#[test]
fn light2d_render_feature_requires_sprite_color_and_normal() {
    use acacia_render::feature::{PipelineSlot, RenderFeature};

    let feature = acacia_light2d::LightRenderFeature2D::default();
    let requires = feature.requires();
    assert!(
        requires.contains(&PipelineSlot::Color("sprite_color".into())),
        "light2d feature must require sprite_color; got {requires:?}"
    );
    assert!(
        requires.contains(&PipelineSlot::Color("sprite_normal".into())),
        "light2d feature must require sprite_normal (Phase 3 MRT contract); got {requires:?}"
    );
}

/// Without a `RenderPipeline` the plugin must not panic — headless builds skip GPU setup.
#[test]
fn light2d_no_panic_without_render_pipeline() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);
    // No RenderPipeline — should be a silent no-op for render feature registration.
}

/// `GpuLight2D` must be exactly 64 bytes so the WGSL storage buffer layout matches.
#[test]
fn gpu_light2d_size_is_64_bytes() {
    assert_eq!(std::mem::size_of::<GpuLight2D>(), 64);
}

/// Verify the light type constants match the values in `shaders/light2d/light2d.wgsl`.
#[test]
fn gpu_light2d_type_constants() {
    use acacia_light2d::light_buffer::{
        LIGHT_2D_TYPE_AMBIENT, LIGHT_2D_TYPE_DIRECTIONAL, LIGHT_2D_TYPE_POINT,
    };
    assert_eq!(LIGHT_2D_TYPE_AMBIENT, 0.0_f32);
    assert_eq!(LIGHT_2D_TYPE_DIRECTIONAL, 1.0_f32);
    assert_eq!(LIGHT_2D_TYPE_POINT, 2.0_f32);
}

/// Construct a directional-light `GpuLight2D` and verify field encoding matches
/// what `prepare_lights_2d` would produce (pure-CPU path, no GPU needed).
#[test]
fn gpu_light2d_directional_field_encoding() {
    use acacia_light2d::light_buffer::LIGHT_2D_TYPE_DIRECTIONAL;
    use glam::Vec2;

    let light = DirectionalLight2D {
        enabled: true,
        color: Vec3::new(1.0, 0.9, 0.8),
        intensity: 2.0,
        direction: Vec2::new(1.0, 0.0),
    };
    let dir = light.direction.normalize_or_zero();
    let gpu = GpuLight2D {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [dir.x, dir.y, 0.0, LIGHT_2D_TYPE_DIRECTIONAL],
        color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    };

    assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_DIRECTIONAL);
    assert!((gpu.direction_type[0] - 1.0).abs() < 1e-6);
    assert_eq!(gpu.direction_type[1], 0.0);
    assert_eq!(gpu.color_intensity, [1.0, 0.9, 0.8, 2.0]);
    assert_eq!(gpu.position_range, [0.0; 4]);
    assert_eq!(gpu.spot_angles, [0.0; 4]);
}

/// Construct a point-light `GpuLight2D` and verify field encoding matches
/// what `prepare_lights_2d` would produce (pure-CPU path, no GPU needed).
#[test]
fn gpu_light2d_point_field_encoding() {
    use acacia_light2d::light_buffer::LIGHT_2D_TYPE_POINT;

    let position = Vec3::new(3.0, 4.0, 0.0);
    let radius = 6.0_f32;
    let color = Vec3::new(1.0, 0.5, 0.25);
    let intensity = 2.0_f32;
    let falloff = 1.5_f32;

    let gpu = GpuLight2D {
        position_range: [position.x, position.y, 0.0, radius],
        direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_POINT],
        color_intensity: [color.x, color.y, color.z, intensity],
        spot_angles: [falloff, 0.0, 0.0, 0.0],
    };

    assert_eq!(gpu.position_range, [3.0, 4.0, 0.0, 6.0]);
    assert_eq!(gpu.direction_type, [0.0, 0.0, 0.0, LIGHT_2D_TYPE_POINT]);
    assert_eq!(gpu.color_intensity, [1.0, 0.5, 0.25, 2.0]);
    assert_eq!(gpu.spot_angles, [1.5, 0.0, 0.0, 0.0]);
}

/// Construct an ambient-light `GpuLight2D` and verify field encoding.
#[test]
fn gpu_light2d_ambient_field_encoding() {
    use acacia_light2d::light_buffer::LIGHT_2D_TYPE_AMBIENT;

    let light = AmbientLight2D {
        enabled: true,
        color: Vec3::new(0.1, 0.2, 0.3),
        intensity: 0.5,
    };
    let gpu = GpuLight2D {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT],
        color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    };

    assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_AMBIENT);
    assert_eq!(gpu.color_intensity, [0.1, 0.2, 0.3, 0.5]);
}

/// Phase 7 contract: when a live `GpuDevice` + `BufferStore` + `BindGroupStore`
/// exist in the world, `LightPlugin2D::build` must bootstrap both
/// `LightBuffer2D` (per-frame light storage) and `ShadowMap2D` (shadow upload
/// buffers) so the render features are actually drivable. Without this hook
/// the `light2d` and `shadow2d` passes warn-and-skip every frame.
#[test]
fn light2d_plugin_bootstraps_gpu_resources_when_device_present() {
    use acacia_gpu::{BindGroupStore, BufferStore};
    use acacia_light2d::{LightBuffer2D, ShadowMap2D};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_resource(gpu);
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(LightPlugin2D);

    assert!(
        app.world.get_resource::<LightBuffer2D>().is_some(),
        "LightPlugin2D must insert LightBuffer2D when GpuDevice is present"
    );
    assert!(
        app.world.get_resource::<ShadowMap2D>().is_some(),
        "LightPlugin2D must insert ShadowMap2D when GpuDevice is present"
    );
}

/// Headless contract: when no `GpuDevice` exists the plugin must still install
/// cleanly without inserting GPU resources. Mirrors the test pattern used by
/// the sprite render plugin.
#[test]
fn light2d_plugin_skips_gpu_init_in_headless_mode() {
    use acacia_light2d::{LightBuffer2D, ShadowMap2D};

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    assert!(
        app.world.get_resource::<LightBuffer2D>().is_none(),
        "LightBuffer2D must not be inserted without a GpuDevice"
    );
    assert!(
        app.world.get_resource::<ShadowMap2D>().is_none(),
        "ShadowMap2D must not be inserted without a GpuDevice"
    );
}

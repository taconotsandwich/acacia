//! Integration tests for `LightPlugin2D`.

use acacia_app::App;
use acacia_core::engine::ToScript;
use acacia_core::{Color, Vector2};
use acacia_light2d::{
    AmbientLight, DirectionalLight2D, GpuLight2D, LightActive2D, LightPlugin2D, LightViewport2D, PointLight2D,
    ShadowCaster, SpotLight2D,
};
use acacia_node::{NodeComponentRegistry, NodePlugin};
use acacia_render::AcaciaRenderer;
use glam::Vec2;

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
        reg.iter().any(|info| info.name == "SpotLight2D"),
        "SpotLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "DirectionalLight2D"),
        "DirectionalLight2D not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "AmbientLight"),
        "AmbientLight not in component registry"
    );
    assert!(
        reg.iter().any(|info| info.name == "ShadowCaster"),
        "ShadowCaster not in component registry"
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
        registry.get_by_name("SpotLight2D").is_some(),
        "SpotLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("DirectionalLight2D").is_some(),
        "DirectionalLight2D descriptor missing"
    );
    assert!(
        registry.get_by_name("AmbientLight").is_some(),
        "AmbientLight descriptor missing"
    );
    assert!(
        registry.get_by_name("ShadowCaster").is_some(),
        "ShadowCaster descriptor missing"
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
    app.world.add_component(entity, SpotLight2D::default());
    app.world.add_component(entity, DirectionalLight2D::default());
    app.world.add_component(entity, AmbientLight::default());
    app.world.add_component(entity, ShadowCaster::default());

    assert_eq!(
        &*app.world.get_component::<PointLight2D>(entity).unwrap(),
        &PointLight2D::default()
    );
    assert_eq!(
        &*app.world.get_component::<SpotLight2D>(entity).unwrap(),
        &SpotLight2D::default()
    );
    assert_eq!(
        &*app.world.get_component::<DirectionalLight2D>(entity).unwrap(),
        &DirectionalLight2D::default()
    );
    assert_eq!(
        &*app.world.get_component::<AmbientLight>(entity).unwrap(),
        &AmbientLight::default()
    );
    assert_eq!(
        &*app.world.get_component::<ShadowCaster>(entity).unwrap(),
        &ShadowCaster::default()
    );
}

#[test]
fn light2d_round_trips_non_default_values() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let entity = app.world.spawn();

    let point = PointLight2D::default()
        .with_color(Color::new(1.0, 0.5, 0.0, 1.0))
        .and_then(|light| light.with_intensity(3.0))
        .and_then(|light| light.with_radius(8.0))
        .and_then(|light| light.with_falloff(2.0))
        .map(|light| light.with_falloff_bands(4))
        .and_then(|light| light.with_dither(0.75))
        .map(|light| light.with_casts_shadows(false))
        .and_then(|light| light.with_shadow_strength(0.5))
        .and_then(|light| light.with_shadow_softness(0.25))
        .unwrap();
    let spot = SpotLight2D::default()
        .with_color(Color::new(0.25, 0.75, 1.0, 1.0))
        .and_then(|light| light.with_intensity(2.5))
        .and_then(|light| light.with_radius(9.0))
        .and_then(|light| light.with_falloff(1.5))
        .and_then(|light| light.with_outer_angle(0.8))
        .and_then(|light| light.with_inner_angle(0.3))
        .map(|light| light.with_falloff_bands(3))
        .and_then(|light| light.with_dither(0.5))
        .map(|light| light.with_casts_shadows(false))
        .and_then(|light| light.with_shadow_strength(0.6))
        .and_then(|light| light.with_shadow_softness(0.4))
        .unwrap();
    let directional = DirectionalLight2D::default()
        .with_color(Color::new(0.8, 0.8, 1.0, 1.0))
        .and_then(|light| light.with_intensity(0.5))
        .and_then(|light| light.with_direction(Vector2::new(1.0, 0.0)))
        .unwrap();
    let ambient = AmbientLight::default()
        .with_color(Color::new(0.2, 0.2, 0.2, 1.0))
        .and_then(|light| light.with_intensity(0.1))
        .unwrap();
    let shadow = ShadowCaster::default()
        .with_shape(vec![
            Vector2::new(-1.0, -1.0),
            Vector2::new(1.0, -1.0),
            Vector2::new(0.0, 1.0),
        ])
        .unwrap();

    app.world.add_component(entity, point.clone());
    app.world.add_component(entity, spot.clone());
    app.world.add_component(entity, directional.clone());
    app.world.add_component(entity, ambient.clone());
    app.world.add_component(entity, shadow.clone());

    assert_eq!(&*app.world.get_component::<PointLight2D>(entity).unwrap(), &point);
    assert_eq!(&*app.world.get_component::<SpotLight2D>(entity).unwrap(), &spot);
    assert_eq!(
        &*app.world.get_component::<DirectionalLight2D>(entity).unwrap(),
        &directional
    );
    assert_eq!(&*app.world.get_component::<AmbientLight>(entity).unwrap(), &ambient);
    assert_eq!(&*app.world.get_component::<ShadowCaster>(entity).unwrap(), &shadow);
}

/// `LightViewport2D` is this crate's resource even though `acacia-render2d`'s
/// output preparation is what writes it, so the default must come from
/// `LightPlugin2D` and not from the sprite layer.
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
    assert_eq!(viewport.pixel_grid, [0.0; 4]);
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
/// feature registration path instead: when `AcaciaRenderer` is present the
/// plugin must register `AcaciaLightRenderFeature2D` under id `"acacia::light2d"`.
#[test]
fn light2d_render_feature_registers_when_pipeline_present() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);

    let pipeline = app.world.get_resource::<AcaciaRenderer>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    assert!(
        ids.contains(&"acacia::light2d"),
        "LightPlugin2D failed to register acacia::light2d into AcaciaRenderer; features: {ids:?}"
    );
}

/// Phase 3 contract: the light2d render feature `requires` both
/// `sprite_color` AND `sprite_normal` (the latter is the normal-map MRT
/// attachment the sprite pass emits when `LightActive2D` is in the world).
#[test]
fn light2d_render_feature_requires_sprite_color_and_normal() {
    use acacia_render::engine::NativeRenderFeature;
    use acacia_render::feature::PipelineSlot;

    let feature = acacia_light2d::AcaciaLightRenderFeature2D::default();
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

/// Without a `AcaciaRenderer` the plugin must not panic — headless builds skip GPU setup.
#[test]
fn light2d_no_panic_without_render_pipeline() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);
    // No AcaciaRenderer — should be a silent no-op for render feature registration.
}

/// `GpuLight2D` must be exactly 144 bytes so the WGSL storage buffer layout matches.
#[test]
fn gpu_light2d_size_is_144_bytes() {
    assert_eq!(std::mem::size_of::<GpuLight2D>(), 144);
}

/// Verify the light type constants match the values in `shaders/light2d/light2d.wgsl`.
#[test]
fn gpu_light2d_type_constants() {
    use acacia_light2d::light_buffer::{
        LIGHT_2D_TYPE_AMBIENT, LIGHT_2D_TYPE_DIRECTIONAL, LIGHT_2D_TYPE_POINT, LIGHT_2D_TYPE_SPOT,
    };
    assert_eq!(LIGHT_2D_TYPE_AMBIENT, 0.0_f32);
    assert_eq!(LIGHT_2D_TYPE_DIRECTIONAL, 1.0_f32);
    assert_eq!(LIGHT_2D_TYPE_POINT, 2.0_f32);
    assert_eq!(LIGHT_2D_TYPE_SPOT, 3.0_f32);
}

/// Phase 7 contract: when a live `GpuDevice` exists in the world,
/// `LightPlugin2D::build` must bootstrap both `LightBuffer2D` (per-frame light
/// storage) and `ShadowMap2D` (shadow upload streams) so the render features
/// are actually drivable. Without this hook the `light2d` and `shadow2d`
/// passes warn-and-skip every frame.
#[test]
fn light2d_plugin_bootstraps_gpu_resources_when_device_present() {
    use acacia_light2d::{LightBuffer2D, ShadowMap2D};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_resource(gpu);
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
    assert!(
        app.world.get_resource::<acacia_light2d::LightCookies2D>().is_some(),
        "LightCookies2D holds no GPU object until a pass binds it, so it is always inserted"
    );
}

#[test]
fn shadow_frame_uses_same_frame_transforms_for_moved_light_and_caster() {
    use acacia_app::DefaultPlugins;
    use acacia_ecs::{Transform2D, WorldTransform2D};
    use acacia_light2d::ShadowPreparedFrame;
    use acacia_light2d::shadow::{ShadowCasterEdge, ShadowLightSlot};

    for light_first in [false, true] {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        if light_first {
            app.add_plugin(LightPlugin2D);
            app.add_plugin(NodePlugin);
        } else {
            app.add_plugin(NodePlugin);
            app.add_plugin(LightPlugin2D);
        }

        let initial_light_pos = Vec2::new(-10.0, 0.0);
        let light = app.world.spawn();
        let light_tf = Transform2D::identity().with_local_position(initial_light_pos.to_script());
        app.world.add_component(light, light_tf);
        app.world.add_component(light, light_tf.to_world());
        app.world
            .add_component(light, PointLight2D::default().with_radius(40.0).unwrap());

        let caster = app.world.spawn();
        let caster_tf = Transform2D::identity();
        app.world.add_component(caster, caster_tf);
        app.world.add_component(caster, caster_tf.to_world());
        app.world.add_component(
            caster,
            ShadowCaster::default()
                .with_shape(vec![
                    Vector2::new(-1.0, -2.0),
                    Vector2::new(1.0, -2.0),
                    Vector2::new(1.0, 2.0),
                    Vector2::new(-1.0, 2.0),
                ])
                .unwrap(),
        );

        app.update();
        {
            let prepared = app.world.resource::<ShadowPreparedFrame>();
            assert_eq!(prepared.light_entities, vec![light]);
            assert_eq!(
                prepared.light_slots,
                vec![ShadowLightSlot::new(initial_light_pos, 40.0)],
                "light_first={light_first}: frame 1 light slot"
            );
            assert_eq!(
                prepared.edges[0],
                ShadowCasterEdge::new(Vec2::new(-1.0, -2.0), Vec2::new(1.0, -2.0)),
                "light_first={light_first}: frame 1 caster edge"
            );
        }

        let moved_light_pos = Vec2::new(10.0, 3.0);
        app.world
            .get_component_mut::<Transform2D>(light)
            .unwrap()
            .set_local_position(moved_light_pos.to_script());
        app.update();
        assert_eq!(
            app.world.get_component::<WorldTransform2D>(light).unwrap().position(),
            moved_light_pos.to_script(),
            "light_first={light_first}: PropagateTransforms must update light WorldTransform2D"
        );
        {
            let prepared = app.world.resource::<ShadowPreparedFrame>();
            assert_eq!(
                prepared.light_slots,
                vec![ShadowLightSlot::new(moved_light_pos, 40.0)],
                "light_first={light_first}: moved PointLight2D shadow slot must update on the same frame"
            );
        }

        let moved_caster_pos = Vec2::new(4.0, -5.0);
        app.world
            .get_component_mut::<Transform2D>(caster)
            .unwrap()
            .set_local_position(moved_caster_pos.to_script());
        app.update();
        assert_eq!(
            app.world.get_component::<WorldTransform2D>(caster).unwrap().position(),
            moved_caster_pos.to_script(),
            "light_first={light_first}: PropagateTransforms must update caster WorldTransform2D"
        );
        {
            let prepared = app.world.resource::<ShadowPreparedFrame>();
            assert_eq!(
                prepared.edges[0],
                ShadowCasterEdge::new(
                    Vec2::new(-1.0, -2.0) + moved_caster_pos,
                    Vec2::new(1.0, -2.0) + moved_caster_pos,
                ),
                "light_first={light_first}: moved ShadowCaster edge must update on the same frame"
            );
        }
    }
}

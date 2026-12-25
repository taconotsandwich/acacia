use acacia_core::Color;
use acacia_ecs::World;
use acacia_tween::*;
use acacia_value::Value;
use glam::Vec4;
use std::sync::{Arc, Mutex};

fn tick(world: &mut World, delta: f64) {
    TweenPlugin::advance_manual(world, delta).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}
fn manual() -> TweenSettings {
    TweenSettings {
        clock: TweenClock::Manual,
        ..Default::default()
    }
}

#[test]
fn color_output_retains_the_delivered_value_for_the_next_activation() {
    let mut world = World::new();
    let value = Arc::new(Mutex::new(Color::CLEAR));
    let delivered = value.clone();
    let target =
        acacia_tween::engine::target_output(Color::CLEAR, move |_, color| *delivered.lock().unwrap() = color).unwrap();
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            target.clone(),
            Color::WHITE,
            1.,
            TweenSettings {
                ease: Ease::out_back(2.).unwrap(),
                ..manual()
            },
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(*value.lock().unwrap(), Color::WHITE);
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    acacia_tween::engine::clip_play(&TweenClip::to(target, Color::CLEAR, 1., manual()).unwrap(), &mut world).unwrap();
    tick(&mut world, 0.5);
    let c = *value.lock().unwrap();
    let mid = [c.r, c.g, c.b, c.a];
    let expected = Color::from_linear(Vec4::splat(0.5));
    assert!((mid[0] - expected.r).abs() < 1e-5, "{mid:?}");
    assert!((mid[1] - expected.g).abs() < 1e-5, "{mid:?}");
    assert!((mid[2] - expected.b).abs() < 1e-5, "{mid:?}");
    assert!((mid[3] - 0.5).abs() < 1e-5, "{mid:?}");
}

#[test]
fn bounded_color_fields_saturate_and_preview_restores() {
    #[derive(acacia_derive::Component)]
    #[component(clone = never)]
    struct Tint(Color);
    let mut world = World::new();
    world.register_component::<Tint>("Tint");
    let entity = world.spawn();
    world.add_component(entity, Tint(Color::WHITE));
    let field = acacia_tween::engine::binding_register_native::<_, Tint>(
        &mut world,
        "color",
        0,
        |v| v.0,
        |v, color| v.0 = color,
    )
    .unwrap();
    let target = TweenTarget::component(entity, field).unwrap();
    let clip = TweenClip::to(
        target,
        Color::CLEAR,
        1.,
        TweenSettings {
            ease: Ease::out_back(2.).unwrap(),
            ..manual()
        },
    )
    .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(preview.world().get_component::<Tint>(entity).unwrap().0, Color::CLEAR);
    }
    assert_eq!(world.get_component::<Tint>(entity).unwrap().0, Color::WHITE);
}

#[test]
fn color_cycles_apply_offsets_before_saturation_and_match_partitioned_time() {
    let step = Color::from_linear(Vec4::splat(0.3));
    let mid = Color::from_linear(Vec4::splat(0.8625));
    for small in [false, true] {
        let mut world = World::new();
        let value = Arc::new(Mutex::new(Color::CLEAR));
        let observed = value.clone();
        let target =
            acacia_tween::engine::target_output(Color::CLEAR, move |_, color| *observed.lock().unwrap() = color)
                .unwrap();
        let handle = acacia_tween::engine::clip_play(
            &TweenClip::to(
                target,
                step,
                1.,
                TweenSettings {
                    repeat: TweenRepeat::incremental(4).unwrap(),
                    ease: Ease::in_back(2.).unwrap(),
                    ..manual()
                },
            )
            .unwrap(),
            &mut world,
        )
        .unwrap();
        if small {
            for _ in 0..14 {
                tick(&mut world, 0.25);
            }
        } else {
            tick(&mut world, 3.5);
        }
        assert!(acacia_tween::engine::handle_is_active(&handle, &world));
        let actual = *value.lock().unwrap();
        for (channel, expected) in [actual.r, actual.g, actual.b, actual.a]
            .into_iter()
            .zip([mid.r, mid.g, mid.b, mid.a])
        {
            assert!((channel - expected).abs() < 0.00001);
        }
        tick(&mut world, 0.5);
        assert_eq!(*value.lock().unwrap(), Color::WHITE);
        assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    }
}

#[test]
fn color_wire_values_and_bindings_remain_distinct_from_unrestricted_vectors() {
    for bad in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
        assert!(!Value::Color(Color::new(bad, 0., 0., 1.)).is_valid());
    }
    let clip = TweenClip::to(TweenTarget::<Color>::named("rgba").unwrap(), Color::WHITE, 1., manual()).unwrap();
    let bytes = acacia_tween::engine::clip_serialize(&clip).unwrap();
    let decoded = acacia_tween::engine::clip_deserialize(&bytes).unwrap();
    let mut world = World::new();
    let mut bindings = TweenBindings::new();
    bindings
        .bind_target(
            "rgba",
            acacia_tween::engine::target_output(Vec4::ZERO, |_, _| {}).unwrap(),
        )
        .unwrap();
    assert_eq!(
        acacia_tween::engine::clip_play_with(&decoded, &mut world, &bindings).unwrap_err(),
        TweenError::TypeMismatch
    );
    let mut malformed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    malformed["nodes"][0]["to"]["color"]["r"] = 2.0.into();
    assert!(acacia_tween::engine::clip_deserialize(&serde_json::to_vec(&malformed).unwrap()).is_err());
    bindings
        .bind_target(
            "rgba",
            acacia_tween::engine::target_output(Color::CLEAR, |_, _| {}).unwrap(),
        )
        .unwrap();
    acacia_tween::engine::clip_play_with(&decoded, &mut world, &bindings).unwrap();
    tick(&mut world, 1.);
}

#[cfg(feature = "material")]
#[test]
fn hdr_material_vectors_preserve_values_above_one() {
    use acacia_render3d::engine::{
        MaterialBindingLayouts, MaterialOverrideValue, MaterialOverridesState, install_material_overrides,
    };
    use acacia_render3d::{MaterialId, MaterialOverrides, MeshRenderer, pbr_material_keys};
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<acacia_render3d::BillboardRenderer>("BillboardRenderer");
    world.register_component::<acacia_render3d::Decal>("Decal");
    install_material_overrides(&mut world);
    let material = MaterialId(acacia_core::AssetId::new());
    world.resource_mut::<MaterialBindingLayouts>().publish_builtin(
        material,
        acacia_core::MaterialPipelineKind::Pbr,
        |_, _| [0; 4],
    );
    let renderer = world.spawn();
    world.insert(renderer, MeshRenderer::default().with_material(material));
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::<Vec4>::material_color(renderer, pbr_material_keys::EMISSIVE_COLOR).unwrap(),
            Vec4::new(4., 6., 8., 1.),
            1.,
            manual(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 1.);
    let overrides = world.get_component::<MaterialOverrides>(renderer).unwrap();
    assert_eq!(
        MaterialOverridesState::of(&overrides).value(pbr_material_keys::EMISSIVE_COLOR),
        Some(MaterialOverrideValue::Uniform {
            kind: acacia_render::material::MaterialPropertyKind::Vec3,
            words: [4f32.to_bits(), 6f32.to_bits(), 8f32.to_bits(), 0],
        })
    );
    drop(overrides);
    assert!(
        acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::<Color>::material_color(renderer, pbr_material_keys::EMISSIVE_COLOR).unwrap(),
                Color::WHITE,
                1.,
                manual()
            )
            .unwrap(),
            &mut world
        )
        .is_err()
    );
}

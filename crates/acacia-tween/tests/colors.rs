use acacia_ecs::World;
use acacia_tween::*;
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
    let value = Arc::new(Mutex::new(TweenColor::CLEAR));
    let delivered = value.clone();
    let target = TweenTarget::output(TweenColor::CLEAR, move |_, color| {
        *delivered.lock().unwrap() = color
    })
    .unwrap();
    let handle = TweenClip::to(
        target.clone(),
        TweenColor::WHITE,
        1.,
        TweenSettings {
            ease: TweenEase::out_back(2.).unwrap(),
            ..manual()
        },
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(*value.lock().unwrap(), TweenColor::WHITE);
    handle.kill(&mut world).unwrap();
    TweenClip::to(target, TweenColor::CLEAR, 1., manual())
        .unwrap()
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(value.lock().unwrap().to_array(), [0.5; 4]);
}

#[test]
fn bounded_color_fields_saturate_and_preview_restores() {
    #[derive(acacia_derive::Component)]
    struct Tint(TweenColor);
    let mut world = World::new();
    world.register_component::<Tint>("Tint");
    let entity = world.spawn();
    world.add_component(entity, Tint(TweenColor::WHITE));
    let field = TweenBinding::register_native::<Tint>(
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
        TweenColor::CLEAR,
        1.,
        TweenSettings {
            ease: TweenEase::out_back(2.).unwrap(),
            ..manual()
        },
    )
    .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(
            preview.world().get_component::<Tint>(entity).unwrap().0,
            TweenColor::CLEAR
        );
    }
    assert_eq!(
        world.get_component::<Tint>(entity).unwrap().0,
        TweenColor::WHITE
    );
}

#[test]
fn color_cycles_apply_offsets_before_saturation_and_match_partitioned_time() {
    for small in [false, true] {
        let mut world = World::new();
        let value = Arc::new(Mutex::new(TweenColor::CLEAR));
        let observed = value.clone();
        let target = TweenTarget::output(TweenColor::CLEAR, move |_, color| {
            *observed.lock().unwrap() = color
        })
        .unwrap();
        let handle = TweenClip::to(
            target,
            TweenColor::from_array([0.3; 4]).unwrap(),
            1.,
            TweenSettings {
                repeat: TweenRepeat::incremental(4).unwrap(),
                ease: TweenEase::in_back(2.).unwrap(),
                ..manual()
            },
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        if small {
            for _ in 0..14 {
                tick(&mut world, 0.25);
            }
        } else {
            tick(&mut world, 3.5);
        }
        assert!(handle.is_active(&world));
        for channel in value.lock().unwrap().to_array() {
            assert!((channel - 0.8625).abs() < 0.00001);
        }
        tick(&mut world, 0.5);
        assert_eq!(*value.lock().unwrap(), TweenColor::WHITE);
        assert!(!handle.is_active(&world));
    }
}

#[test]
fn color_wire_values_and_bindings_remain_distinct_from_unrestricted_vectors() {
    for bad in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
        assert!(TweenColor::new(bad, 0., 0., 1.).is_err());
        assert!(
            TweenValue::from_components(TweenValueKind::Color as u8, [bad, 0., 0., 1.]).is_none()
        );
    }
    let clip = TweenClip::to(
        TweenTarget::<TweenColor>::named("rgba").unwrap(),
        TweenColor::WHITE,
        1.,
        manual(),
    )
    .unwrap();
    let bytes = clip.serialize().unwrap();
    let decoded = TweenClip::deserialize(&bytes).unwrap();
    let mut world = World::new();
    let mut bindings = TweenBindings::new();
    bindings
        .bind_target("rgba", TweenTarget::output(Vec4::ZERO, |_, _| {}).unwrap())
        .unwrap();
    assert_eq!(
        decoded.play_with(&mut world, &bindings).unwrap_err(),
        TweenError::TypeMismatch
    );
    let mut malformed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    malformed["nodes"][0]["to"][0] = 2.into();
    assert!(TweenClip::deserialize(&serde_json::to_vec(&malformed).unwrap()).is_err());
    bindings
        .bind_target(
            "rgba",
            TweenTarget::output(TweenColor::CLEAR, |_, _| {}).unwrap(),
        )
        .unwrap();
    decoded.play_with(&mut world, &bindings).unwrap();
    tick(&mut world, 1.);
}

#[cfg(feature = "material")]
#[test]
fn hdr_material_vectors_preserve_values_above_one() {
    use acacia_material::{MaterialStore, PbrMaterial};
    let mut world = World::new();
    let id = acacia_render3d::MaterialId(acacia_core::AssetId::new());
    let mut store = MaterialStore::new();
    store.insert(id, PbrMaterial::default());
    world.insert_resource(store);
    TweenClip::to(
        TweenTarget::<Vec4>::material_color(id, "emissive_color").unwrap(),
        Vec4::new(4., 6., 8., 1.),
        1.,
        manual(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 1.);
    assert_eq!(
        world
            .resource::<MaterialStore>()
            .material(id)
            .unwrap()
            .as_any()
            .downcast_ref::<PbrMaterial>()
            .unwrap()
            .emissive_color,
        [4., 6., 8.]
    );
    assert!(
        TweenClip::to(
            TweenTarget::<TweenColor>::material_color(id, "emissive_color").unwrap(),
            TweenColor::WHITE,
            1.,
            manual()
        )
        .unwrap()
        .play(&mut world)
        .is_err()
    );
}

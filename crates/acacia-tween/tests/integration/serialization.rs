#[cfg(feature = "dimension-3d")]
use super::outcomes::reported_outcome;
use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
use acacia_tween::{TweenClip, TweenError, TweenSettings, TweenTarget};

const FIXTURE: &[u8] = include_bytes!("../fixtures/clip.json");

#[test]
fn serialized_composition_preserves_join_anchor_and_is_reusable() {
    let clip = acacia_tween::engine::clip_deserialize(FIXTURE).unwrap();
    assert_eq!(clip.duration(), 2.5);
    let roundtrip =
        acacia_tween::engine::clip_deserialize(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap();
    assert_eq!(roundtrip.join(TweenClip::delay(2.).unwrap()).unwrap().duration(), 3.5);
    assert_eq!(clip.duration(), 2.5);
    assert_eq!(
        acacia_tween::engine::clip_serialize(&clip).unwrap(),
        acacia_tween::engine::clip_serialize(&roundtrip).unwrap()
    );
}

#[test]
fn live_destinations_and_delegates_are_not_serialized() {
    let target = TweenTarget::local_position_3d(acacia_core::Entity::new(1, 1)).unwrap();
    let clip = TweenClip::to(target, Vector3::ONE, 1., TweenSettings::default()).unwrap();
    assert_eq!(
        acacia_tween::engine::clip_serialize(&clip),
        Err(TweenError::InvalidComposition)
    );
    assert_eq!(
        acacia_tween::engine::clip_serialize(&acacia_tween::engine::clip_callback(|_| {})),
        Err(TweenError::InvalidComposition)
    );
    let mut fixture: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    fixture["nodes"][1]["target"] = serde_json::json!({"entity":4294967297_u64,"transform":1});
    assert!(acacia_tween::engine::clip_deserialize(&serde_json::to_vec(&fixture).unwrap()).is_err());
}

#[test]
fn malformed_and_unknown_definition_data_is_rejected_before_playback() {
    for (field, value) in [
        ("version", serde_json::json!(acacia_tween::wire::TWEEN_CLIP_VERSION + 1)),
        ("extra", serde_json::json!(1)),
    ] {
        let mut fixture: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
        fixture[field] = value;
        assert!(acacia_tween::engine::clip_deserialize(&serde_json::to_vec(&fixture).unwrap()).is_err());
    }
    for (index, field, value) in [
        (0, "join_at", serde_json::json!(5)),
        (1, "parent", serde_json::json!(1)),
        (1, "duration", serde_json::json!(-1)),
        (
            1,
            "target",
            serde_json::json!({"source":{"name":"position"},"source_shape":"vec3","mask":0}),
        ),
    ] {
        let mut fixture: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
        fixture["nodes"][index][field] = value;
        assert!(acacia_tween::engine::clip_deserialize(&serde_json::to_vec(&fixture).unwrap()).is_err());
    }
    assert!(acacia_tween::engine::clip_deserialize(&[]).is_err());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn restored_graph_drives_real_values_curves_effects_and_symbolic_callbacks() {
    use acacia_ecs::{World, transform3d::Transform3D};
    use acacia_tween::{TweenBindings, TweenClock, TweenOutcome, TweenUpdatePhase, runtime};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    let count = Arc::new(AtomicUsize::new(0));
    let called = count.clone();
    let mut bindings = TweenBindings::new();
    acacia_tween::engine::bindings_bind_callback(
        bindings
            .bind_target("position", TweenTarget::local_position_3d(entity).unwrap())
            .unwrap(),
        "arrived",
        move |_| {
            called.fetch_add(1, Ordering::Relaxed);
        },
    )
    .unwrap();
    let clip = acacia_tween::engine::clip_deserialize(FIXTURE).unwrap();
    let handle = acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap();
    for (delta, x) in [(0.5, 2.5), (1.25, 11.5), (0.75, 10.)] {
        runtime::advance(&mut world, delta, TweenClock::Manual, TweenUpdatePhase::Update).unwrap();
        assert!(runtime::dispatch(&mut world).is_empty());
        assert_eq!(
            world.get_component::<Transform3D>(entity).unwrap().local_position().x,
            x
        );
    }
    assert_eq!(count.load(Ordering::Relaxed), 1);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
    // Another play captures the current pose independently.
    let mut transform = world.get_component_mut::<Transform3D>(entity).unwrap();
    let mut pos = transform.local_position();
    pos.x = 4.;
    transform.set_local_position(pos);
    acacia_tween::engine::handle_seek(
        &acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap(),
        &mut world,
        0.5,
    )
    .unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position().x,
        5.5
    );
}

#[test]
fn channel_target_clip_roundtrips_and_wire_decodes_world_scale_3d() {
    use acacia_tween::{TweenAxis, wire};
    let source = TweenTarget::<Vector3>::named("position").unwrap();
    let clip = TweenClip::to(
        TweenTarget::axis(source, TweenAxis::X).unwrap(),
        5.,
        1.,
        Default::default(),
    )
    .unwrap();
    let bytes = acacia_tween::engine::clip_serialize(&clip).unwrap();
    let roundtrip = acacia_tween::engine::clip_deserialize(&bytes).unwrap();
    assert_eq!(acacia_tween::engine::clip_serialize(&roundtrip).unwrap(), bytes);
    let mut fixture: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    fixture["nodes"][1]["target"] = serde_json::json!({"entity": 4294967297_u64, "transform": 11});
    let decoded = wire::decode(&serde_json::to_vec(&fixture).unwrap()).unwrap();
    assert_eq!(decoded.duration(), 2.5);
}

#[test]
fn vec2_channel_target_roundtrips_through_wire_codec() {
    use acacia_tween::TweenAxis;
    let source = TweenTarget::<acacia_core::Vector2>::named("position2d").unwrap();
    let clip = TweenClip::to(
        TweenTarget::axis(source, TweenAxis::Y).unwrap(),
        5.,
        1.,
        Default::default(),
    )
    .unwrap();
    let bytes = acacia_tween::engine::clip_serialize(&clip).unwrap();
    let roundtrip = acacia_tween::engine::clip_deserialize(&bytes).unwrap();
    assert_eq!(acacia_tween::engine::clip_serialize(&roundtrip).unwrap(), bytes);
}

#[test]
fn wire_rejects_f32_overflow_float_and_dangling_channel_fields() {
    use acacia_tween::wire;
    let mut overflow: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    overflow["nodes"][1]["target"] = serde_json::json!({"name": "scalar"});
    overflow["nodes"][1]["to"] = serde_json::json!({"float": 1e39_f64});
    assert_eq!(
        acacia_tween::engine::clip_deserialize(&serde_json::to_vec(&overflow).unwrap()).err(),
        Some(TweenError::InvalidValue)
    );

    for target in [
        serde_json::json!({"entity": 4294967297_u64, "transform": 1, "mask": 1}),
        serde_json::json!({"entity": 4294967297_u64, "transform": 1, "source_shape": "vec3"}),
    ] {
        let mut malformed: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
        malformed["nodes"][1]["target"] = target;
        assert_eq!(
            wire::decode(&serde_json::to_vec(&malformed).unwrap()).err(),
            Some(TweenError::InvalidValue)
        );
    }
}

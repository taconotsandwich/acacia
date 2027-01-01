use super::outcomes::reported_outcome;
use acacia_core::engine::ToGlam;
use acacia_core::{ComponentTypeId, Quaternion, Vector2, Vector3, Vector4};
use acacia_ecs::World;
use acacia_tween::engine::WorldTween;
use acacia_tween::{
    TweenAxis, TweenBindings, TweenClip, TweenClock, TweenEffects, TweenError, TweenOutcome, TweenPunchSettings,
    TweenSettings, TweenShakeSettings, TweenTarget, TweenUpdatePhase, runtime,
};
use std::{alloc::Layout, mem::offset_of};

#[test]
fn offset_destinations_require_registered_metadata_and_match_its_value_type() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(id, Layout::from_size_align(32, 4).unwrap(), None, None, "Bytes");
    let entity = world.spawn();
    world.add_component_by_id(entity, id, &[0; 32]).unwrap();
    let scalar = TweenClip::to(
        acacia_tween::engine::target_field::<f32>(entity, id, 4).unwrap(),
        10.,
        1.,
        Default::default(),
    )
    .unwrap();
    assert!(matches!(
        acacia_tween::engine::clip_play(&scalar, &mut world),
        Err(TweenError::MissingBinding)
    ));
    acacia_tween::engine::binding_register::<Vector3>(&mut world, id, "vector", 4).unwrap();
    assert!(matches!(
        acacia_tween::engine::clip_play(&scalar, &mut world),
        Err(TweenError::TypeMismatch)
    ));
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            acacia_tween::engine::target_field::<Vector3>(entity, id, 4).unwrap(),
            Vector3::ONE,
            1.,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    let bytes = world.get_component_bytes_by_id(entity, id).unwrap();
    assert_eq!(f32::from_ne_bytes(bytes[4..8].try_into().unwrap()), 1.);
}

#[repr(C)]
#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct Values {
    scalar: f32,
    v2: Vector2,
    v3: Vector3,
    v4: Vector4,
    rotation: Quaternion,
}

fn tick(world: &mut World) {
    runtime::advance(world, 0.5, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn native_fields_use_typed_accessors_for_every_supported_value() {
    let mut world = World::new();
    let id = world.register_component::<Values>("Values");
    let scalar = acacia_tween::engine::binding_register_native::<_, Values>(
        &mut world,
        "scalar",
        offset_of!(Values, scalar) as u32,
        |v| v.scalar,
        |v, x| v.scalar = x,
    )
    .unwrap();
    let v2 = acacia_tween::engine::binding_register_native::<_, Values>(
        &mut world,
        "v2",
        offset_of!(Values, v2) as u32,
        |v| v.v2,
        |v, x| v.v2 = x,
    )
    .unwrap();
    let v3 = acacia_tween::engine::binding_register_native::<_, Values>(
        &mut world,
        "v3",
        offset_of!(Values, v3) as u32,
        |v| v.v3,
        |v, x| v.v3 = x,
    )
    .unwrap();
    let v4 = acacia_tween::engine::binding_register_native::<_, Values>(
        &mut world,
        "v4",
        offset_of!(Values, v4) as u32,
        |v| v.v4,
        |v, x| v.v4 = x,
    )
    .unwrap();
    let rotation = acacia_tween::engine::binding_register_native::<_, Values>(
        &mut world,
        "rotation",
        offset_of!(Values, rotation) as u32,
        |v| v.rotation,
        |v, x| v.rotation = x,
    )
    .unwrap();
    assert_eq!(
        acacia_tween::engine::binding_resolve::<Vector3>(&world, id, "v3").unwrap(),
        v3
    );
    assert_eq!(
        acacia_tween::engine::binding_resolve::<Quaternion>(&world, id, "v4"),
        Err(TweenError::TypeMismatch)
    );
    assert_eq!(
        acacia_tween::engine::binding_resolve::<f32>(&world, id, "missing"),
        Err(TweenError::MissingBinding)
    );
    // Typed storage cannot be exposed through the byte-registration path.
    assert!(acacia_tween::engine::binding_register::<f32>(&mut world, id, "scalar", 0).is_err());
    let e = world.spawn();
    world.add_component(
        e,
        Values {
            scalar: 0.,
            v2: Vector2::ZERO,
            v3: Vector3::ZERO,
            v4: Vector4::ZERO,
            rotation: Quaternion::IDENTITY,
        },
    );
    let scalar = WorldTween::float(&mut world, e, scalar, 10., 1., TweenSettings::default()).unwrap();
    WorldTween::color(&mut world, e, v4, Vector4::ONE, 1., TweenSettings::default()).unwrap();
    WorldTween::to(
        &mut world,
        TweenTarget::component(e, v2).unwrap(),
        Vector2::splat(4.),
        1.,
        TweenSettings::default(),
    )
    .unwrap();
    WorldTween::to(
        &mut world,
        TweenTarget::component(e, v3).unwrap(),
        Vector3::splat(6.),
        1.,
        TweenSettings::default(),
    )
    .unwrap();
    WorldTween::to(
        &mut world,
        TweenTarget::component(e, rotation).unwrap(),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 1.),
        1.,
        TweenSettings::default(),
    )
    .unwrap();
    // Move the entity to another archetype after compilation.
    world.register_component::<acacia_ecs::component::Tag>("Unrelated");
    world.add_component(e, acacia_ecs::component::Tag);
    tick(&mut world);
    {
        let v = world.get_component::<Values>(e).unwrap();
        assert_eq!(v.scalar, 5.);
        assert_eq!(v.v2, Vector2::splat(2.));
        assert_eq!(v.v3, Vector3::splat(3.));
        assert_eq!(v.v4, Vector4::splat(0.5));
        assert!(
            v.rotation
                .to_glam()
                .abs_diff_eq(Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 0.5).to_glam(), 1e-6)
        );
    }
    acacia_tween::engine::handle_pause(&scalar, &mut world).unwrap();
    world.remove_component::<Values>(e);
    tick(&mut world);
    assert_eq!(reported_outcome(&mut world, &scalar), TweenOutcome::BindingInvalidated);
}

#[test]
fn byte_field_metadata_validates_layout_and_rejects_redefinition() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(id, Layout::from_size_align(32, 4).unwrap(), None, None, "Bytes");
    let binding = acacia_tween::engine::binding_register::<Vector3>(&mut world, id, "nested.vector", 4).unwrap();
    assert_eq!(binding.byte_offset(), 4);
    assert_eq!(
        acacia_tween::engine::binding_register::<Vector3>(&mut world, id, "nested.vector", 4).unwrap(),
        binding
    );
    assert_eq!(
        acacia_tween::engine::binding_register::<Vector3>(&mut world, id, "nested.vector", 8),
        Err(TweenError::TypeMismatch)
    );
    assert_eq!(
        acacia_tween::engine::binding_register::<f32>(&mut world, id, "nested.vector", 4),
        Err(TweenError::TypeMismatch)
    );
    for (path, offset) in [("", 0), ("a..b", 0), ("bad", 2), ("large", 28), ("overflow", u32::MAX)] {
        assert!(acacia_tween::engine::binding_register::<Vector3>(&mut world, id, path, offset).is_err());
    }
    let e = world.spawn();
    world.add_component_by_id(e, id, &[0; 32]).unwrap();
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::component(e, binding).unwrap(),
            Vector3::new(2., 4., 6.),
            1.,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.5).unwrap();
    let bytes = world.get_component_bytes_by_id(e, id).unwrap();
    assert_eq!(f32::from_ne_bytes(bytes[4..8].try_into().unwrap()), 1.);
    assert_eq!(f32::from_ne_bytes(bytes[8..12].try_into().unwrap()), 2.);
    assert_eq!(f32::from_ne_bytes(bytes[12..16].try_into().unwrap()), 3.);
}

#[test]
fn axes_colors_and_effects_refuse_shapes_they_cannot_animate() {
    let named = |name: &str| TweenTarget::<Vector2>::named(name).unwrap();
    assert!(TweenTarget::axis(named("flat"), TweenAxis::Y).is_ok());
    assert_eq!(
        TweenTarget::axis(named("flat"), TweenAxis::Z).err(),
        Some(TweenError::TypeMismatch)
    );
    assert!(TweenTarget::axis(TweenTarget::<Vector3>::named("deep").unwrap(), TweenAxis::Z).is_ok());
    assert_eq!(
        TweenTarget::axis(TweenTarget::<Quaternion>::named("turn").unwrap(), TweenAxis::X).err(),
        Some(TweenError::TypeMismatch)
    );
    assert_eq!(
        TweenTarget::axis(TweenTarget::<f32>::named("one").unwrap(), TweenAxis::X).err(),
        Some(TweenError::TypeMismatch)
    );

    let shake = TweenShakeSettings {
        frequency: 10.,
        damping: 1.,
        seed: 1,
    };
    let punch = TweenPunchSettings {
        frequency: 10.,
        damping: 1.,
    };
    let turn = || TweenTarget::<Quaternion>::named("turn").unwrap();
    assert_eq!(
        TweenEffects::shake(turn(), Quaternion::IDENTITY, 1., shake).err(),
        Some(TweenError::TypeMismatch)
    );
    assert_eq!(
        TweenEffects::punch(turn(), Quaternion::IDENTITY, 1., punch).err(),
        Some(TweenError::TypeMismatch)
    );
    assert!(TweenEffects::shake(TweenTarget::<Vector3>::named("deep").unwrap(), Vector3::ONE, 1., shake).is_ok());
    assert!(TweenEffects::punch(TweenTarget::<f32>::named("one").unwrap(), 1., 1., punch).is_ok());

    let mut world = World::new();
    world.register_component::<Values>("Values");
    let v3 = acacia_tween::engine::binding_register_native::<_, Values>(
        &mut world,
        "v3",
        offset_of!(Values, v3) as u32,
        |v| v.v3,
        |v, x| v.v3 = x,
    )
    .unwrap();
    let entity = world.spawn();
    assert_eq!(
        WorldTween::color(&mut world, entity, v3, Vector3::ONE, 1., TweenSettings::default()).err(),
        Some(TweenError::TypeMismatch)
    );
}

#[test]
fn bind_target_rejects_symbolic_channel_targets_and_accepts_concrete_ones() {
    let mut bindings = TweenBindings::new();
    let symbolic = TweenTarget::axis(TweenTarget::<Vector3>::named("pos").unwrap(), TweenAxis::X).unwrap();
    assert_eq!(
        bindings.bind_target("axis", symbolic).err(),
        Some(TweenError::MissingBinding)
    );

    let concrete = TweenTarget::axis(
        acacia_tween::engine::target_output(Vector3::ZERO, |_, _| {}).unwrap(),
        TweenAxis::X,
    )
    .unwrap();
    assert!(bindings.bind_target("axis", concrete).is_ok());
}

#[test]
fn overlapping_registered_field_offsets_enforce_conflict_policy() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(id, Layout::from_size_align(16, 4).unwrap(), None, None, "VecBytes");
    let vec_binding = acacia_tween::engine::binding_register::<Vector3>(&mut world, id, "vec", 0).unwrap();
    let y_binding = acacia_tween::engine::binding_register::<f32>(&mut world, id, "vec.y", 4).unwrap();
    let entity = world.spawn();
    world.add_component_by_id(entity, id, &[0; 16]).unwrap();

    let first = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::component(entity, vec_binding).unwrap(),
            Vector3::ONE,
            1.,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();

    let second = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::component(entity, y_binding).unwrap(),
            5.,
            1.,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();

    assert_eq!(reported_outcome(&mut world, &first), TweenOutcome::Replaced);
    assert!(acacia_tween::engine::handle_is_active(&second, &world));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn registered_native_fields_conflict_with_transform_adapters_by_actual_range() {
    use acacia_ecs::transform3d::Transform3D;
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let binding = acacia_tween::engine::binding_register_native::<_, Transform3D>(
        &mut world,
        "position",
        acacia_ecs::engine::TRANSFORM_3D_POSITION_OFFSET as u32,
        |t| t.local_position(),
        |t, v| t.set_local_position(v),
    )
    .unwrap();
    let e = world.spawn();
    world.add_component(e, Transform3D::default());
    let old = WorldTween::position(&mut world, e, Vector3::ONE, 1., TweenSettings::default()).unwrap();
    WorldTween::to(
        &mut world,
        TweenTarget::component(e, binding).unwrap(),
        Vector3::splat(4.),
        1.,
        TweenSettings::default(),
    )
    .unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::Replaced);
    tick(&mut world);
    assert_eq!(
        world.get_component::<Transform3D>(e).unwrap().local_position(),
        Vector3::splat(2.)
    );
}

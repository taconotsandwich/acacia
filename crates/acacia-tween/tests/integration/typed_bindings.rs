use super::outcomes::reported_outcome;
use acacia_core::ComponentTypeId;
use acacia_ecs::World;
use acacia_tween::{
    Tween, TweenAxis, TweenBinding, TweenBindings, TweenClip, TweenClock, TweenError, TweenOutcome, TweenSettings,
    TweenTarget, TweenUpdatePhase, runtime,
};
use glam::{Quat, Vec2, Vec3, Vec4};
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
        TweenTarget::<f32>::field(entity, id, 4).unwrap(),
        10.,
        1.,
        Default::default(),
    )
    .unwrap();
    assert!(matches!(scalar.play(&mut world), Err(TweenError::MissingBinding)));
    TweenBinding::<Vec3>::register(&mut world, id, "vector", 4).unwrap();
    assert!(matches!(scalar.play(&mut world), Err(TweenError::TypeMismatch)));
    let handle = TweenClip::to(
        TweenTarget::<Vec3>::field(entity, id, 4).unwrap(),
        Vec3::ONE,
        1.,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    handle.complete(&mut world).unwrap();
    let bytes = world.get_component_bytes_by_id(entity, id).unwrap();
    assert_eq!(f32::from_ne_bytes(bytes[4..8].try_into().unwrap()), 1.);
}

#[repr(C)]
#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct Values {
    scalar: f32,
    v2: Vec2,
    v3: Vec3,
    v4: Vec4,
    rotation: Quat,
}

fn tick(world: &mut World) {
    runtime::advance(world, 0.5, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn native_fields_use_typed_accessors_for_every_supported_value() {
    let mut world = World::new();
    let id = world.register_component::<Values>("Values");
    let scalar = TweenBinding::register_native::<Values>(
        &mut world,
        "scalar",
        offset_of!(Values, scalar) as u32,
        |v| v.scalar,
        |v, x| v.scalar = x,
    )
    .unwrap();
    let v2 = TweenBinding::register_native::<Values>(
        &mut world,
        "v2",
        offset_of!(Values, v2) as u32,
        |v| v.v2,
        |v, x| v.v2 = x,
    )
    .unwrap();
    let v3 = TweenBinding::register_native::<Values>(
        &mut world,
        "v3",
        offset_of!(Values, v3) as u32,
        |v| v.v3,
        |v, x| v.v3 = x,
    )
    .unwrap();
    let v4 = TweenBinding::register_native::<Values>(
        &mut world,
        "v4",
        offset_of!(Values, v4) as u32,
        |v| v.v4,
        |v, x| v.v4 = x,
    )
    .unwrap();
    let rotation = TweenBinding::register_native::<Values>(
        &mut world,
        "rotation",
        offset_of!(Values, rotation) as u32,
        |v| v.rotation,
        |v, x| v.rotation = x,
    )
    .unwrap();
    assert_eq!(TweenBinding::<Vec3>::resolve(&world, id, "v3").unwrap(), v3);
    assert_eq!(
        TweenBinding::<Quat>::resolve(&world, id, "v4"),
        Err(TweenError::TypeMismatch)
    );
    assert_eq!(
        TweenBinding::<f32>::resolve(&world, id, "missing"),
        Err(TweenError::MissingBinding)
    );
    // Typed storage cannot be exposed through the byte-registration path.
    assert!(TweenBinding::<f32>::register(&mut world, id, "scalar", 0).is_err());
    let e = world.spawn();
    world.add_component(
        e,
        Values {
            scalar: 0.,
            v2: Vec2::ZERO,
            v3: Vec3::ZERO,
            v4: Vec4::ZERO,
            rotation: Quat::IDENTITY,
        },
    );
    let scalar = Tween::float(&mut world, e, scalar, 10., 1., TweenSettings::default()).unwrap();
    Tween::color(&mut world, e, v4, Vec4::ONE, 1., TweenSettings::default()).unwrap();
    Tween::to(
        &mut world,
        TweenTarget::component(e, v2).unwrap(),
        Vec2::splat(4.),
        1.,
        TweenSettings::default(),
    )
    .unwrap();
    Tween::to(
        &mut world,
        TweenTarget::component(e, v3).unwrap(),
        Vec3::splat(6.),
        1.,
        TweenSettings::default(),
    )
    .unwrap();
    Tween::to(
        &mut world,
        TweenTarget::component(e, rotation).unwrap(),
        Quat::from_rotation_z(1.),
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
        assert_eq!(v.v2, Vec2::splat(2.));
        assert_eq!(v.v3, Vec3::splat(3.));
        assert_eq!(v.v4, Vec4::splat(0.5));
        assert!(v.rotation.abs_diff_eq(Quat::from_rotation_z(0.5), 1e-6));
    }
    scalar.pause(&mut world).unwrap();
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
    let binding = TweenBinding::<Vec3>::register(&mut world, id, "nested.vector", 4).unwrap();
    assert_eq!(binding.byte_offset(), 4);
    assert_eq!(
        TweenBinding::<Vec3>::register(&mut world, id, "nested.vector", 4).unwrap(),
        binding
    );
    assert_eq!(
        TweenBinding::<Vec3>::register(&mut world, id, "nested.vector", 8),
        Err(TweenError::TypeMismatch)
    );
    assert_eq!(
        TweenBinding::<f32>::register(&mut world, id, "nested.vector", 4),
        Err(TweenError::TypeMismatch)
    );
    for (path, offset) in [("", 0), ("a..b", 0), ("bad", 2), ("large", 28), ("overflow", u32::MAX)] {
        assert!(TweenBinding::<Vec3>::register(&mut world, id, path, offset).is_err());
    }
    let e = world.spawn();
    world.add_component_by_id(e, id, &[0; 32]).unwrap();
    let handle = TweenClip::to(
        TweenTarget::component(e, binding).unwrap(),
        Vec3::new(2., 4., 6.),
        1.,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    handle.seek(&mut world, 0.5).unwrap();
    let bytes = world.get_component_bytes_by_id(e, id).unwrap();
    assert_eq!(f32::from_ne_bytes(bytes[4..8].try_into().unwrap()), 1.);
    assert_eq!(f32::from_ne_bytes(bytes[8..12].try_into().unwrap()), 2.);
    assert_eq!(f32::from_ne_bytes(bytes[12..16].try_into().unwrap()), 3.);
}

#[test]
fn bind_target_rejects_symbolic_channel_targets_and_accepts_concrete_ones() {
    let mut bindings = TweenBindings::new();
    let symbolic = TweenTarget::axis(TweenTarget::<Vec3>::named("pos").unwrap(), TweenAxis::X).unwrap();
    assert_eq!(
        bindings.bind_target("axis", symbolic).err(),
        Some(TweenError::MissingBinding)
    );

    let concrete = TweenTarget::axis(TweenTarget::output(Vec3::ZERO, |_, _| {}).unwrap(), TweenAxis::X).unwrap();
    assert!(bindings.bind_target("axis", concrete).is_ok());
}

#[test]
fn overlapping_registered_field_offsets_enforce_conflict_policy() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(id, Layout::from_size_align(16, 4).unwrap(), None, None, "VecBytes");
    let vec_binding = TweenBinding::<Vec3>::register(&mut world, id, "vec", 0).unwrap();
    let y_binding = TweenBinding::<f32>::register(&mut world, id, "vec.y", 4).unwrap();
    let entity = world.spawn();
    world.add_component_by_id(entity, id, &[0; 16]).unwrap();

    let first = TweenClip::to(
        TweenTarget::component(entity, vec_binding).unwrap(),
        Vec3::ONE,
        1.,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();

    let second = TweenClip::to(
        TweenTarget::component(entity, y_binding).unwrap(),
        5.,
        1.,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();

    assert_eq!(reported_outcome(&mut world, &first), TweenOutcome::Replaced);
    assert!(second.is_active(&world));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn registered_native_fields_conflict_with_transform_adapters_by_actual_range() {
    use acacia_ecs::transform3d::LocalTransform3D;
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let binding = TweenBinding::register_native::<LocalTransform3D>(
        &mut world,
        "position",
        offset_of!(LocalTransform3D, position) as u32,
        |t| t.position,
        |t, v| t.position = v,
    )
    .unwrap();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::default());
    let old = Tween::position(&mut world, e, Vec3::ONE, 1., TweenSettings::default()).unwrap();
    Tween::to(
        &mut world,
        TweenTarget::component(e, binding).unwrap(),
        Vec3::splat(4.),
        1.,
        TweenSettings::default(),
    )
    .unwrap();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::Replaced);
    tick(&mut world);
    assert_eq!(
        world.get_component::<LocalTransform3D>(e).unwrap().position,
        Vec3::splat(2.)
    );
}

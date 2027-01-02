use crate::{
    Tween, TweenClip, TweenClock, TweenError, TweenHandle, TweenPlaybackState, TweenPlugin, TweenSequence,
    TweenSettings, TweenUpdatePhase, runtime,
};
use acacia_core::engine::EntityBits;
use acacia_ecs::World;

fn world(capacity: u32) -> World {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, capacity).unwrap();
    world
}

fn tween(world: &mut World) -> acacia_ecs::MutRef<'_, Tween> {
    world.resource_mut::<Tween>()
}

fn step(world: &mut World, seconds: f64) {
    runtime::advance(world, seconds, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

fn admitted(world: &World) -> u32 {
    TweenPlugin::get_statistics(world).live_tweens + TweenPlugin::get_statistics(world).live_sequences
}

fn active(world: &World, handle: TweenHandle) -> bool {
    handle.is_active(&world.resource::<Tween>())
}

fn elapsed(world: &World, handle: TweenHandle) -> f64 {
    runtime::snapshot(world, handle.id()).unwrap().elapsed
}

#[test]
fn a_start_is_active_at_once_and_admitted_by_the_next_advance() {
    let mut world = world(4);
    let handle = tween(&mut world).delay(1.).unwrap();
    assert!(handle.id().is_valid());
    assert!(active(&world, handle));
    assert_eq!(world.resource::<Tween>().active_count(), 1);
    assert_eq!(admitted(&world), 0);
    assert!(runtime::snapshot(&world, handle.id()).is_none());

    step(&mut world, 0.25);
    assert_eq!(admitted(&world), 1);
    assert_eq!(world.resource::<Tween>().active_count(), 1);
    assert_eq!(elapsed(&world, handle), 0.25);

    step(&mut world, 1.);
    assert!(!active(&world, handle));
    assert_eq!(world.resource::<Tween>().active_count(), 0);
}

#[test]
fn starts_reserve_slots_so_a_full_service_refuses_the_next() {
    let mut world = world(1);
    let capacity = crate::engine::tween_capacity(&world.resource::<Tween>());
    let handles: Vec<_> = (0..capacity).map(|_| tween(&mut world).delay(1.).unwrap()).collect();
    assert_eq!(tween(&mut world).delay(1.).err(), Some(TweenError::CapacityExceeded));
    assert_eq!(world.resource::<Tween>().active_count() as usize, capacity);
    for (index, handle) in handles.iter().enumerate() {
        for other in &handles[index + 1..] {
            assert_ne!(handle.id(), other.id());
        }
    }
}

#[test]
fn a_start_the_world_refuses_retires_its_handle_and_frees_its_slot() {
    let mut world = world(1);
    let capacity = crate::engine::tween_capacity(&world.resource::<Tween>());
    // Slots past the tween limit are kept for sequences, so admission refuses
    // the delays that reserved them.
    let handles: Vec<_> = (0..capacity).map(|_| tween(&mut world).delay(1.).unwrap()).collect();
    step(&mut world, 0.);
    let live: Vec<_> = handles.iter().filter(|handle| active(&world, **handle)).collect();
    assert_eq!(live.len(), 1, "one tween fits the limit; the rest are refused");
    assert_eq!(world.resource::<Tween>().active_count(), 1);
    assert_eq!(admitted(&world), 1);
    let replacement = tween(&mut world).delay(1.).unwrap();
    assert!(handles.iter().all(|handle| handle.id() != replacement.id()));
}

#[test]
fn controls_apply_in_the_order_they_were_asked_for() {
    let mut world = world(4);
    let handle = tween(&mut world).delay(10.).unwrap();
    handle.pause(&mut tween(&mut world)).unwrap();
    step(&mut world, 1.);
    let snapshot = runtime::snapshot(&world, handle.id()).unwrap();
    assert_eq!(snapshot.state, TweenPlaybackState::Paused);
    assert_eq!(snapshot.elapsed, 0.);

    handle.resume(&mut tween(&mut world)).unwrap();
    handle.set_time_scale(&mut tween(&mut world), 2.).unwrap();
    step(&mut world, 1.);
    assert_eq!(elapsed(&world, handle), 2.);

    handle.seek(&mut tween(&mut world), 4.).unwrap();
    step(&mut world, 0.);
    assert_eq!(elapsed(&world, handle), 4.);

    handle.set_progress(&mut tween(&mut world), 0.75).unwrap();
    step(&mut world, 0.);
    assert_eq!(elapsed(&world, handle), 7.5);

    handle.complete(&mut tween(&mut world)).unwrap();
    step(&mut world, 0.);
    assert!(!active(&world, handle));
}

#[test]
fn a_kill_queued_after_its_start_ends_it_before_it_plays() {
    let mut world = world(4);
    let killed = tween(&mut world).delay(1.).unwrap();
    killed.kill(&mut tween(&mut world)).unwrap();
    let canceled = tween(&mut world).delay(1.).unwrap();
    canceled.cancel(&mut tween(&mut world)).unwrap();
    let kept = tween(&mut world).delay(1.).unwrap();
    step(&mut world, 0.);
    assert!(!active(&world, killed));
    assert!(!active(&world, canceled));
    assert!(active(&world, kept));
    assert_eq!(world.resource::<Tween>().active_count(), 1);
}

#[test]
fn requests_check_what_they_can_without_the_world() {
    let mut world = world(4);
    let handle = tween(&mut world).delay(1.).unwrap();
    let mut tween = tween(&mut world);
    assert_eq!(tween.delay(f64::NAN).err(), Some(TweenError::InvalidTime));
    assert_eq!(handle.seek(&mut tween, -1.), Err(TweenError::InvalidTime));
    assert_eq!(handle.set_progress(&mut tween, 1.5), Err(TweenError::InvalidTime));
    assert_eq!(handle.set_progress(&mut tween, f64::NAN), Err(TweenError::InvalidTime));
    assert_eq!(
        handle.set_time_scale(&mut tween, f32::NAN),
        Err(TweenError::InvalidTime)
    );
    let stale = TweenHandle::default();
    assert_eq!(stale.pause(&mut tween), Err(TweenError::InvalidHandle));
    assert_eq!(stale.set_progress(&mut tween, 0.5), Err(TweenError::InvalidHandle));
    assert!(!stale.is_active(&tween));
    assert_eq!(
        tween.kill_all(acacia_core::Entity::PLACEHOLDER),
        Err(TweenError::MissingBinding)
    );
    assert_eq!(tween.active_count(), 1);
}

#[test]
fn a_reset_drops_queued_requests_and_frees_their_slots() {
    let mut world = world(1);
    let capacity = crate::engine::tween_capacity(&world.resource::<Tween>());
    let handles: Vec<_> = (0..capacity).map(|_| tween(&mut world).delay(1.).unwrap()).collect();
    TweenPlugin::reset(&mut world);
    assert!(handles.iter().all(|handle| !active(&world, *handle)));
    assert_eq!(world.resource::<Tween>().active_count(), 0);
    let fresh = tween(&mut world).delay(1.).unwrap();
    step(&mut world, 0.);
    assert!(active(&world, fresh));
    assert!(handles.iter().all(|handle| !active(&world, *handle)));
}

#[test]
fn clips_and_sequences_play_from_the_service() {
    let mut world = world(4);
    let none = crate::TweenBindings::new();
    let clip = TweenClip::delay(1.).unwrap();
    let first = clip.play(&mut tween(&mut world), &none).unwrap();
    let second = clip.play(&mut tween(&mut world), &none).unwrap();
    let mut sequence = TweenSequence::create();
    sequence.append(TweenClip::delay(2.).unwrap()).unwrap();
    let played = sequence.play(&mut tween(&mut world), &none).unwrap();
    assert_eq!(
        sequence.play(&mut tween(&mut world), &none).err(),
        Some(TweenError::InvalidComposition),
        "a sequence plays again only after its playback ends"
    );
    assert_eq!(
        sequence.append(TweenClip::delay(1.).unwrap()).err(),
        Some(TweenError::InvalidComposition)
    );
    step(&mut world, 0.5);
    assert_eq!(elapsed(&world, first), 0.5);
    assert_eq!(elapsed(&world, second), 0.5);
    assert_ne!(first.id(), second.id());
    assert_eq!(runtime::snapshot(&world, played.id()).unwrap().duration, 2.);
    sequence.kill(&mut tween(&mut world)).unwrap();
    step(&mut world, 0.);
    assert!(!active(&world, played));
    let again = sequence.play(&mut tween(&mut world), &none).unwrap();
    assert_ne!(again.id(), played.id());
}

#[test]
fn a_clip_that_cannot_be_prepared_is_refused_at_once() {
    let mut world = world(4);
    let deep = (0..70).fold(TweenClip::delay(0.).unwrap(), |clip, _| {
        TweenClip::sequence().append(clip).unwrap()
    });
    assert_eq!(
        deep.play(&mut tween(&mut world), &crate::TweenBindings::new()).err(),
        Some(TweenError::InvalidComposition)
    );
    assert_eq!(world.resource::<Tween>().active_count(), 0);
}

#[repr(C)]
#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct Values {
    scalar: f32,
    tint: acacia_core::Color,
    hdr: acacia_core::Vector4,
    vector: acacia_core::Vector3,
}

#[test]
fn float_and_color_animate_bound_fields_and_color_takes_only_rgba() {
    use crate::TweenBinding;
    use acacia_core::{Color, Vector3, Vector4};
    use std::mem::offset_of;
    let mut world = world(4);
    world.register_component::<Values>("Values");
    let scalar = TweenBinding::register_native(
        &mut world,
        "scalar",
        offset_of!(Values, scalar) as u32,
        |values: &Values| values.scalar,
        |values: &mut Values, value| values.scalar = value,
    )
    .unwrap();
    let tint = TweenBinding::register_native(
        &mut world,
        "tint",
        offset_of!(Values, tint) as u32,
        |values: &Values| values.tint,
        |values: &mut Values, value| values.tint = value,
    )
    .unwrap();
    let hdr = TweenBinding::register_native(
        &mut world,
        "hdr",
        offset_of!(Values, hdr) as u32,
        |values: &Values| values.hdr,
        |values: &mut Values, value| values.hdr = value,
    )
    .unwrap();
    let vector = TweenBinding::register_native(
        &mut world,
        "vector",
        offset_of!(Values, vector) as u32,
        |values: &Values| values.vector,
        |values: &mut Values, value| values.vector = value,
    )
    .unwrap();
    let entity = world.spawn();
    world.add_component(
        entity,
        Values {
            scalar: 0.,
            tint: Color::new(0., 0., 0., 0.),
            hdr: Vector4::ZERO,
            vector: Vector3::ZERO,
        },
    );
    let settings = TweenSettings::default();
    let mut service = tween(&mut world);
    service.float(entity, scalar, 8., 1., settings.clone()).unwrap();
    service
        .color(entity, tint, Color::new(1., 1., 1., 1.), 1., settings.clone())
        .unwrap();
    service
        .color(entity, hdr, Vector4::splat(4.), 1., settings.clone())
        .unwrap();
    assert_eq!(
        service.color(entity, vector, Vector3::ONE, 1., settings).err(),
        Some(TweenError::TypeMismatch)
    );
    assert_eq!(service.active_count(), 3);
    step(&mut world, 0.5);
    let values = world.get_component::<Values>(entity).unwrap();
    assert_eq!(values.scalar, 4.);
    assert_eq!(values.hdr, Vector4::splat(2.));
    assert_eq!(
        values.tint,
        acacia_value::blend_color(Color::new(0., 0., 0., 0.), Color::new(1., 1., 1., 1.), 0.5)
    );
}

#[cfg(feature = "dimension-3d")]
mod transforms {
    use super::*;
    use acacia_core::engine::ToGlam;
    use acacia_core::{Quaternion, Vector3};
    use acacia_ecs::transform3d::Transform3D;

    fn spawn(world: &mut World) -> acacia_core::Entity {
        let entity = world.spawn();
        world.add_component(entity, Transform3D::identity());
        entity
    }

    #[test]
    fn transform_starts_write_once_admitted() {
        let mut world = world(8);
        world.register_component::<Transform3D>("Transform");
        let entity = spawn(&mut world);
        let settings = TweenSettings::default();
        let mut service = tween(&mut world);
        service
            .position(entity, Vector3::UNIT_X * 4., 1., settings.clone())
            .unwrap();
        service
            .rotation(
                entity,
                Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 1.),
                1.,
                settings.clone(),
            )
            .unwrap();
        service.scale(entity, Vector3::splat(3.), 1., settings).unwrap();
        assert_eq!(service.active_count(), 3);
        step(&mut world, 0.5);
        let transform = world.get_component::<Transform3D>(entity).unwrap();
        assert_eq!(transform.local_position(), Vector3::UNIT_X * 2.);
        assert_eq!(transform.local_scale(), Vector3::splat(2.));
        assert!(
            transform
                .local_rotation()
                .to_glam()
                .angle_between(Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 0.5).to_glam())
                < 1e-4
        );
    }

    #[test]
    fn uniform_scale_moves_every_axis() {
        let mut world = world(4);
        world.register_component::<Transform3D>("Transform");
        let entity = spawn(&mut world);
        tween(&mut world)
            .uniform_scale(entity, 3., 1., TweenSettings::default())
            .unwrap();
        step(&mut world, 1.);
        let transform = world.get_component::<Transform3D>(entity).unwrap();
        assert_eq!(transform.local_scale(), Vector3::splat(3.));
    }

    #[test]
    fn a_start_on_a_despawned_entity_never_plays() {
        let mut world = world(4);
        world.register_component::<Transform3D>("Transform");
        let entity = spawn(&mut world);
        let handle = tween(&mut world)
            .position(entity, Vector3::UNIT_X, 1., TweenSettings::default())
            .unwrap();
        world.despawn(entity);
        step(&mut world, 0.);
        assert!(!active(&world, handle));
        assert_eq!(world.resource::<Tween>().active_count(), 0);
    }

    #[test]
    fn kill_all_reaches_starts_asked_for_before_it_and_spares_later_ones() {
        let mut world = world(8);
        world.register_component::<Transform3D>("Transform");
        let entity = spawn(&mut world);
        let other = spawn(&mut world);
        let mut service = tween(&mut world);
        let before = service
            .position(entity, Vector3::UNIT_X, 1., TweenSettings::default())
            .unwrap();
        let elsewhere = service
            .position(other, Vector3::UNIT_X, 1., TweenSettings::default())
            .unwrap();
        service.kill_all(entity).unwrap();
        let after = service
            .scale(entity, Vector3::splat(2.), 1., TweenSettings::default())
            .unwrap();
        step(&mut world, 0.);
        assert!(!active(&world, before));
        assert!(active(&world, elsewhere));
        assert!(active(&world, after));
    }
}

use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world_ptr;
use glam::Vec3;

#[test]
fn death_event_drain_copies_front_buffer_once_per_frame() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent>();
    world.insert_resource(TimeResource {
        frame_count: 7,
        ..Default::default()
    });
    world.send_event(ParticleDeathEvent {
        position: Vec3::new(1.0, 2.0, 3.0),
        velocity: Vec3::new(4.0, 5.0, 6.0),
        lifetime: 0.5,
    });
    world.swap_events();

    let _guard = enter_world_ptr(&mut world as *mut World).expect("world pointer");
    let mut out = [FfiParticleDeathEvent::default(); 1];
    let copied = unsafe { acacia_particle_death_events_read(out.as_mut_ptr(), 1) };
    assert_eq!(copied, 1);
    assert_eq!(out[0].position.x, 1.0);
    assert_eq!(out[0].velocity.z, 6.0);
    assert_eq!(out[0].lifetime, 0.5);
    assert_eq!(
        unsafe { acacia_particle_death_events_read(out.as_mut_ptr(), 1) },
        0
    );
}

#[test]
fn death_event_drain_supports_chunked_reads() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent>();
    world.insert_resource(TimeResource {
        frame_count: 9,
        ..Default::default()
    });
    for index in 0..3 {
        world.send_event(ParticleDeathEvent {
            position: Vec3::new(index as f32, 0.0, 0.0),
            velocity: Vec3::ZERO,
            lifetime: 1.0,
        });
    }
    world.swap_events();

    let _guard = enter_world_ptr(&mut world as *mut World).expect("world pointer");
    let mut one = [FfiParticleDeathEvent::default(); 1];
    assert_eq!(
        unsafe { acacia_particle_death_events_read(one.as_mut_ptr(), 1) },
        1
    );
    assert_eq!(one[0].position.x, 0.0);
    assert_eq!(
        unsafe { acacia_particle_death_events_read(one.as_mut_ptr(), 1) },
        1
    );
    assert_eq!(one[0].position.x, 1.0);
    assert_eq!(
        unsafe { acacia_particle_death_events_read(one.as_mut_ptr(), 1) },
        1
    );
    assert_eq!(one[0].position.x, 2.0);
    assert_eq!(
        unsafe { acacia_particle_death_events_read(one.as_mut_ptr(), 1) },
        0
    );
}

#[test]
fn death_event_drain_reopens_when_frame_changes() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent>();
    world.insert_resource(TimeResource {
        frame_count: 1,
        ..Default::default()
    });
    world.send_event(ParticleDeathEvent {
        position: Vec3::new(3.0, 0.0, 0.0),
        velocity: Vec3::ZERO,
        lifetime: 2.0,
    });
    world.swap_events();

    let _guard = enter_world_ptr(&mut world as *mut World).expect("world pointer");
    let mut out = [FfiParticleDeathEvent::default(); 1];
    assert_eq!(
        unsafe { acacia_particle_death_events_read(out.as_mut_ptr(), 1) },
        1
    );
    drop(_guard);

    world.resource_mut::<TimeResource>().frame_count = 2;
    world.send_event(ParticleDeathEvent {
        position: Vec3::new(4.0, 0.0, 0.0),
        velocity: Vec3::ZERO,
        lifetime: 2.0,
    });
    world.swap_events();

    let _guard = enter_world_ptr(&mut world as *mut World).expect("world pointer");
    assert_eq!(
        unsafe { acacia_particle_death_events_read(out.as_mut_ptr(), 1) },
        1
    );
    assert_eq!(out[0].position.x, 4.0);
}

#[test]
fn collision_event_drain_copies_front_buffer_once_per_frame() {
    let mut world = World::new();
    world.register_event::<ParticleCollisionEvent>();
    world.insert_resource(TimeResource {
        frame_count: 11,
        ..Default::default()
    });
    world.send_event(ParticleCollisionEvent {
        position: Vec3::new(1.0, 2.0, 3.0),
        normal: Vec3::Y,
        collided: Some(acacia_core::Entity::new(2, 3)),
    });
    world.swap_events();

    let _guard = enter_world_ptr(&mut world as *mut World).expect("world pointer");
    let mut out = [FfiParticleCollisionEvent::default(); 1];
    let copied = unsafe { acacia_particle_collision_events_read(out.as_mut_ptr(), 1) };
    assert_eq!(copied, 1);
    assert_eq!(out[0].position.x, 1.0);
    assert_eq!(out[0].normal.y, 1.0);
    assert_eq!(
        out[0].collided_entity,
        FfiEntity::from(acacia_core::Entity::new(2, 3))
    );
    assert_eq!(
        unsafe { acacia_particle_collision_events_read(out.as_mut_ptr(), 1) },
        0
    );
}

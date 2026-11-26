use acacia_ecs::World;
use acacia_particles3d::{
    ParticleCollisionEvent3D, ParticleDeathEvent3D, ParticleSystemFinishedEvent3D,
};
use acacia_particles3d_ffi::{
    acacia_particle_collision3d_events_read, acacia_particle_death3d_events_read,
    acacia_particle_finished3d_events_read,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{
    FfiEntity, FfiParticleCollisionEvent, FfiParticleDeathEvent, FfiParticleSystemFinishedEvent,
};
use acacia_vfx::ParticleDimension;
use glam::Vec3;

const ORIGIN: Vec3 = Vec3::ZERO;

fn no_death() -> FfiParticleDeathEvent {
    FfiParticleDeathEvent {
        emitter: FfiEntity(0),
        position: ORIGIN,
        velocity: ORIGIN,
        lifetime: 0.0,
        dimension: 0,
    }
}

fn read_deaths(out: &mut [FfiParticleDeathEvent]) -> i32 {
    // SAFETY: `out` is `out.len()` writable records.
    unsafe { acacia_particle_death3d_events_read(out.as_mut_ptr(), out.len() as i32) }
}

fn read_collisions(out: &mut [FfiParticleCollisionEvent]) -> i32 {
    // SAFETY: `out` is `out.len()` writable records.
    unsafe { acacia_particle_collision3d_events_read(out.as_mut_ptr(), out.len() as i32) }
}

fn read_finished(out: &mut [FfiParticleSystemFinishedEvent]) -> i32 {
    // SAFETY: `out` is `out.len()` writable records.
    unsafe { acacia_particle_finished3d_events_read(out.as_mut_ptr(), out.len() as i32) }
}

fn no_collision() -> FfiParticleCollisionEvent {
    FfiParticleCollisionEvent {
        emitter: FfiEntity(0),
        collided_entity: FfiEntity(0),
        position: ORIGIN,
        normal: ORIGIN,
        dimension: 0,
    }
}

#[test]
fn death_event_drain_copies_front_buffer_once_per_frame() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent3D>();
    world.insert_resource(TimeResource {
        frame_count: 7,
        ..Default::default()
    });
    let mut event = ParticleDeathEvent3D::new(
        acacia_core::Entity::PLACEHOLDER,
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 5.0, 6.0),
        0.5,
    );
    event.emitter = acacia_core::Entity::new(5, 1);
    world.send_event(event);
    world.swap_events();

    enter_world(&mut world, |_| {
        assert_eq!(
            read_deaths(&mut []),
            1,
            "a zero-capacity read counts without consuming"
        );
        let mut out = [no_death(); 1];
        let copied = read_deaths(&mut out);
        assert_eq!(copied, 1);
        assert_eq!(
            out[0].emitter,
            FfiEntity::from(acacia_core::Entity::new(5, 1))
        );
        assert_eq!(out[0].dimension, 2, "3D");
        assert_eq!(out[0].position.x, 1.0);
        assert_eq!(out[0].velocity.z, 6.0);
        assert_eq!(out[0].lifetime, 0.5);
        assert_eq!(read_deaths(&mut out), 0);
    })
    .expect("no world is bound");
}

#[test]
fn death_event_drain_supports_chunked_reads() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent3D>();
    world.insert_resource(TimeResource {
        frame_count: 9,
        ..Default::default()
    });
    for index in 0..3 {
        world.send_event(ParticleDeathEvent3D::new(
            acacia_core::Entity::PLACEHOLDER,
            Vec3::new(index as f32, 0.0, 0.0),
            Vec3::ZERO,
            1.0,
        ));
    }
    world.swap_events();

    enter_world(&mut world, |_| {
        let mut one = [no_death(); 1];
        assert_eq!(read_deaths(&mut one), 1);
        assert_eq!(one[0].position.x, 0.0);
        assert_eq!(read_deaths(&mut one), 1);
        assert_eq!(one[0].position.x, 1.0);
        assert_eq!(read_deaths(&mut one), 1);
        assert_eq!(one[0].position.x, 2.0);
        assert_eq!(read_deaths(&mut one), 0);
    })
    .expect("no world is bound");
}

#[test]
fn death_event_drain_reopens_when_frame_changes() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent3D>();
    world.insert_resource(TimeResource {
        frame_count: 1,
        ..Default::default()
    });
    world.send_event(ParticleDeathEvent3D::new(
        acacia_core::Entity::PLACEHOLDER,
        Vec3::new(3.0, 0.0, 0.0),
        Vec3::ZERO,
        2.0,
    ));
    world.swap_events();

    let mut out = enter_world(&mut world, |_| {
        let mut out = [no_death(); 1];
        assert_eq!(read_deaths(&mut out), 1);
        out
    })
    .expect("no world is bound");

    world.resource_mut::<TimeResource>().frame_count = 2;
    world.send_event(ParticleDeathEvent3D::new(
        acacia_core::Entity::PLACEHOLDER,
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::ZERO,
        2.0,
    ));
    world.swap_events();

    enter_world(&mut world, |_| {
        assert_eq!(read_deaths(&mut out), 1);
        assert_eq!(out[0].position.x, 4.0);
    })
    .expect("no world is bound");
}

#[test]
fn collision_event_drain_copies_front_buffer_once_per_frame() {
    let mut world = World::new();
    world.register_event::<ParticleCollisionEvent3D>();
    world.insert_resource(TimeResource {
        frame_count: 11,
        ..Default::default()
    });
    world.send_event(ParticleCollisionEvent3D::new(
        acacia_core::Entity::PLACEHOLDER,
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::Y,
        Some(acacia_core::Entity::new(2, 3)),
    ));
    world.swap_events();

    enter_world(&mut world, |_| {
        let mut out = [no_collision(); 1];
        let copied = read_collisions(&mut out);
        assert_eq!(copied, 1);
        assert_eq!(out[0].position.x, 1.0);
        assert_eq!(out[0].normal.y, 1.0);
        assert_eq!(out[0].dimension, 2, "3D");
        assert_eq!(
            out[0].collided_entity,
            FfiEntity::from(acacia_core::Entity::new(2, 3))
        );
        assert_eq!(read_collisions(&mut out), 0);
    })
    .expect("no world is bound");
}

#[test]
fn finished_event_drain_names_the_system() {
    let mut world = World::new();
    world.register_event::<ParticleSystemFinishedEvent3D>();
    world.register_event::<acacia_vfx::ParticleSystemFinishedEvent>();
    world.insert_resource(TimeResource {
        frame_count: 3,
        ..Default::default()
    });
    let emitter = acacia_core::Entity::new(8, 2);
    world.send_event(ParticleSystemFinishedEvent3D::new(emitter));
    world.send_event(acacia_vfx::unstable::finished_event(
        emitter,
        ParticleDimension::D2,
    ));
    world.swap_events();

    enter_world(&mut world, |_| {
        let none = FfiParticleSystemFinishedEvent {
            emitter: FfiEntity(0),
            dimension: 0,
        };
        let mut out = [none; 4];
        assert_eq!(
            read_finished(&mut out),
            1,
            "the 2D system's event is not read"
        );
        assert_eq!(out[0].emitter, FfiEntity::from(emitter));
        assert_eq!(out[0].dimension, 2);
        // SAFETY: `out` is four writable records; the export rejects the length first.
        let refused = unsafe { acacia_particle_finished3d_events_read(out.as_mut_ptr(), -1) };
        assert_eq!(refused, -1, "a negative capacity is refused");
        assert_eq!(peek_last_error(), "out_events: negative length -1");
    })
    .expect("no world is bound");
}

#[test]
fn event_reads_reject_a_null_buffer_with_a_capacity() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent3D>();
    world.send_event(ParticleDeathEvent3D::new(
        acacia_core::Entity::PLACEHOLDER,
        Vec3::ZERO,
        Vec3::ZERO,
        1.0,
    ));
    world.swap_events();

    enter_world(&mut world, |_| {
        // SAFETY: a null buffer is rejected before anything is written.
        let refused = unsafe { acacia_particle_death3d_events_read(std::ptr::null_mut(), 2) };
        assert_eq!(refused, -1);
        assert_eq!(peek_last_error(), "out_events: null pointer with length 2");
        // SAFETY: a null buffer with zero capacity is a count query and is never touched.
        let unread = unsafe { acacia_particle_death3d_events_read(std::ptr::null_mut(), 0) };
        assert_eq!(unread, 1, "the refused read consumed nothing");
    })
    .expect("no world is bound");
}

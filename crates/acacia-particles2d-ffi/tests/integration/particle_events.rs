use acacia_ecs::World;
use acacia_particles2d::{ParticleDeathEvent2D, ParticleSystemFinishedEvent2D};
use acacia_particles2d_ffi::{
    acacia_particle_death2d_events_read, acacia_particle_finished2d_events_read,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{FfiEntity, FfiParticleDeathEvent, FfiParticleSystemFinishedEvent};
#[derive(Clone)]
struct OtherFinishedEvent;
impl acacia_ecs::Event for OtherFinishedEvent {}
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
    unsafe { acacia_particle_death2d_events_read(out.as_mut_ptr(), out.len() as i32) }
}

fn read_finished(out: &mut [FfiParticleSystemFinishedEvent]) -> i32 {
    // SAFETY: `out` is `out.len()` writable records.
    unsafe { acacia_particle_finished2d_events_read(out.as_mut_ptr(), out.len() as i32) }
}

#[test]
fn death_event_drain_copies_front_buffer_once_per_frame() {
    let mut world = World::new();
    world.register_event::<ParticleDeathEvent2D>();
    world.insert_resource(TimeResource {
        frame_count: 7,
        ..Default::default()
    });
    let event = ParticleDeathEvent2D::new(
        acacia_core::Entity::new(5, 1),
        glam::Vec2::new(1.0, 2.0),
        glam::Vec2::new(4.0, 5.0),
        0.5,
    );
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
        assert_eq!(out[0].dimension, 1, "2D");
        assert_eq!(out[0].position.x, 1.0);
        assert_eq!(out[0].velocity.y, 5.0);
        assert_eq!(out[0].velocity.z, 0.0);
        assert_eq!(out[0].lifetime, 0.5);
        assert_eq!(read_deaths(&mut out), 0);
    })
    .expect("no world is bound");
}

#[test]
fn finished_event_drain_names_the_system() {
    let mut world = World::new();
    world.register_event::<ParticleSystemFinishedEvent2D>();
    world.register_event::<OtherFinishedEvent>();
    world.insert_resource(TimeResource {
        frame_count: 3,
        ..Default::default()
    });
    let emitter = acacia_core::Entity::new(8, 2);
    world.send_event(OtherFinishedEvent);
    world.send_event(ParticleSystemFinishedEvent2D::new(emitter));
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
            "unrelated event types are not read"
        );
        assert_eq!(out[0].emitter, FfiEntity::from(emitter));
        assert_eq!(out[0].dimension, 1);
        // SAFETY: `out` is four writable records; the export rejects the length first.
        let refused = unsafe { acacia_particle_finished2d_events_read(out.as_mut_ptr(), -1) };
        assert_eq!(refused, -1, "a negative capacity is refused");
        assert_eq!(peek_last_error(), "out_events: negative length -1");
    })
    .expect("no world is bound");
}

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_events::{
    DRAIN_FLAG_ADVANCE_CURSOR, EngineEventQueue, EventBlock, EventId, FfiEngineEvent, FfiEngineEventBatchInfo,
};
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::events::acacia_events_drain;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_vfx::ParticleDimension;
use acacia_vfx::engine::component_kit::{publish_death_to_engine_queue, publish_finished_to_engine_queue};

fn drain_particles() -> Vec<FfiEngineEvent> {
    let mut out = [FfiEngineEvent::default(); 16];
    let mut info = FfiEngineEventBatchInfo::default();
    // SAFETY: `out` has 16 writable `FfiEngineEvent` slots.
    let status = unsafe {
        acacia_events_drain(
            EventBlock::PARTICLES_MASK,
            0,
            0,
            DRAIN_FLAG_ADVANCE_CURSOR,
            out.as_mut_ptr(),
            out.len() as i32,
            std::ptr::null_mut(),
            0,
            Out::from(&mut info),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    out[..info.read_count as usize].to_vec()
}

#[test]
fn death_event_drain_copies_engine_queue_once_per_frame() {
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    publish_death_to_engine_queue(
        &mut queue,
        ParticleDimension::D2,
        Entity::new(5, 1),
        acacia_core::Vector3::new(1.0, 2.0, 0.0),
        acacia_core::Vector3::new(4.0, 5.0, 0.0),
        0.5,
    );
    world.insert_resource(queue);

    enter_world(&mut world, |_| {
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: zero-capacity probe counts without advancing or writing.
        let status = unsafe {
            acacia_events_drain(
                EventBlock::PARTICLES_MASK,
                0,
                0,
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut info),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(info.total_available, 1);

        let batch = drain_particles();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].event_id, EventId::PARTICLE_DEATH_2D.0);
        assert_eq!(batch[0].source_entity, acacia_events::entity_to_u64(Entity::new(5, 1)));
        assert_eq!(batch[0].f32_0, 1.0);
        assert_eq!(batch[0].f32_4, 5.0);
        assert_eq!(batch[0].f32_5, 0.0);
        assert_eq!(batch[0].f32_6, 0.5);
        assert!(drain_particles().is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn finished_event_drain_names_the_system_and_rejects_invalid_capacity() {
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    let emitter = Entity::new(8, 2);
    publish_finished_to_engine_queue(&mut queue, ParticleDimension::D2, emitter);
    world.insert_resource(queue);

    enter_world(&mut world, |_| {
        let mut out = [FfiEngineEvent::default(); 4];
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: `out` has 4 writable slots; negative capacity is rejected before touching it.
        let refused = unsafe {
            acacia_events_drain(
                EventBlock::PARTICLES_MASK,
                0,
                0,
                DRAIN_FLAG_ADVANCE_CURSOR,
                out.as_mut_ptr(),
                -1,
                std::ptr::null_mut(),
                0,
                Out::from(&mut info),
            )
        };
        assert_eq!(refused, StatusCode::InvalidArgument);
        assert!(!peek_last_error().is_empty());

        let batch = drain_particles();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].event_id, EventId::PARTICLE_FINISHED_2D.0);
        assert_eq!(batch[0].source_entity, acacia_events::entity_to_u64(emitter));
    })
    .expect("no world is bound");
}

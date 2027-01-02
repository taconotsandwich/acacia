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
use acacia_vfx::engine::component_kit::{
    publish_collision_to_engine_queue, publish_death_to_engine_queue, publish_finished_to_engine_queue,
};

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
fn death_collision_and_finished_events_cross_unified_queue_for_3d() {
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    let emitter = Entity::new(8, 2);
    let collider = Entity::new(2, 3);
    publish_death_to_engine_queue(
        &mut queue,
        ParticleDimension::D3,
        emitter,
        acacia_core::Vector3::new(3.0, 0.0, 0.0),
        acacia_core::Vector3::ZERO,
        2.0,
    );
    publish_collision_to_engine_queue(
        &mut queue,
        ParticleDimension::D3,
        Entity::PLACEHOLDER,
        acacia_core::Vector3::new(1.0, 2.0, 3.0),
        acacia_core::Vector3::UNIT_Y,
        Some(collider),
    );
    publish_finished_to_engine_queue(&mut queue, ParticleDimension::D3, emitter);
    world.insert_resource(queue);

    enter_world(&mut world, |_| {
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: null pointer with positive capacity is rejected before touching events.
        let refused = unsafe {
            acacia_events_drain(
                EventBlock::PARTICLES_MASK,
                0,
                0,
                DRAIN_FLAG_ADVANCE_CURSOR,
                std::ptr::null_mut(),
                2,
                std::ptr::null_mut(),
                0,
                Out::from(&mut info),
            )
        };
        assert_eq!(refused, StatusCode::InvalidArgument);
        assert!(!peek_last_error().is_empty());

        let batch = drain_particles();
        assert_eq!(batch.len(), 3);
        assert_eq!(batch[0].event_id, EventId::PARTICLE_DEATH_3D.0);
        assert_eq!(batch[0].f32_0, 3.0);
        assert_eq!(batch[0].f32_6, 2.0);
        assert_eq!(batch[1].event_id, EventId::PARTICLE_COLLISION_3D.0);
        assert_eq!(batch[1].f32_0, 1.0);
        assert_eq!(batch[1].f32_4, 1.0);
        assert_eq!(batch[1].target_entity, acacia_events::entity_to_u64(collider));
        assert_eq!(batch[2].event_id, EventId::PARTICLE_FINISHED_3D.0);
        assert_eq!(batch[2].source_entity, acacia_events::entity_to_u64(emitter));
        assert!(drain_particles().is_empty());
    })
    .expect("no world is bound");
}

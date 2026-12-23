//! Drain `PhysicsWorld3D`'s pending event buffers into the ECS event streams.
//! Runs at the end of `FixedUpdate` in its own system set
//! (`PhysicsPublishEvents3D`) so consumers using `EventReader<>` see events
//! after the physics step completes.

use acacia_core::PhysicsEventPhase;
use acacia_ecs::system::param::{EventWriter, Res, ResMut};
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase, ValueShape, entity_to_u64};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::events::{CollisionEvent3D, JointBrokenEvent3D, TriggerEvent3D};
use crate::resources::PhysicsWorld3D;

fn physics_phase_and_kind(kind: PhysicsEventPhase) -> (EventPhase, u32) {
    match kind {
        PhysicsEventPhase::Enter => (EventPhase::Start, 0),
        PhysicsEventPhase::Stay => (EventPhase::Update, 1),
        PhysicsEventPhase::Exit => (EventPhase::End, 2),
    }
}

fn push_collision_3d(queue: &mut EngineEventQueue, ev: &CollisionEvent3D) {
    let (phase, kind) = physics_phase_and_kind(ev.phase);
    let mut draft = EventDraft::new(EventId::PHYSICS3D_COLLISION, phase);
    draft.value_shape = Some(ValueShape::List);
    draft.source_entity = ev.entity_a;
    draft.target_entity = ev.entity_b;
    draft.u32_0 = kind;
    draft.u32_1 = ev.contacts().len() as u32;
    draft.f32_0 = ev.total_normal_impulse;
    draft.f32_1 = ev.total_tangent_impulse.x;
    draft.f32_2 = ev.total_tangent_impulse.y;
    draft.f32_3 = ev.total_tangent_impulse.z;
    draft.f32_4 = ev.relative_velocity.x;
    draft.f32_5 = ev.relative_velocity.y;
    draft.f32_6 = ev.relative_velocity.z;
    if ev.contacts().is_empty() {
        queue.push(draft);
        return;
    }
    queue.push_with_arena(draft, |arena| {
        for c in ev.contacts() {
            if !(arena.write_f32(c.position.x)
                && arena.write_f32(c.position.y)
                && arena.write_f32(c.position.z)
                && arena.write_f32(c.normal.x)
                && arena.write_f32(c.normal.y)
                && arena.write_f32(c.normal.z)
                && arena.write_f32(c.penetration)
                && arena.write_f32(c.normal_impulse))
            {
                return false;
            }
        }
        true
    });
}

fn push_trigger_3d(queue: &mut EngineEventQueue, ev: &TriggerEvent3D) {
    let (phase, kind) = physics_phase_and_kind(ev.phase);
    let mut draft = EventDraft::new(EventId::PHYSICS3D_TRIGGER, phase);
    draft.value_shape = Some(ValueShape::List);
    draft.source_entity = ev.entity_a;
    draft.target_entity = ev.entity_b;
    draft.u32_0 = kind;
    queue.push(draft);
}

fn push_joint_broken_3d(queue: &mut EngineEventQueue, ev: &JointBrokenEvent3D) {
    let mut draft = EventDraft::new(EventId::PHYSICS3D_JOINT_BROKEN, EventPhase::End);
    draft.value_shape = Some(ValueShape::List);
    draft.source_entity = ev.joint_entity;
    draft.target_entity = ev.body_a;
    draft.u64_aux = entity_to_u64(ev.body_b);
    draft.f32_0 = ev.breaking_force;
    draft.f32_1 = ev.breaking_torque;
    queue.push(draft);
}

pub fn physics_publish_events_3d(
    mut physics_world: ResMut<PhysicsWorld3D>,
    mut collision_writer: EventWriter<CollisionEvent3D>,
    mut trigger_writer: EventWriter<TriggerEvent3D>,
    mut joint_broken_writer: EventWriter<JointBrokenEvent3D>,
    mut engine_events: Option<ResMut<EngineEventQueue>>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim3, PhysicsPhase::Publish);
    for ev in physics_world.drain_collision_events() {
        if let Some(queue) = engine_events.as_deref_mut() {
            push_collision_3d(queue, &ev);
        }
        collision_writer.send(ev);
    }
    for ev in physics_world.drain_trigger_events() {
        if let Some(queue) = engine_events.as_deref_mut() {
            push_trigger_3d(queue, &ev);
        }
        trigger_writer.send(ev);
    }
    for ev in physics_world.drain_joint_broken_events() {
        if let Some(queue) = engine_events.as_deref_mut() {
            push_joint_broken_3d(queue, &ev);
        }
        joint_broken_writer.send(ev);
    }
}

#[cfg(test)]
#[path = "../tests/systems/publish/mod.rs"]
mod tests;

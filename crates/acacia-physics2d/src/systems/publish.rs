//! Drain `PhysicsWorld2D::pending_*_events` into the ECS event streams.
//! Runs at the end of `FixedUpdate` in its own system set
//! (`PhysicsPublishEvents2D`) so consumers using `EventReader<>` see events
//! after the physics step completes.

use acacia_core::PhysicsEventPhase;
use acacia_ecs::World;
use acacia_ecs::system::param::{EventWriter, Res, ResMut};
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase, ValueShape, entity_to_u64};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::events::{CollisionEvent2D, JointBrokenEvent2D, TriggerEvent2D};
use crate::resources::PhysicsWorlds2D;

fn physics_phase_and_kind(kind: PhysicsEventPhase) -> (EventPhase, u32) {
    match kind {
        PhysicsEventPhase::Enter => (EventPhase::Start, 0),
        PhysicsEventPhase::Stay => (EventPhase::Update, 1),
        PhysicsEventPhase::Exit => (EventPhase::End, 2),
    }
}

fn push_collision_2d(queue: &mut EngineEventQueue, ev: &CollisionEvent2D) {
    let (phase, kind) = physics_phase_and_kind(ev.phase);
    let mut draft = EventDraft::new(EventId::PHYSICS2D_COLLISION, phase);
    draft.value_shape = Some(ValueShape::List);
    draft.source_entity = ev.entity_a;
    draft.target_entity = ev.entity_b;
    draft.u32_0 = kind;
    draft.u32_1 = ev.contacts().len() as u32;
    draft.f32_0 = ev.total_normal_impulse;
    draft.f32_1 = ev.total_tangent_impulse;
    draft.f32_2 = ev.relative_velocity.x;
    draft.f32_3 = ev.relative_velocity.y;
    if ev.contacts().is_empty() {
        queue.push(draft);
        return;
    }
    queue.push_with_arena(draft, |arena| {
        for c in ev.contacts() {
            if !(arena.write_f32(c.position.x)
                && arena.write_f32(c.position.y)
                && arena.write_f32(c.normal.x)
                && arena.write_f32(c.normal.y)
                && arena.write_f32(c.penetration)
                && arena.write_f32(c.normal_impulse))
            {
                return false;
            }
        }
        true
    });
}

fn push_trigger_2d(queue: &mut EngineEventQueue, ev: &TriggerEvent2D) {
    let (phase, kind) = physics_phase_and_kind(ev.phase);
    let mut draft = EventDraft::new(EventId::PHYSICS2D_TRIGGER, phase);
    draft.value_shape = Some(ValueShape::List);
    draft.source_entity = ev.entity_a;
    draft.target_entity = ev.entity_b;
    draft.u32_0 = kind;
    queue.push(draft);
}

fn push_joint_break_2d(queue: &mut EngineEventQueue, ev: &JointBrokenEvent2D) {
    let mut draft = EventDraft::new(EventId::PHYSICS2D_JOINT_BROKEN, EventPhase::End);
    draft.value_shape = Some(ValueShape::List);
    draft.source_entity = ev.joint_entity;
    draft.target_entity = ev.body_a;
    draft.u64_aux = entity_to_u64(ev.body_b);
    draft.f32_0 = ev.breaking_force;
    draft.f32_1 = ev.breaking_torque;
    queue.push(draft);
}

pub fn physics_publish_events_2d(
    mut worlds: ResMut<PhysicsWorlds2D>,
    mut collision_writer: EventWriter<CollisionEvent2D>,
    mut trigger_writer: EventWriter<TriggerEvent2D>,
    mut joint_break_writer: EventWriter<JointBrokenEvent2D>,
    mut engine_events: Option<ResMut<EngineEventQueue>>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim2, PhysicsPhase::Publish);
    for (_, w) in worlds.iter_mut() {
        for ev in w.drain_collision_events_iter() {
            if let Some(queue) = engine_events.as_deref_mut() {
                push_collision_2d(queue, &ev);
            }
            collision_writer.send(ev);
        }
        for ev in w.drain_trigger_events_iter() {
            if let Some(queue) = engine_events.as_deref_mut() {
                push_trigger_2d(queue, &ev);
            }
            trigger_writer.send(ev);
        }
        for ev in w.drain_joint_broken_events_iter() {
            if let Some(queue) = engine_events.as_deref_mut() {
                push_joint_break_2d(queue, &ev);
            }
            joint_break_writer.send(ev);
        }
    }
}

/// `&mut World` variant for `App::physics_2d_simulate(dt)`. Drains every
/// world's pending events and publishes via `World::send_event`. Without
/// this, Script-mode users would never see events reach `EventReader<>`.
pub fn publish_2d_exclusive(world: &mut World) {
    let collision_events: Vec<CollisionEvent2D> = {
        let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
        worlds
            .iter_mut()
            .flat_map(|(_, w)| w.drain_collision_events().into_iter())
            .collect()
    };
    let trigger_events: Vec<TriggerEvent2D> = {
        let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
        worlds
            .iter_mut()
            .flat_map(|(_, w)| w.drain_trigger_events().into_iter())
            .collect()
    };
    let joint_break_events: Vec<JointBrokenEvent2D> = {
        let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
        worlds
            .iter_mut()
            .flat_map(|(_, w)| w.drain_joint_broken_events().into_iter())
            .collect()
    };
    if let Some(mut queue) = world.get_resource_mut::<EngineEventQueue>() {
        for ev in &collision_events {
            push_collision_2d(&mut queue, ev);
        }
        for ev in &trigger_events {
            push_trigger_2d(&mut queue, ev);
        }
        for ev in &joint_break_events {
            push_joint_break_2d(&mut queue, ev);
        }
    }
    for ev in collision_events {
        world.send_event(ev);
    }
    for ev in trigger_events {
        world.send_event(ev);
    }
    for ev in joint_break_events {
        world.send_event(ev);
    }
}

#[cfg(test)]
#[path = "../tests/systems/publish/mod.rs"]
mod tests;

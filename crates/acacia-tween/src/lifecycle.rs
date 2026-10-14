use acacia_core::Entity;
use acacia_ecs::{event::Event, world::World};

use crate::completion::{
    CompletionQueueFfi, CompletionTable, TweenCompleted, TweenCompletedFfiEntry,
};
use crate::pool::{TweenId, TweenPool};

/// The reason a playback relinquished its target and callback ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TweenOutcome {
    Completed,
    Killed,
    Canceled,
    Replaced,
    TargetDestroyed,
    BindingInvalidated,
    SessionReset,
}

#[derive(Clone, Copy, Debug)]
pub struct TweenTerminated {
    pub tween_id: TweenId,
    pub entity: Entity,
    pub outcome: TweenOutcome,
}

impl Event for TweenTerminated {}

pub(crate) fn reset(world: &mut World) {
    if let Some(mut pool) = world.remove_resource::<TweenPool>() {
        let ids: Vec<_> = pool.iter_live_mut().map(|(id, _)| id).collect();
        for id in ids {
            retire(world, &mut pool, id, TweenOutcome::SessionReset);
        }
        world.insert_resource(pool);
    }
    // Pending completions belong to the ending session, including ones that
    // retired before reset. Keep their release records for the managed owner.
    if let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() {
        for record in &mut queue.pending {
            record.invoke = if matches!(record.invoke, 3 | 4) { 3 } else { 0 };
        }
    }
}

pub(crate) fn invalid_target_outcome(world: &World, entity: Entity) -> TweenOutcome {
    if world.is_alive(entity) {
        TweenOutcome::BindingInvalidated
    } else {
        TweenOutcome::TargetDestroyed
    }
}

/// Remove both the slot and its reservation exactly once. Managed callbacks
/// receive either an invocation or a release record through the same queue.
pub(crate) fn retire(
    world: &mut World,
    pool: &mut TweenPool,
    id: TweenId,
    outcome: TweenOutcome,
) -> bool {
    let Some(tween) = pool.get(id).copied() else {
        return false;
    };
    let callback_id = world
        .get_resource_mut::<CompletionTable>()
        .and_then(|table| table.take(tween.completion))
        .unwrap_or(0);
    if callback_id != 0 {
        release_or_invoke(
            world,
            id,
            tween.entity,
            callback_id,
            outcome == TweenOutcome::Completed,
        );
    }
    if outcome == TweenOutcome::Completed {
        world.register_event::<TweenCompleted>();
        world.send_event(TweenCompleted {
            tween_id: id,
            entity: tween.entity,
            callback_id,
        });
    }
    world.register_event::<TweenTerminated>();
    world.send_event(TweenTerminated {
        tween_id: id,
        entity: tween.entity,
        outcome,
    });
    pool.free(id)
}

pub(crate) fn release_or_invoke(
    world: &mut World,
    id: TweenId,
    entity: Entity,
    callback_id: u64,
    invoke: bool,
) {
    if let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() {
        queue.pending.push_back(TweenCompletedFfiEntry {
            tween_id_index: id.index,
            tween_id_generation: id.generation,
            entity_bits: (entity.generation() as u64) << 32 | entity.index() as u64,
            callback_id,
            invoke: u8::from(invoke),
        });
    }
}

//! TweenSystem tick and exclusive-system entry point (see spec 7f §4.11).

use acacia_core::Entity;
use acacia_ecs::world::World;
use smallvec::SmallVec;

use crate::completion::{
    CompletionQueueFfi, CompletionTable, TweenCompleted, TweenCompletedFfiEntry,
};
use crate::pool::{LoopMode, TweenId, TweenPool, TweenState, TweenValue};
use crate::property::{write_interpolated_value, TweenProperty};

/// Per-tween work item produced inside the pool iterator and consumed after
/// the iterator is dropped, when we are free to re-borrow `world` mutably.
struct WriteRecord {
    id: TweenId,
    entity: Entity,
    property: TweenProperty,
    value_from: TweenValue,
    value_to: TweenValue,
    t: f32,
    /// Completion-table index when the iteration boundary was crossed and the
    /// tween should be freed, or `None` if the tween keeps running. `Some(u32::MAX)`
    /// means free without firing a callback (used for dead-entity reap).
    free: Option<u32>,
}

/// Tick the tween system by `delta_time` seconds. This is the testable core
/// that test code calls directly without spinning up an [`App`].
///
/// Algorithm follows spec 7f §4.11: advance elapsed time, skip paused tweens,
/// honor delay, clamp `t` to `[0, 1]`, apply easing, flip direction on odd
/// ping-pong iterations, write into the target component, and reap completed
/// or dead-entity slots after the iteration loop.
pub fn tween_system_tick(world: &mut World, delta_time: f32) {
    // Profiler scope spec 7f §8.4. The guard wraps the entire tick body,
    // including the resource-restore at the end, so the timeline captures
    // total wall time per tick.
    #[cfg(feature = "profiler")]
    let _tick_guard = acacia_profiler::scope::ScopeGuard::new("tween_system");

    // Take the pool out so we can hand `&mut World` to write_interpolated_value
    // without aliasing with the pool iterator's borrow.
    let mut pool = world
        .remove_resource::<TweenPool>()
        .unwrap_or_else(|| TweenPool::new(0));

    let mut work: SmallVec<[WriteRecord; 32]> = SmallVec::new();

    for (id, tween) in pool.iter_live_mut() {
        if tween.state == TweenState::Paused {
            continue;
        }

        tween.elapsed += delta_time;

        if tween.elapsed < tween.delay {
            // Still in delay phase; surface state for debug observers.
            tween.state = TweenState::Delayed;
            continue;
        }

        // Delay finished; restore Active for debug visibility.
        if tween.state == TweenState::Delayed {
            tween.state = TweenState::Active;
        }

        let raw_t = if tween.duration > 0.0 {
            (tween.elapsed - tween.delay) / tween.duration
        } else {
            1.0
        };
        let clamped_t = raw_t.clamp(0.0, 1.0);
        let eased_t = (tween.ease_fn)(clamped_t);
        let final_t =
            if matches!(tween.loop_mode, LoopMode::PingPong(_)) && tween.loop_count % 2 == 1 {
                1.0 - eased_t
            } else {
                eased_t
            };

        // Update iteration bookkeeping in-place; if the iteration finished,
        // queue the completion record. The actual `pool.free(id)` happens
        // after the iterator is dropped.
        let free = if raw_t >= 1.0 {
            match tween.loop_mode {
                LoopMode::Once => Some(tween.completion),
                LoopMode::Loop(n) => {
                    tween.loop_count += 1;
                    if n != 0 && tween.loop_count >= n {
                        Some(tween.completion)
                    } else {
                        tween.elapsed -= tween.duration;
                        None
                    }
                }
                LoopMode::PingPong(n) => {
                    tween.loop_count += 1;
                    if n != 0 && tween.loop_count >= n * 2 {
                        Some(tween.completion)
                    } else {
                        tween.elapsed -= tween.duration;
                        None
                    }
                }
            }
        } else {
            None
        };

        work.push(WriteRecord {
            id,
            entity: tween.entity,
            property: tween.property,
            value_from: tween.value_from,
            value_to: tween.value_to,
            t: final_t,
            free,
        });
    }

    // Collect completion records as we apply writes; dead entities convert
    // their `free` to `Some(u32::MAX)` and skip the callback.
    let mut completions: SmallVec<[(TweenId, u32, Entity); 32]> = SmallVec::new();
    for rec in work.drain(..) {
        let wrote = write_interpolated_value(
            world,
            rec.entity,
            &rec.property,
            &rec.value_from,
            &rec.value_to,
            rec.t,
        );
        if !wrote {
            // Spec §10.2 item 5: dead entity reap silently, no callback.
            completions.push((rec.id, u32::MAX, rec.entity));
            continue;
        }
        if let Some(callback_index) = rec.free {
            completions.push((rec.id, callback_index, rec.entity));
        }
    }

    // Capture the per-frame completion count before draining so the
    // profiler counter span below reflects the correct value. This counts
    // every freed slot, including silent dead-entity reaps.
    #[cfg(feature = "profiler")]
    let completed_this_frame = completions.len() as u32;

    let mut table = world
        .remove_resource::<CompletionTable>()
        .unwrap_or_else(|| CompletionTable::new(0));
    let mut ffi_queue = world.remove_resource::<CompletionQueueFfi>();

    for (id, completion_index, entity) in completions.drain(..) {
        if completion_index != u32::MAX {
            let callback_id = table.take(completion_index).unwrap_or(0);
            world.send_event(TweenCompleted {
                tween_id: id,
                entity,
                callback_id,
            });
            if let Some(queue) = ffi_queue.as_mut() {
                queue.pending.push(TweenCompletedFfiEntry {
                    tween_id_index: id.index,
                    tween_id_generation: id.generation,
                    entity_bits: (entity.generation() as u64) << 32 | entity.index() as u64,
                    callback_id,
                });
            }
        }
        pool.free(id);
    }

    // Emit pseudo-counters as zero-duration spans whose name carries the
    // count. acacia-profiler currently exposes only timing spans, so we
    // encode the value in the name until a real counter API lands. Spans
    // are emitted once per tick (never inside the iteration loop) and
    // always emit, even at zero, so the trace shows the current frame's
    // state. See spec 7f §8.4.
    #[cfg(feature = "profiler")]
    {
        let live = pool.live_count();
        acacia_profiler::scope::begin(&format!("tween_count={}", live));
        acacia_profiler::scope::end();
        acacia_profiler::scope::begin(&format!("tween_completions={}", completed_this_frame));
        acacia_profiler::scope::end();
    }

    world.insert_resource(table);
    if let Some(queue) = ffi_queue {
        world.insert_resource(queue);
    }
    world.insert_resource(pool);
}

/// Schedule-registered entry point. Reads `delta_secs()` from the
/// [`acacia_app::time::Time`] resource (defaults to `0.0` when missing) and
/// forwards to [`tween_system_tick`].
pub fn tween_system_exclusive(world: &mut World) {
    let delta = world
        .get_resource::<acacia_app::time::Time>()
        .map(|t| t.delta_secs())
        .unwrap_or(0.0);
    tween_system_tick(world, delta);
}

#[cfg(all(test, feature = "dimension-2d"))]
mod tests {
    use super::*;
    use crate::ease::EaseKind;
    use crate::pool::TweenData;
    use acacia_ecs::transform2d::LocalTransform2D;
    use glam::{Vec2, Vec3};

    /// A zero-duration tween run through the exclusive entry point exercises the
    /// `duration <= 0.0` branch (instant `t = 1.0`) and completes immediately.
    /// No `Time` resource is present, so the exclusive entry defaults delta to 0.
    #[test]
    fn zero_duration_tween_completes_via_exclusive_entry() {
        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let e = world.spawn();
        world.add_component(
            e,
            LocalTransform2D {
                position: Vec2::ZERO,
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        let mut pool = TweenPool::new(4);
        pool.alloc(TweenData {
            entity: e,
            property: TweenProperty::Position,
            value_from: TweenValue {
                vec3_val: Vec3::ZERO,
            },
            value_to: TweenValue {
                vec3_val: Vec3::new(1.0, 2.0, 0.0),
            },
            elapsed: 0.0,
            duration: 0.0,
            ease_fn: EaseKind::Linear.func(),
            ease_kind: EaseKind::Linear,
            loop_mode: LoopMode::Once,
            loop_count: 0,
            delay: 0.0,
            completion: u32::MAX,
            state: TweenState::Active,
        });
        world.insert_resource(pool);

        tween_system_exclusive(&mut world);

        // The zero-duration tween jumped to t = 1.0, wrote, and was freed.
        let pool = world.get_resource::<TweenPool>().unwrap();
        assert_eq!(pool.live_count(), 0);
        let lt = world.get_component::<LocalTransform2D>(e).unwrap();
        assert!((lt.position.x - 1.0).abs() < 1e-6);
    }
}

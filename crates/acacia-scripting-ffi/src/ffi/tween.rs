//! FFI surface for the Rust tween system. See spec 7f §5.

use acacia_core::Entity;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_tween::completion::{CompletionQueueFfi, CompletionTable, TweenCompletedFfiEntry};
use acacia_tween::ease::EaseKind;
use acacia_tween::pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
use acacia_tween::property::{write_interpolated_value, TweenProperty};
use acacia_tween::registry::TweenRegistry;
use glam::{Quat, Vec3, Vec4};

/// FFI-exposed completion record. Layout matches [`TweenCompletedFfiEntry`]
/// in the engine crate; the two are kept in sync via the bindgen layout
/// assertions.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TweenCompletedFfi {
    pub tween_id_index: u32,
    pub tween_id_generation: u32,
    pub entity: u64,
    pub callback_id: u64,
}

/// FFI-exposed debug snapshot of a live tween slot. Filled by
/// [`acacia_tween_debug_list`] for the editor's tween debugger panel.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TweenDebugInfoFfi {
    pub index: u32,
    pub generation: u32,
    pub entity: u64,
    pub property: u8,
    pub ease_kind: u8,
    pub loop_mode: u8,
    pub state: u8,
    pub elapsed: f32,
    pub duration: f32,
    pub delay: f32,
    pub progress: f32,
}

const PROPERTY_POSITION: u8 = 0;
const PROPERTY_ROTATION: u8 = 1;
const PROPERTY_SCALE: u8 = 2;
const PROPERTY_UNIFORM_SCALE: u8 = 3;
const PROPERTY_FLOAT: u8 = 4;
const PROPERTY_COLOR: u8 = 5;

const LOOP_MODE_ONCE: u8 = 0;
const LOOP_MODE_LOOP: u8 = 1;
const LOOP_MODE_PING_PONG: u8 = 2;

#[inline]
fn ease_from_u8(value: u8) -> Option<EaseKind> {
    if (value as usize) < EaseKind::ALL.len() {
        Some(EaseKind::ALL[value as usize])
    } else {
        None
    }
}

#[inline]
fn property_to_u8(property: &TweenProperty) -> u8 {
    match property {
        TweenProperty::Position => PROPERTY_POSITION,
        TweenProperty::Rotation => PROPERTY_ROTATION,
        TweenProperty::Scale => PROPERTY_SCALE,
        TweenProperty::UniformScale => PROPERTY_UNIFORM_SCALE,
        TweenProperty::Float { .. } => PROPERTY_FLOAT,
        TweenProperty::Color { .. } => PROPERTY_COLOR,
    }
}

#[inline]
fn loop_mode_to_u8(mode: LoopMode) -> u8 {
    match mode {
        LoopMode::Once => LOOP_MODE_ONCE,
        LoopMode::Loop(_) => LOOP_MODE_LOOP,
        LoopMode::PingPong(_) => LOOP_MODE_PING_PONG,
    }
}

#[inline]
fn loop_mode_from_u8(mode: u8, count: u32) -> Option<LoopMode> {
    match mode {
        LOOP_MODE_ONCE => Some(LoopMode::Once),
        LOOP_MODE_LOOP => Some(LoopMode::Loop(count)),
        LOOP_MODE_PING_PONG => Some(LoopMode::PingPong(count)),
        _ => None,
    }
}

#[inline]
fn entity_to_bits(entity: Entity) -> u64 {
    (entity.generation() as u64) << 32 | entity.index() as u64
}

mod create;
pub use create::{
    acacia_tween_create_color, acacia_tween_create_float, acacia_tween_create_position,
    acacia_tween_create_rotation, acacia_tween_create_scale, acacia_tween_create_uniform_scale,
};

/// Initialize the tween resources in the active World. No-op when they are
/// already present, so this is safe to call multiple times.
#[no_mangle]
pub extern "C" fn acacia_tween_init(capacity: u32) -> StatusCode {
    let result = with_world_mut(|world| {
        if world.get_resource::<TweenPool>().is_none() {
            world.insert_resource(TweenPool::new(capacity));
        }
        if world.get_resource::<TweenRegistry>().is_none() {
            world.insert_resource(TweenRegistry::default());
        }
        if world.get_resource::<CompletionTable>().is_none() {
            world.insert_resource(CompletionTable::new(capacity / 4));
        }
        if world.get_resource::<CompletionQueueFfi>().is_none() {
            world.insert_resource(CompletionQueueFfi::default());
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

#[inline]
fn with_tween_mut<F>(index: u32, generation: u32, f: F) -> StatusCode
where
    F: FnOnce(&mut TweenData) -> StatusCode,
{
    let result = with_world_mut(|world| {
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        match pool.get_mut(TweenId { index, generation }) {
            Some(tween) => f(tween),
            None => StatusCode::InvalidHandle,
        }
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Set the easing function for a live tween.
#[no_mangle]
pub extern "C" fn acacia_tween_set_ease(index: u32, generation: u32, ease: u8) -> StatusCode {
    let Some(kind) = ease_from_u8(ease) else {
        return StatusCode::InvalidArgument;
    };
    with_tween_mut(index, generation, |tween| {
        tween.ease_kind = kind;
        tween.ease_fn = kind.func();
        StatusCode::Ok
    })
}

/// Set the initial delay (seconds) before interpolation begins.
#[no_mangle]
pub extern "C" fn acacia_tween_set_delay(index: u32, generation: u32, delay: f32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.delay = delay;
        StatusCode::Ok
    })
}

/// Configure loop behaviour. `count == 0` with `Loop` or `PingPong` means
/// infinite.
#[no_mangle]
pub extern "C" fn acacia_tween_set_loops(
    index: u32,
    generation: u32,
    count: u32,
    mode: u8,
) -> StatusCode {
    let Some(loop_mode) = loop_mode_from_u8(mode, count) else {
        return StatusCode::InvalidArgument;
    };
    with_tween_mut(index, generation, |tween| {
        tween.loop_mode = loop_mode;
        StatusCode::Ok
    })
}

/// Override the tween's `value_from`. The four floats are reinterpreted to
/// match the tween's property: Position/Scale take (x,y,z) as a Vec3,
/// Rotation takes (x,y,z,w) as a Quat, UniformScale/Float read `x` as an
/// `f32`, and Color takes (x,y,z,w) as a Vec4.
#[no_mangle]
pub extern "C" fn acacia_tween_set_from(
    index: u32,
    generation: u32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.value_from = match tween.property {
            TweenProperty::Position | TweenProperty::Scale => TweenValue {
                vec3_val: Vec3::new(x, y, z),
            },
            TweenProperty::Rotation => TweenValue {
                quat_val: Quat::from_xyzw(x, y, z, w),
            },
            TweenProperty::UniformScale | TweenProperty::Float { .. } => TweenValue { f32_val: x },
            TweenProperty::Color { .. } => TweenValue {
                vec4_val: Vec4::new(x, y, z, w),
            },
        };
        StatusCode::Ok
    })
}

/// Pause a running tween. Already-paused tweens are left alone.
#[no_mangle]
pub extern "C" fn acacia_tween_pause(index: u32, generation: u32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.state = TweenState::Paused;
        StatusCode::Ok
    })
}

/// Resume a paused tween. Tweens still in their delay phase return to
/// `Active` and let the system re-flag them as `Delayed` on the next tick.
#[no_mangle]
pub extern "C" fn acacia_tween_resume(index: u32, generation: u32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.state = TweenState::Active;
        StatusCode::Ok
    })
}

/// Free a tween slot immediately. Does not write the target component and
/// does not fire OnComplete.
#[no_mangle]
pub extern "C" fn acacia_tween_kill(index: u32, generation: u32) -> StatusCode {
    let result = with_world_mut(|world| {
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        if pool.free(TweenId { index, generation }) {
            StatusCode::Ok
        } else {
            StatusCode::InvalidHandle
        }
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Jump the tween to `t = 1.0`, fire OnComplete if registered, and free the
/// slot.
#[no_mangle]
pub extern "C" fn acacia_tween_complete(index: u32, generation: u32) -> StatusCode {
    let result = with_world_mut(|world| {
        let id = TweenId { index, generation };
        let (entity, property, value_from, value_to, completion, ease_fn) = {
            let Some(pool) = world.get_resource_mut::<TweenPool>() else {
                return StatusCode::InternalError;
            };
            let Some(tween) = pool.get_mut(id) else {
                return StatusCode::InvalidHandle;
            };
            (
                tween.entity,
                tween.property,
                tween.value_from,
                tween.value_to,
                tween.completion,
                tween.ease_fn,
            )
        };

        // Apply the easing's f(1) which is invariantly 1.0 across all kinds;
        // call the function anyway so any future custom easings are honored.
        let final_t = ease_fn(1.0).clamp(0.0, 1.0);
        let _ = write_interpolated_value(world, entity, &property, &value_from, &value_to, final_t);

        if completion != u32::MAX {
            let callback_id = world
                .get_resource_mut::<CompletionTable>()
                .and_then(|table| table.take(completion))
                .unwrap_or(0);
            world.send_event(acacia_tween::completion::TweenCompleted {
                tween_id: id,
                entity,
                callback_id,
            });
            if let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() {
                queue.pending.push(TweenCompletedFfiEntry {
                    tween_id_index: id.index,
                    tween_id_generation: id.generation,
                    entity_bits: entity_to_bits(entity),
                    callback_id,
                });
            }
        }

        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        pool.free(id);
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Return whether a slot is currently allocated, regardless of paused or
/// delayed state. A `0` write means the slot is free or the handle is stale.
#[no_mangle]
pub extern "C" fn acacia_tween_is_active(
    index: u32,
    generation: u32,
    out_active: *mut u8,
) -> StatusCode {
    if out_active.is_null() {
        return StatusCode::InvalidArgument;
    }
    let result = with_world_mut(|world| {
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let active = pool.get_mut(TweenId { index, generation }).is_some();
        // SAFETY: out_active was null-checked above; the caller is required
        // by the FFI contract to provide writable u8 storage.
        unsafe {
            core::ptr::write(out_active, if active { 1 } else { 0 });
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Register a completion callback by opaque id. The id is stored in the
/// `CompletionTable` and surfaced on the [`CompletionQueueFfi`] when the tween
/// finishes naturally or via [`acacia_tween_complete`].
#[no_mangle]
pub extern "C" fn acacia_tween_set_on_complete(
    index: u32,
    generation: u32,
    callback_id: u64,
) -> StatusCode {
    let result = with_world_mut(|world| {
        let id = TweenId { index, generation };
        if world.get_resource::<TweenPool>().is_none() {
            return StatusCode::InternalError;
        }
        // Validate the handle without holding a borrow on TweenPool while we
        // touch CompletionTable.
        {
            let Some(pool) = world.get_resource_mut::<TweenPool>() else {
                return StatusCode::InternalError;
            };
            if pool.get_mut(id).is_none() {
                return StatusCode::InvalidHandle;
            }
        }
        let Some(table) = world.get_resource_mut::<CompletionTable>() else {
            return StatusCode::InternalError;
        };
        let slot = table.reserve(callback_id);
        if slot == u32::MAX {
            return StatusCode::PoolFull;
        }
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let Some(tween) = pool.get_mut(id) else {
            return StatusCode::InvalidHandle;
        };
        // If a completion was previously registered for this tween, release the
        // old slot back to the free list before overwriting.
        let prev = tween.completion;
        tween.completion = slot;
        if prev != u32::MAX {
            if let Some(table) = world.get_resource_mut::<CompletionTable>() {
                let _ = table.take(prev);
            }
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Kill every live tween targeting `entity`. Returns `Ok` regardless of how
/// many slots were freed.
#[no_mangle]
pub extern "C" fn acacia_tween_kill_all_for_entity(entity: FfiEntity) -> StatusCode {
    let target = Entity::from(entity);
    let result = with_world_mut(|world| {
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let to_free: Vec<TweenId> = pool
            .iter_live_mut()
            .filter_map(|(id, data)| (data.entity == target).then_some(id))
            .collect();
        for id in to_free {
            pool.free(id);
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Write the number of currently-live tweens into `out_count`.
#[no_mangle]
pub extern "C" fn acacia_tween_active_count(out_count: *mut u32) -> StatusCode {
    if out_count.is_null() {
        return StatusCode::InvalidArgument;
    }
    let result = with_world_mut(|world| {
        let count = world
            .get_resource::<TweenPool>()
            .map(|pool| pool.live_count())
            .unwrap_or(0);
        // SAFETY: out_count is null-checked above.
        unsafe {
            core::ptr::write(out_count, count);
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Drain up to `buffer_capacity` completion entries into `out_buffer`. The
/// number actually written is stored at `out_count`. A null `out_count` is
/// rejected; a null `out_buffer` with `buffer_capacity > 0` is also rejected.
/// A zero-capacity drain still returns the current queue length.
#[no_mangle]
pub extern "C" fn acacia_tween_drain_completions(
    out_buffer: *mut TweenCompletedFfi,
    buffer_capacity: u32,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        return StatusCode::InvalidArgument;
    }
    if out_buffer.is_null() && buffer_capacity > 0 {
        return StatusCode::InvalidArgument;
    }
    let result = with_world_mut(|world| {
        let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() else {
            // SAFETY: out_count was null-checked above.
            unsafe {
                core::ptr::write(out_count, 0);
            }
            return StatusCode::Ok;
        };
        let take = (buffer_capacity as usize).min(queue.pending.len());
        for (i, entry) in queue.pending.drain(..take).enumerate() {
            // SAFETY: 0 <= i < take <= buffer_capacity, and out_buffer was
            // either non-null with at least buffer_capacity entries (caller
            // contract) or take == 0 (no writes happen).
            unsafe {
                core::ptr::write(
                    out_buffer.add(i),
                    TweenCompletedFfi {
                        tween_id_index: entry.tween_id_index,
                        tween_id_generation: entry.tween_id_generation,
                        entity: entry.entity_bits,
                        callback_id: entry.callback_id,
                    },
                );
            }
        }
        // SAFETY: out_count is null-checked above.
        unsafe {
            core::ptr::write(out_count, take as u32);
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Fill `out_buffer` with debug snapshots for up to `buffer_capacity` live
/// tweens. The actual number written is stored at `out_count`.
#[no_mangle]
pub extern "C" fn acacia_tween_debug_list(
    out_buffer: *mut TweenDebugInfoFfi,
    buffer_capacity: u32,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        return StatusCode::InvalidArgument;
    }
    if out_buffer.is_null() && buffer_capacity > 0 {
        return StatusCode::InvalidArgument;
    }
    let result = with_world_mut(|world| {
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            // SAFETY: out_count was null-checked above.
            unsafe {
                core::ptr::write(out_count, 0);
            }
            return StatusCode::Ok;
        };
        let cap = buffer_capacity as usize;
        let mut written = 0usize;
        for (id, tween) in pool.iter_live_mut() {
            if written >= cap {
                break;
            }
            let progress = if tween.duration > 0.0 {
                ((tween.elapsed - tween.delay).max(0.0) / tween.duration).clamp(0.0, 1.0)
            } else {
                0.0
            };
            // SAFETY: written < cap <= buffer_capacity; out_buffer was either
            // verified non-null (cap > 0) or cap == 0 and the loop never runs.
            unsafe {
                core::ptr::write(
                    out_buffer.add(written),
                    TweenDebugInfoFfi {
                        index: id.index,
                        generation: id.generation,
                        entity: entity_to_bits(tween.entity),
                        property: property_to_u8(&tween.property),
                        ease_kind: tween.ease_kind as u8,
                        loop_mode: loop_mode_to_u8(tween.loop_mode),
                        state: tween.state as u8,
                        elapsed: tween.elapsed,
                        duration: tween.duration,
                        delay: tween.delay,
                        progress,
                    },
                );
            }
            written += 1;
        }
        // SAFETY: out_count is null-checked above.
        unsafe {
            core::ptr::write(out_count, written as u32);
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

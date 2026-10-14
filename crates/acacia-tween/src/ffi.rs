//! FFI surface for the Rust tween system. See spec 7f §5.
//!
//! This crate owns the tween domain's `#[unsafe(no_mangle)] extern "C"` exports. The
//! descriptors they are generated from live beside them in `api/tween.toml`,
//! registered with acacia-bindgen through `API_SOURCE_DIRS`. The table below
//! is the domain's side of the [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/ffi.rs` asserts it names every export this crate
//! declares, and that each one is carried by the runtime's generated
//! retention list.

use acacia_core::Entity;
use acacia_scripting_core::abi::{ArgError, Out, out_slice};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

use crate::completion::{CompletionQueueFfi, CompletionTable};
use crate::ease::EaseKind;
use crate::lifecycle::{TweenOutcome, invalid_target_outcome, retire};
use crate::pool::{LoopMode, TweenData, TweenId, TweenPool};
use crate::property::{TweenProperty, write_interpolated_value};
use crate::registry::TweenRegistry;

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
    pub invoke: u8,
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
pub(crate) fn ease_from_u8(value: u8) -> Option<EaseKind> {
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
pub(crate) fn loop_mode_from_u8(mode: u8, count: u32) -> Option<LoopMode> {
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

mod curve;
mod playback;
pub use curve::{
    acacia_tween_curve_create, acacia_tween_curve_evaluate, acacia_tween_curve_release,
    acacia_tween_ease_evaluate,
};
mod wire;
pub use playback::{
    TweenSnapshotFfi, acacia_tween_advance, acacia_tween_clip_play, acacia_tween_dispatch,
    acacia_tween_lease_control, acacia_tween_lease_release, acacia_tween_lease_snapshot,
};

mod create;
pub use create::{
    acacia_tween_create_color, acacia_tween_create_float, acacia_tween_create_position,
    acacia_tween_create_rotation, acacia_tween_create_scale, acacia_tween_create_uniform_scale,
};

mod config;
pub use config::{
    acacia_tween_set_delay, acacia_tween_set_ease, acacia_tween_set_from,
    acacia_tween_set_from_typed, acacia_tween_set_loops,
};

mod control;
pub use control::{
    acacia_tween_active_count, acacia_tween_is_active, acacia_tween_kill,
    acacia_tween_kill_all_for_entity, acacia_tween_pause, acacia_tween_resume,
};

mod completion;
pub use completion::{acacia_tween_drain_completions, acacia_tween_set_on_complete};

acacia_scripting_core::domain_ffi_exports! {
    domain: "tween",
    exports: [
        acacia_tween_clip_play,
        acacia_tween_lease_release,
        acacia_tween_lease_snapshot,
        acacia_tween_lease_control,
        acacia_tween_advance,
        acacia_tween_dispatch,
        acacia_tween_curve_create,
        acacia_tween_curve_release,
        acacia_tween_curve_evaluate,
        acacia_tween_ease_evaluate,
        acacia_tween_active_count,
        acacia_tween_complete,
        acacia_tween_create_color,
        acacia_tween_create_float,
        acacia_tween_create_position,
        acacia_tween_create_rotation,
        acacia_tween_create_scale,
        acacia_tween_create_uniform_scale,
        acacia_tween_debug_list,
        acacia_tween_drain_completions,
        acacia_tween_init,
        acacia_tween_is_active,
        acacia_tween_kill,
        acacia_tween_kill_all_for_entity,
        acacia_tween_pause,
        acacia_tween_resume,
        acacia_tween_reset,
        acacia_tween_set_delay,
        acacia_tween_set_ease,
        acacia_tween_set_from,
        acacia_tween_set_from_typed,
        acacia_tween_set_loops,
        acacia_tween_set_on_complete,
    ],
}

/// Initialize the tween resources in the active World. No-op when they are
/// already present, so this is safe to call multiple times.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_init(capacity: u32) -> StatusCode {
    if capacity == 0 {
        return StatusCode::InvalidArgument;
    }
    let result = with_world_mut(|world| {
        if world
            .get_resource::<crate::runtime::TweenRuntime>()
            .is_none()
        {
            world.insert_resource(crate::runtime::TweenRuntime::new(capacity));
        }
        if world.get_resource::<TweenPool>().is_none() {
            world.insert_resource(TweenPool::new(capacity));
        }
        if world.get_resource::<TweenRegistry>().is_none() {
            world.insert_resource(TweenRegistry::default());
        }
        if world.get_resource::<CompletionTable>().is_none() {
            world.insert_resource(CompletionTable::new((capacity / 4).max(1)));
        }
        if world.get_resource::<CompletionQueueFfi>().is_none() {
            world.insert_resource(CompletionQueueFfi::default());
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// End the current tween session while retaining pool capacity and generations.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset() -> StatusCode {
    with_world_mut(|world| {
        crate::TweenPlugin::reset(world);
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

#[inline]
pub(crate) fn with_tween_mut<F>(index: u32, generation: u32, f: F) -> StatusCode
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

/// Jump the tween to `t = 1.0`, fire OnComplete if registered, and free the
/// slot.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_complete(index: u32, generation: u32) -> StatusCode {
    let result = with_world_mut(|world| {
        let id = TweenId { index, generation };
        let Some(mut pool) = world.remove_resource::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let Some(tween) = pool.get(id).copied() else {
            world.insert_resource(pool);
            return StatusCode::InvalidHandle;
        };
        let end = if matches!(tween.loop_mode, LoopMode::PingPong(_)) {
            0.0
        } else {
            1.0
        };
        let wrote = write_interpolated_value(
            world,
            tween.entity,
            &tween.property,
            &tween.value_from,
            &tween.value_to,
            end,
        );
        let outcome = if wrote {
            TweenOutcome::Completed
        } else {
            invalid_target_outcome(world, tween.entity)
        };
        retire(world, &mut pool, id, outcome);
        world.insert_resource(pool);
        match outcome {
            TweenOutcome::Completed => StatusCode::Ok,
            TweenOutcome::TargetDestroyed => StatusCode::EntityDead,
            _ => StatusCode::ComponentNotFound,
        }
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Fill `out_buffer` with debug snapshots for up to `buffer_capacity` live
/// tweens. The actual number written is stored at `out_count`.
///
/// # Safety
///
/// Unless `buffer_capacity` is zero, `out_buffer` must point to
/// `buffer_capacity` writable entries.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_debug_list(
    out_buffer: *mut TweenDebugInfoFfi,
    buffer_capacity: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `out_buffer` as `buffer_capacity` writable entries.
    let out = match unsafe { out_slice(out_buffer, buffer_capacity) } {
        Ok(out) => out,
        Err(err) => return report("out_buffer", err),
    };
    let result = with_world_mut(|world| {
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            out_count.write(0);
            return StatusCode::Ok;
        };
        let mut written = 0u32;
        for (slot, (id, tween)) in out.iter_mut().zip(pool.iter_live_mut()) {
            let progress = crate::time::sample_cycles(
                (tween.elapsed - f64::from(tween.delay)).max(0.0),
                f64::from(tween.duration),
                tween.loop_mode.directional_legs(),
            )
            .progress;
            slot.write(TweenDebugInfoFfi {
                index: id.index,
                generation: id.generation,
                entity: entity_to_bits(tween.entity),
                property: property_to_u8(&tween.property),
                ease_kind: tween.ease_kind as u8,
                loop_mode: loop_mode_to_u8(tween.loop_mode),
                state: tween.state as u8,
                elapsed: tween.elapsed as f32,
                duration: tween.duration,
                delay: tween.delay,
                progress,
            });
            written += 1;
        }
        out_count.write(written);
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

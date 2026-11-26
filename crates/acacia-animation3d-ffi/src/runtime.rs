use super::{FfiEntity, StatusCode, set_last_error, with_world, with_world_mut};
use crate::commands::AnimationCommand;
use crate::ffi_types::FfiClipStreamingBudget;
use crate::ffi_types::FfiClipStreamingStats;
use acacia_animation3d::{
    AnimationEvaluationCadence, Animator3D, AnimatorDebug3D, ClipStreamingBudget,
    ClipStreamingStats,
};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_ffi::domain_commands::push_domain_command;

pub(super) fn guarded(f: impl FnOnce() -> StatusCode) -> StatusCode {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        set_last_error("animation runtime operation panicked");
        StatusCode::InternalError
    })
}

fn unavailable() -> StatusCode {
    set_last_error("animation runtime is unavailable in this lifecycle context");
    StatusCode::NotReady
}

/// # Safety
/// `out` must be aligned writable storage for one budget.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_get_streaming_budget(
    out: *mut FfiClipStreamingBudget,
) -> StatusCode {
    guarded(|| {
        if out.is_null() {
            return StatusCode::InvalidArgument;
        }
        with_world(|world| {
            let Some(budget) = world.get_resource::<ClipStreamingBudget>() else {
                return unavailable();
            };
            // SAFETY: Caller supplies writable aligned storage; all fields initialized.
            unsafe {
                out.write(FfiClipStreamingBudget {
                    lookahead_seconds: budget.lookahead_seconds,
                    max_prefetch_segments: budget.max_prefetch_segments,
                });
            }
            StatusCode::Ok
        })
        .unwrap_or_else(unavailable)
    })
}

/// # Safety
/// Caller must establish a valid scripting world context.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_set_streaming_budget(
    seconds: f32,
    segments: u32,
) -> StatusCode {
    guarded(|| {
        if !seconds.is_finite() || seconds < 0.0 {
            set_last_error("lookahead must be finite and non-negative");
            return StatusCode::InvalidArgument;
        }
        let value = ClipStreamingBudget {
            lookahead_seconds: seconds,
            max_prefetch_segments: segments,
        };
        if with_world(|world| world.get_resource::<ClipStreamingBudget>().is_some()) != Some(true) {
            return unavailable();
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            push_domain_command(AnimationCommand::StreamingBudget(value));
            StatusCode::Ok
        } else {
            with_world_mut(|world| {
                let Some(budget) = world.get_resource_mut::<ClipStreamingBudget>() else {
                    return unavailable();
                };
                *budget = value;
                StatusCode::Ok
            })
            .unwrap_or_else(unavailable)
        }
    })
}

/// # Safety
/// `out` must be aligned writable storage for one statistics value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_streaming_stats(
    out: *mut FfiClipStreamingStats,
) -> StatusCode {
    guarded(|| {
        if out.is_null() {
            return StatusCode::InvalidArgument;
        }
        with_world(|world| {
            let Some(stats) = world.get_resource::<ClipStreamingStats>() else {
                return unavailable();
            };
            // SAFETY: Caller supplies writable aligned storage; no borrowed data escapes.
            unsafe {
                out.write(FfiClipStreamingStats {
                    referenced_bytes: stats.referenced_bytes,
                    evicted_segments: stats.evicted_segments,
                    referenced_segments: stats.referenced_segments,
                    prefetch_segments: stats.prefetch_segments,
                    refused_prefetches: stats.refused_prefetches,
                    loading_segments: stats.loading_segments,
                });
            }
            StatusCode::Ok
        })
        .unwrap_or_else(unavailable)
    })
}

/// # Safety
/// `out` must address `capacity` writable bytes (or null for a probe), and
/// `count` one writable i32. Output regions must not overlap.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_get_cadence(
    out: *mut u8,
    capacity: i32,
    count: *mut i32,
) -> StatusCode {
    guarded(|| {
        if count.is_null() || capacity < 0 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: Non-null output count is valid under the caller contract.
        unsafe {
            count.write(0);
        }
        with_world(|world| {
            let Some(cadence) = world.get_resource::<AnimationEvaluationCadence>() else {
                return unavailable();
            };
            // Only 256 LOD levels are representable by the animator.
            let values = &cadence.frame_intervals[..cadence.frame_intervals.len().min(256)];
            // SAFETY: Caller supplied writable count.
            unsafe {
                count.write(values.len() as i32);
            }
            if out.is_null() && capacity == 0 {
                return StatusCode::Ok;
            }
            if out.is_null() || (capacity as usize) < values.len() {
                return StatusCode::InvalidArgument;
            }
            // SAFETY: Capacity checked; owned source cannot overlap caller output.
            unsafe {
                std::ptr::copy_nonoverlapping(values.as_ptr(), out, values.len());
            }
            StatusCode::Ok
        })
        .unwrap_or_else(unavailable)
    })
}

/// # Safety
/// `values` must address `count` readable bytes; null is accepted only for zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_set_cadence(values: *const u8, count: i32) -> StatusCode {
    guarded(|| {
        if !(0..=256).contains(&count) || (count > 0 && values.is_null()) {
            return StatusCode::InvalidArgument;
        }
        let values = if count == 0 {
            &[][..]
        } else {
            // SAFETY: Caller provides count readable bytes; count is positive and bounded.
            unsafe { std::slice::from_raw_parts(values, count as usize) }
        };
        if values.contains(&0) {
            return StatusCode::InvalidArgument;
        }
        if with_world(|world| world.get_resource::<AnimationEvaluationCadence>().is_some())
            != Some(true)
        {
            return unavailable();
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            push_domain_command(AnimationCommand::EvaluationCadence(values.to_vec()));
            StatusCode::Ok
        } else {
            with_world_mut(|world| {
                let Some(cadence) = world.get_resource_mut::<AnimationEvaluationCadence>() else {
                    return unavailable();
                };
                cadence.frame_intervals = values.to_vec();
                StatusCode::Ok
            })
            .unwrap_or_else(unavailable)
        }
    })
}

pub(crate) fn configure_diagnostics(
    world: &mut World,
    entity: Entity,
    candidates: Option<usize>,
) -> StatusCode {
    if !world.is_alive(entity) {
        return StatusCode::EntityDead;
    }
    if world.get_component::<Animator3D>(entity).is_none() {
        return StatusCode::ComponentNotFound;
    }
    if let Some(count) = candidates {
        if let Some(debug) = world.get_component_mut::<AnimatorDebug3D>(entity) {
            debug.candidate_count = count;
        } else {
            let mut debug = AnimatorDebug3D::default();
            debug.candidate_count = count;
            world.insert(entity, debug);
        }
    } else {
        world.remove::<AnimatorDebug3D>(entity);
    }
    StatusCode::Ok
}

/// Enable bounded evaluation diagnostics; -1 disables them entirely.
/// # Safety
/// Caller must establish a valid scripting world context.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_configure_diagnostics(
    entity: FfiEntity,
    candidates: i32,
) -> StatusCode {
    guarded(|| {
        if !(-1..=256).contains(&candidates) {
            return StatusCode::InvalidArgument;
        }
        let count = (candidates >= 0).then_some(candidates as usize);
        if acacia_scripting_core::script_commands::is_deferred() {
            with_animator!(entity, |_animator| {
                push_domain_command(AnimationCommand::Diagnostics {
                    entity: entity.into(),
                    candidates: count,
                });
                StatusCode::Ok
            })
        } else {
            with_world_mut(|world| configure_diagnostics(world, entity.into(), count))
                .unwrap_or_else(unavailable)
        }
    })
}

/// Copy the latest diagnostic snapshot as UTF-8 JSON. Zero means no captured
/// evaluation, negative required size means insufficient capacity, MIN means error.
/// # Safety
/// Non-null `out` must address `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_diagnostics(
    entity: FfiEntity,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if capacity < 0 {
            return i32::MIN;
        }
        with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) || world.get_component::<Animator3D>(e).is_none() {
                set_last_error("diagnostics require a live Animator3D");
                return i32::MIN;
            }
            let Some(debug) = world.get_component::<AnimatorDebug3D>(e) else {
                return 0;
            };
            let Some(snapshot) = debug.snapshot() else {
                return 0;
            };
            let Ok(bytes) = serde_json::to_vec(snapshot) else {
                return i32::MIN;
            };
            let Ok(length) = i32::try_from(bytes.len()) else {
                return i32::MIN;
            };
            if out.is_null() || capacity < length {
                return -length;
            }
            // SAFETY: Caller guarantees capacity writable bytes; length checked.
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
            }
            length
        })
        .unwrap_or_else(|| {
            unavailable();
            i32::MIN
        })
    }))
    .unwrap_or_else(|_| {
        set_last_error("animation diagnostics panicked");
        i32::MIN
    })
}

#[cfg(test)]
#[path = "tests/runtime.rs"]
mod tests;

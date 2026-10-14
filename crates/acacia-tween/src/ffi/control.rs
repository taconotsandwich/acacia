use crate::lifecycle::{TweenOutcome, retire};
use crate::pool::{TweenId, TweenPool, TweenState};
use acacia_core::Entity;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::with_tween_mut;

/// Pause a running tween. Already-paused tweens are left alone.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_pause(index: u32, generation: u32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.state = TweenState::Paused;
        StatusCode::Ok
    })
}

/// Resume a paused tween. Tweens still in their delay phase return to
/// `Active` and let the system re-flag them as `Delayed` on the next tick.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_resume(index: u32, generation: u32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.state = TweenState::Active;
        StatusCode::Ok
    })
}

/// Free a tween slot immediately. Does not write the target component and
/// does not fire OnComplete.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_kill(index: u32, generation: u32) -> StatusCode {
    let result = with_world_mut(|world| {
        let Some(mut pool) = world.remove_resource::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let retired = retire(
            world,
            &mut pool,
            TweenId { index, generation },
            TweenOutcome::Killed,
        );
        world.insert_resource(pool);
        if retired {
            StatusCode::Ok
        } else {
            StatusCode::InvalidHandle
        }
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Return whether a slot is currently allocated, regardless of paused or
/// delayed state. A `0` write means the slot is free or the handle is stale.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_is_active(
    index: u32,
    generation: u32,
    out_active: Out<'_, u8>,
) -> StatusCode {
    if out_active.is_null() {
        return report("out_active", ArgError::Null { len: None });
    }
    let result = with_world_mut(|world| {
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let active = pool.get_mut(TweenId { index, generation }).is_some();
        out_active.write(u8::from(active));
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Kill every live tween targeting `entity`. Returns `Ok` regardless of how
/// many slots were freed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_kill_all_for_entity(entity: FfiEntity) -> StatusCode {
    let target = Entity::from(entity);
    let result = with_world_mut(|world| {
        world.resource_scope::<TweenPool, _>(|world, pool| {
            let to_free: Vec<TweenId> = pool
                .iter_live_mut()
                .filter_map(|(id, data)| (data.entity == target).then_some(id))
                .collect();
            for id in to_free {
                retire(world, pool, id, TweenOutcome::Killed);
            }
        });
        crate::runtime::kill_all(world, target);
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Write the number of currently-live tweens into `out_count`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_active_count(out_count: Out<'_, u32>) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }
    let result = with_world_mut(|world| {
        let legacy = world
            .get_resource::<TweenPool>()
            .map(|pool| pool.live_count())
            .unwrap_or(0);
        let Some(count) = legacy.checked_add(crate::runtime::active_count(world)) else {
            return StatusCode::InternalError;
        };
        out_count.write(count);
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

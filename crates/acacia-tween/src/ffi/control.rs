use crate::pool::{TweenId, TweenPool, TweenState};
use acacia_core::Entity;
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::with_tween_mut;

/// Pause a running tween. Already-paused tweens are left alone.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_pause(index: u32, generation: u32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.state = TweenState::Paused;
        StatusCode::Ok
    })
}

/// Resume a paused tween. Tweens still in their delay phase return to
/// `Active` and let the system re-flag them as `Delayed` on the next tick.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_resume(index: u32, generation: u32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.state = TweenState::Active;
        StatusCode::Ok
    })
}

/// Free a tween slot immediately. Does not write the target component and
/// does not fire OnComplete.
#[unsafe(no_mangle)]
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

/// Return whether a slot is currently allocated, regardless of paused or
/// delayed state. A `0` write means the slot is free or the handle is stale.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_is_active(
    index: u32,
    generation: u32,
    out_active: Out<'_, u8>,
) -> StatusCode {
    let out_active = match required(out_active) {
        Ok(out) => out,
        Err(err) => return report("out_active", err),
    };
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_active_count(out_count: Out<'_, u32>) -> StatusCode {
    let out_count = match required(out_count) {
        Ok(out) => out,
        Err(err) => return report("out_count", err),
    };
    let result = with_world_mut(|world| {
        let count = world
            .get_resource::<TweenPool>()
            .map(|pool| pool.live_count())
            .unwrap_or(0);
        out_count.write(count);
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

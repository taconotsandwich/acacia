use super::{FfiEntity, StatusCode, set_last_error, with_world};
use acacia_animation3d::engine;
use acacia_animation3d::systems::{AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints};
use acacia_app::App;
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{SyncHandleTable, guard};
use std::sync::Mutex;

// A C# checkpoint holds an id here, not a native address, so its finalizer can
// release the checkpoint without a world.
static OWNERS: SyncHandleTable<AnimationCheckpoint> = SyncHandleTable::new();

/// The ids the world's C# checkpoints hold; dropping the world releases them.
#[derive(Default)]
struct IssuedIds(Mutex<Vec<u64>>);
impl Resource for IssuedIds {}

impl IssuedIds {
    fn ids(&self) -> std::sync::MutexGuard<'_, Vec<u64>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl Drop for IssuedIds {
    fn drop(&mut self) {
        for id in self.ids().drain(..) {
            drop(OWNERS.remove(id));
        }
    }
}

pub(crate) fn install(app: &mut App) {
    engine::checkpoints::install(app);
    if app.world.get_resource::<IssuedIds>().is_none() {
        app.add_resource(IssuedIds::default());
    }
}

fn issue(world: &World, entity: acacia_core::Entity) -> Result<u64, StatusCode> {
    let (Some(checkpoints), Some(issued)) = (
        world.get_resource::<AnimationCheckpoints>(),
        world.get_resource::<IssuedIds>(),
    ) else {
        return Err(StatusCode::NotReady);
    };
    let Some(id) = OWNERS.insert(engine::checkpoints::request(&checkpoints, entity)) else {
        set_last_error("animation checkpoint handle table is full");
        return Err(StatusCode::PoolFull);
    };
    let mut ids = issued.ids();
    ids.retain(|&held| OWNERS.with(held, |_| ()).is_some());
    ids.push(id);
    Ok(id)
}

fn rejected(error: AnimationCheckpointError) -> StatusCode {
    set_last_error(&error.to_string());
    match error {
        AnimationCheckpointError::Pending => StatusCode::NotReady,
        AnimationCheckpointError::CaptureRejected(_) => StatusCode::InvalidArgument,
        _ => StatusCode::InternalError,
    }
}

/// Request capture at the completed animation update boundary. The owned handle
/// must be released, including after a failed capture.
/// # Safety
/// `out` must point to writable, aligned u64 storage in a valid script context.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_capture_checkpoint(entity: FfiEntity, out: *mut u64) -> StatusCode {
    guard(|| {
        if out.is_null() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: Caller provides aligned writable output storage.
        unsafe {
            out.write(0);
        }
        with_animator!(entity, |_animator| {
            match with_world(|world| issue(world, entity.into())).unwrap_or(Err(StatusCode::NotReady)) {
                Ok(id) => {
                    // SAFETY: Caller provided writable output storage; id is an opaque integer.
                    unsafe {
                        out.write(id);
                    }
                    StatusCode::Ok
                }
                Err(status) => status,
            }
        })
    })
}

/// Run `action` on the checkpoint `id` names, when it belongs to the bound world.
fn access(id: u64, action: impl FnOnce(&AnimationCheckpoint) -> StatusCode) -> StatusCode {
    let Some(issued) = with_world(|world| {
        world
            .get_resource::<IssuedIds>()
            .map(|issued| issued.ids().contains(&id))
    })
    .flatten() else {
        return StatusCode::NotReady;
    };
    let reached = if issued { OWNERS.with(id, action) } else { None };
    reached.unwrap_or_else(|| {
        set_last_error("checkpoint is released or belongs to another engine instance");
        StatusCode::InvalidArgument
    })
}

/// Poll completion: NotReady is pending; errors remain available until retried.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_checkpoint_status(id: u64) -> StatusCode {
    guard(|| {
        access(id, |checkpoint| match checkpoint.is_ready() {
            Ok(true) => StatusCode::Ok,
            Ok(false) => StatusCode::NotReady,
            Err(error) => {
                set_last_error(&error.to_string());
                StatusCode::InternalError
            }
        })
    })
}

/// Request restore before the next simulation update. Revision/binding validation
/// happens at that boundary, before the Rust snapshot changes animation state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_checkpoint_restore(id: u64) -> StatusCode {
    guard(|| {
        access(id, |checkpoint| {
            checkpoint.request_restore().map_or_else(rejected, |()| StatusCode::Ok)
        })
    })
}

/// Release pins or cancel a pending request. Safe from a finalizer without a world
/// context; repeated release is harmless. No native address crosses the ABI.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_checkpoint_release(id: u64) -> StatusCode {
    guard(|| {
        drop(OWNERS.remove(id));
        StatusCode::Ok
    })
}

#[cfg(test)]
#[path = "tests/checkpoints.rs"]
mod tests;

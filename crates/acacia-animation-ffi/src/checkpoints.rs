use std::sync::Mutex;

use acacia_animation_core::{AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints, engine};
use acacia_app::App;
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{SyncHandleTable, guard};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;

use crate::refusal::refuse_as;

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

pub fn install(app: &mut App) {
    engine::checkpoints::install(app);
    if app.world.get_resource::<IssuedIds>().is_none() {
        app.add_resource(IssuedIds::default());
    }
}

/// Issue a generational checkpoint handle for `entity` under `domain` in
/// `world`'s [`AnimationCheckpoints`] store.
pub fn issue_domain(world: &World, entity: acacia_core::Entity, domain: u64) -> Result<u64, StatusCode> {
    let (Some(checkpoints), Some(issued)) = (
        world.get_resource::<AnimationCheckpoints>(),
        world.get_resource::<IssuedIds>(),
    ) else {
        return Err(refuse_as(
            StatusCode::NotReady,
            &AnimationCheckpointError::NoCheckpointStore,
        ));
    };
    let Some(id) = OWNERS.insert(engine::checkpoints::request_domain(&checkpoints, entity, domain)) else {
        set_last_error("animation checkpoint handle table is full");
        return Err(StatusCode::PoolFull);
    };
    let mut ids = issued.ids();
    ids.retain(|&held| OWNERS.with(held, |_| ()).is_some());
    ids.push(id);
    Ok(id)
}

/// Whether `id` is still held in the process handle table.
pub fn is_live_handle(id: u64) -> bool {
    OWNERS.with(id, |_| ()).is_some()
}

fn rejected(error: AnimationCheckpointError) -> StatusCode {
    let status = match error {
        AnimationCheckpointError::Pending => StatusCode::NotReady,
        AnimationCheckpointError::CaptureRejected(_) => StatusCode::InvalidArgument,
        _ => StatusCode::InternalError,
    };
    refuse_as(status, &error)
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
            Err(error) => refuse_as(StatusCode::InternalError, &error),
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

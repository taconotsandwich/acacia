use super::{FfiEntity, StatusCode, runtime::guarded, set_last_error, with_world};
use acacia_animation3d::components::SkeletonRef;
use acacia_animation3d::graph::node::AnimationGraph;
use acacia_animation3d::systems::AnimationSnapshot;
use acacia_animation3d::{Animator3D, Skeleton};
use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{Phase, Resource, ScheduleNodeKey, World};
use acacia_loader::Handle;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

// Weak entries permit finalizers to release pins without retaining a dead world.
static OWNERS: LazyLock<Mutex<BTreeMap<u64, Weak<Store>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

#[derive(Default)]
struct Checkpoints(Arc<Store>);
impl Resource for Checkpoints {}

#[derive(Default)]
struct Store(Mutex<BTreeMap<u64, Entry>>);

impl Drop for Store {
    fn drop(&mut self) {
        let mut owners = OWNERS.lock().unwrap_or_else(|error| error.into_inner());
        for id in self
            .0
            .get_mut()
            .unwrap_or_else(|error| error.into_inner())
            .keys()
        {
            owners.remove(id);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pending {
    Capture,
    Restore,
    None,
}

struct Captured {
    snapshot: AnimationSnapshot,
    // The Rust snapshot pins sampled dependencies; these retain its primary assets.
    _graph: Handle<AnimationGraph>,
    _skeleton: Handle<Skeleton>,
}

struct Entry {
    entity: Entity,
    captured: Option<Captured>,
    pending: Pending,
    error: Option<String>,
}

fn current() -> Option<Arc<Store>> {
    with_world(|world| {
        world
            .get_resource::<Checkpoints>()
            .map(|value| value.0.clone())
    })
    .flatten()
}

pub(crate) fn install(app: &mut App) {
    if app.world.get_resource::<Checkpoints>().is_none() {
        app.add_resource(Checkpoints::default());
    }
    let namespace = u64::from_be_bytes(*b"ACANCKPT");
    app.schedule.upsert_exclusive_system(
        Phase::EarlyUpdate,
        ScheduleNodeKey::new(namespace, 0),
        "AnimationCheckpointRestore",
        restore_pending,
    );
    app.schedule.upsert_exclusive_system(
        Phase::LateUpdate,
        ScheduleNodeKey::new(namespace, 1),
        "AnimationCheckpointCapture",
        capture_pending,
    );
    for next in [
        "script_active_transitions",
        "net_drain",
        "script_network_pump",
    ] {
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "AnimationCheckpointRestore", next);
    }
    for previous in [
        "AnimationFrameDemand",
        "AnimationTransformPropagate",
        "acacia::managed::late::finish",
    ] {
        app.schedule
            .configure_set_order(Phase::LateUpdate, previous, "AnimationCheckpointCapture");
    }
}

fn capture(world: &World, entity: Entity) -> Result<Captured, String> {
    let snapshot = AnimationSnapshot::capture(world, entity).map_err(|error| error.to_string())?;
    let graph = world
        .get_component::<Animator3D>(entity)
        .ok_or("animator was removed")?
        .graph_instance
        .graph
        .clone();
    let skeleton = world
        .get_component::<SkeletonRef>(entity)
        .ok_or("skeleton was removed")?
        .skeleton
        .clone();
    Ok(Captured {
        snapshot,
        _graph: graph,
        _skeleton: skeleton,
    })
}

fn process(world: &mut World, phase: Pending) {
    let Some(store) = world
        .get_resource::<Checkpoints>()
        .map(|value| value.0.clone())
    else {
        return;
    };
    let mut entries = store.0.lock().unwrap_or_else(|error| error.into_inner());
    for entry in entries.values_mut().filter(|entry| entry.pending == phase) {
        entry.pending = Pending::None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if phase == Pending::Capture {
                entry.captured = Some(capture(world, entry.entity)?);
                Ok(())
            } else {
                entry
                    .captured
                    .as_mut()
                    .ok_or("checkpoint has no captured state".to_owned())?
                    .snapshot
                    .restore(world)
                    .map_err(|error| error.to_string())
            }
        }))
        .unwrap_or_else(|_| Err("animation checkpoint operation panicked".into()));
        entry.error = result.err();
    }
}

fn capture_pending(world: &mut World) {
    process(world, Pending::Capture);
}
fn restore_pending(world: &mut World) {
    process(world, Pending::Restore);
}

/// Request capture at the completed animation update boundary. The owned handle
/// must be released, including after a failed capture.
/// # Safety
/// `out` must point to writable, aligned u64 storage in a valid script context.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_capture_checkpoint(
    entity: FfiEntity,
    out: *mut u64,
) -> StatusCode {
    guarded(|| {
        if out.is_null() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: Caller provides aligned writable output storage.
        unsafe {
            out.write(0);
        }
        let Some(store) = current() else {
            return StatusCode::NotReady;
        };
        with_animator!(entity, |_animator| {
            let id = acacia_scripting_core::handle_ids::alloc_handle();
            store
                .0
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .insert(
                    id,
                    Entry {
                        entity: entity.into(),
                        captured: None,
                        pending: Pending::Capture,
                        error: None,
                    },
                );
            OWNERS
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .insert(id, Arc::downgrade(&store));
            // SAFETY: Caller provided writable output storage; id is an opaque integer.
            unsafe {
                out.write(id);
            }
            StatusCode::Ok
        })
    })
}

fn access(id: u64, action: impl FnOnce(&mut Entry) -> StatusCode) -> StatusCode {
    let Some(store) = current() else {
        return StatusCode::NotReady;
    };
    let mut entries = store.0.lock().unwrap_or_else(|error| error.into_inner());
    let Some(entry) = entries.get_mut(&id) else {
        set_last_error("checkpoint is released or belongs to another engine instance");
        return StatusCode::InvalidArgument;
    };
    action(entry)
}

/// Poll completion: NotReady is pending; errors remain available until retried.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_checkpoint_status(id: u64) -> StatusCode {
    guarded(|| {
        access(id, |entry| {
            if entry.pending != Pending::None {
                return StatusCode::NotReady;
            }
            if let Some(error) = &entry.error {
                set_last_error(error);
                return StatusCode::InternalError;
            }
            StatusCode::Ok
        })
    })
}

/// Request restore before the next simulation update. Revision/binding validation
/// happens at that boundary, before the Rust snapshot changes animation state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_checkpoint_restore(id: u64) -> StatusCode {
    guarded(|| {
        access(id, |entry| {
            if entry.pending != Pending::None {
                return StatusCode::NotReady;
            }
            if entry.captured.is_none() {
                set_last_error(
                    entry
                        .error
                        .as_deref()
                        .unwrap_or("checkpoint capture failed"),
                );
                return StatusCode::InvalidArgument;
            }
            entry.error = None;
            entry.pending = Pending::Restore;
            StatusCode::Ok
        })
    })
}

/// Release pins or cancel a pending request. Safe from a finalizer without a world
/// context; repeated release is harmless. No native address crosses the ABI.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_checkpoint_release(id: u64) -> StatusCode {
    guarded(|| {
        let owner = OWNERS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&id);
        if let Some(store) = owner.and_then(|value| value.upgrade()) {
            store
                .0
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&id);
        }
        StatusCode::Ok
    })
}

#[cfg(test)]
#[path = "../../tests/ffi/animation/checkpoints.rs"]
mod tests;

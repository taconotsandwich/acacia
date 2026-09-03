//! The single fault-reporting callback-dispatch primitive.
//!
//! Every native script callback the host fires - attach-time (`Awake` /
//! `OnEnable`), the per-stage runners (`Start` / `Update` / `FixedUpdate` /
//! `LateUpdate`), and despawn teardown (`OnDisable` / `OnDestroy`) - goes
//! through [`invoke_callback`]. Concentrating dispatch here means the panic
//! policy is written down, and applied, in exactly one place.
//!
//! # The panic policy (mirrors C# "Tier 1")
//!
//! A script `panic!` is treated like an ordinary C# callback exception: it is
//! caught, logged, and dispatch **continues** - the panicking script is not
//! disabled and the other scripts in the same pass still run. The callback
//! thunk catches inside the plugin image and returns a fault status before the
//! panic can cross the dylib boundary (see [`crate::abi`]).

use acacia_ecs::{Access, ComponentTypeId, Entity, World, WorldAccess};
use acacia_scripting_core::script_commands::DeferredCommandScope;
use acacia_scripting_core::time::TimeResource;

use crate::abi::CallbackThunk;
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::mask::Callback;

pub(crate) type DeferredScope = DeferredCommandScope;

/// The frame timing a callback observes through its [`ScriptCtx`], read once per
/// dispatch pass and shared by every callback in it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FrameTiming {
    /// Seconds since the previous frame.
    pub delta_time: f32,
    /// The fixed-timestep delta (for `FixedUpdate`).
    pub fixed_delta_time: f32,
    /// Seconds since startup.
    pub elapsed: f64,
}

impl FrameTiming {
    /// Read the current timing from the world's [`TimeResource`], or zeros when
    /// it is absent (e.g. a bare test world).
    pub(crate) fn read(world: &World) -> Self {
        match world.get_resource::<TimeResource>() {
            Some(time) => Self::from_time(&time),
            None => Self::default(),
        }
    }

    /// Read the current timing through a declared-access cell, or zeros when
    /// [`TimeResource`] is absent. The caller must have declared it readable
    /// (the declared runner does); the cell's debug gate enforces that.
    pub(crate) fn read_cell(cell: WorldAccess<'_>) -> Self {
        match cell.get_resource::<TimeResource>() {
            Some(time) => Self::from_time(&time),
            None => Self::default(),
        }
    }

    fn from_time(time: &TimeResource) -> Self {
        Self {
            delta_time: time.delta_time,
            fixed_delta_time: time.fixed_delta_time,
            elapsed: time.elapsed,
        }
    }
}

/// Invoke one callback `thunk` on `entity`'s live instance in column `cid`,
/// through a fresh [`ScriptCtx`], reporting the plugin entry point's fault status
/// so one bad script cannot poison the rest of the pass.
///
/// `world` proves exclusivity at the type level - nothing else reads or writes
/// the world for the whole call - and is used for nothing else: both pointers
/// the thunk receives derive from one shared [`WorldAccess`] formed from it
/// first, so no unique reborrow of the world sits between the instance
/// pointer's creation and the thunk's write through it. The instance's own
/// column stays exclusively borrowed for the whole call, so the address the
/// thunk writes through is backed by a live guard rather than by a promise.
///
/// Returns `true` if the callback ran to completion, `false` if the instance was
/// absent or the callback panicked (in which case it was logged and skipped).
#[allow(clippy::too_many_arguments)]
pub(crate) fn invoke_callback(
    world: &mut World,
    seams: &ScriptSeams,
    entity: Entity,
    cid: ComponentTypeId,
    thunk: CallbackThunk,
    timing: FrameTiming,
    script_name: &str,
    callback: Callback,
) -> bool {
    // The single shared provenance of everything below. Shadowing the unique
    // reference makes it unreachable for the rest of the dispatch.
    let world = WorldAccess::from_shared(&*world);
    // `cid`'s column stores the script type; `entity` is alive here, and `None`
    // (dead or absent) just skips. The projection marks the row changed and
    // keeps the column's exclusive guard: `instance` holds it until this
    // function returns, which is what keeps the address below unaliased.
    let Some(mut instance) = world.component_row_mut_by_id_unasserted(entity, cid) else {
        return false;
    };
    let instance_ptr = instance.as_mut_ptr();
    let mut ctx = ScriptCtx::new(
        entity,
        timing.delta_time,
        timing.fixed_delta_time,
        timing.elapsed,
        world,
        seams,
    )
    .for_instance(cid);

    // SAFETY: `instance_ptr` addresses a live instance of the script type and
    // `ctx` is a live `ScriptCtx` over the same world, both derived from the
    // shared `world` above. `instance` holds `cid`'s column write guard for the
    // whole statement, so the address stays backed by that borrow and any
    // overlapping reach through `ctx` raises the cell's panic rather than
    // aliasing the row; the context refuses the instance's own row outright.
    // The dispatcher's `&mut World` keeps every other reader and writer out for
    // the whole call, and structural commands are deferred. The thunk catches
    // user panics before returning across the plugin boundary.
    let status = unsafe { thunk(instance_ptr.cast(), &mut ctx as *mut ScriptCtx) };
    if status.is_ok() {
        true
    } else {
        log_script_fault(script_name, callback, entity);
        false
    }
}

/// Invoke one callback `thunk` on `entity`'s live instance in column `cid`
/// through a **declared-access** [`ScriptCtx`], gated by `access`, catching a
/// script `panic!` so one bad script cannot poison the rest of the pass.
///
/// This is the declared-runner counterpart to [`invoke_callback`]: it forms no
/// `&mut World`, only the gated `WorldAccess` projection, so it is sound to
/// run concurrently with any system whose access does not conflict with
/// `access`. An out-of-view reach through the context faults the plugin entry
/// point exactly like any other script panic. Returns `true` if the callback ran
/// to completion, `false` if the instance was absent or the callback faulted.
///
/// # Safety
///
/// `cell` must wrap the live world; `access` must be the access the scheduler is
/// currently enforcing for this node (so the caller is the unique writer of
/// `cid` and every declared column); `seams` must be live. The caller runs this
/// inside the scheduler's per-node dispatch, which upholds all of the above.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn invoke_callback_declared(
    cell: WorldAccess<'_>,
    access: &Access,
    seams: &ScriptSeams,
    entity: Entity,
    cid: ComponentTypeId,
    thunk: CallbackThunk,
    timing: FrameTiming,
    script_name: &str,
    callback: Callback,
) -> bool {
    // `cid` is the script's own column - a declared write via the
    // implicit self-access - and `entity` is a live instance in it, so the cell
    // is the unique writer of this row for the dispatch. `None` (dead/absent)
    // just skips. `instance` keeps that column's write guard for the whole
    // dispatch, so no second borrow of it can be taken while the thunk runs.
    let Some(mut instance) = cell.component_row_mut_by_id(entity, cid) else {
        return false;
    };
    let instance_ptr = instance.as_mut_ptr();
    // The caller's contract makes `cell`/`access`/`seams` live and
    // correctly-scoped for the context's whole life.
    let mut ctx = ScriptCtx::new_declared(
        entity,
        timing.delta_time,
        timing.fixed_delta_time,
        timing.elapsed,
        cell,
        access,
        seams,
        script_name,
        callback,
    )
    .for_instance(cid);

    // SAFETY: `instance_ptr` addresses a live instance of the script type, kept
    // exclusively borrowed by `instance` for the whole statement; `ctx` is a
    // live declared `ScriptCtx` over the same world, which refuses the
    // instance's own row and raises the cell's panic on any other overlapping
    // borrow of that column; structural commands are deferred, and the thunk
    // catches user panics inside the plugin image.
    let status = unsafe { thunk(instance_ptr.cast(), &mut ctx as *mut ScriptCtx) };
    if status.is_ok() {
        true
    } else {
        log_script_fault(script_name, callback, entity);
        false
    }
}

/// Log a script entry-point fault under the one Tier-1 policy message.
#[cfg(feature = "std")]
fn log_script_fault(script_name: &str, callback: Callback, entity: Entity) {
    eprintln!(
        "acacia-script-rs: script `{script_name}` faulted in callback entry point `{}` on \
         {entity:?}; \
         skipping this callback (other scripts continue)",
        callback.trait_name(),
    );
}

#[cfg(not(feature = "std"))]
fn log_script_fault(_script_name: &str, _callback: Callback, _entity: Entity) {}

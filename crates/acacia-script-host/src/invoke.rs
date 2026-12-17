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
//! panic can cross the dylib boundary (see [`crate::registry::records`]).

use acacia_ecs::{Access, ComponentTypeId, Entity, World, WorldAccess};
use acacia_script_time::time::TimeResource;
use acacia_scripting_core::script_commands::DeferredCommandScope;

use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::mask::Callback;
use crate::registry::records::CallbackThunk;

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
    /// Unscaled seconds since the previous frame.
    pub unscaled_delta_time: f32,
    /// Unscaled seconds since startup.
    pub unscaled_elapsed: f64,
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
            unscaled_delta_time: time.unscaled_delta_time,
            unscaled_elapsed: time.unscaled_elapsed,
        }
    }
}

/// Invoke one callback `thunk` on `entity`'s live instance in column `cid`,
/// through a fresh [`ScriptCtx`], reporting the plugin entry point's fault status
/// so one bad script cannot poison the rest of the pass.
///
/// The instance stays under a live column guard for the callback's entire call.
/// Checked projections recover its Rust type before dispatch.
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
    invoke_instance(
        world,
        seams,
        entity,
        cid,
        timing,
        script_name,
        callback.trait_name(),
        thunk,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn invoke_instance(
    world: &mut World,
    seams: &ScriptSeams,
    entity: Entity,
    cid: ComponentTypeId,
    timing: FrameTiming,
    script_name: &str,
    operation: &str,
    invoke: impl FnOnce(&mut dyn core::any::Any, &mut ScriptCtx<'_>) -> crate::registry::records::CallbackStatus,
) -> bool {
    let completed = {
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
        let Some(value) = instance.any_mut() else {
            log_script_fault(world, script_name, operation, entity);
            return false;
        };
        let mut ctx = ScriptCtx::new(
            entity,
            timing.delta_time,
            timing.fixed_delta_time,
            timing.elapsed,
            world,
            seams,
        )
        .with_unscaled_timing(timing.unscaled_delta_time, timing.unscaled_elapsed)
        .for_instance(cid);

        let status = invoke(value, &mut ctx);
        if status.is_ok() {
            true
        } else {
            log_script_fault(world, script_name, operation, entity);
            false
        }
    };
    crate::transitions::land_pending_enables(world, seams, timing);
    completed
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
#[allow(clippy::too_many_arguments)]
pub(crate) fn invoke_callback_declared(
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
    let Some(value) = instance.any_mut() else {
        log_script_fault(cell, script_name, callback.trait_name(), entity);
        return false;
    };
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
    .with_unscaled_timing(timing.unscaled_delta_time, timing.unscaled_elapsed)
    .for_instance(cid);

    let status = thunk(value, &mut ctx);
    if status.is_ok() {
        true
    } else {
        log_script_fault(cell, script_name, callback.trait_name(), entity);
        false
    }
}

/// Log a script entry-point fault under the one Tier-1 policy message.
#[cfg(feature = "std")]
fn log_script_fault(world: WorldAccess<'_>, script_name: &str, operation: &str, entity: Entity) {
    crate::diagnostics::notify(world, script_name, operation, entity);
    eprintln!(
        "acacia-script-rs: script `{script_name}` faulted in callback entry point `{}` on \
         {entity:?}; \
         skipping this callback (other scripts continue)",
        operation,
    );
}

#[cfg(not(feature = "std"))]
fn log_script_fault(_world: WorldAccess<'_>, _script_name: &str, _operation: &str, _entity: Entity) {}

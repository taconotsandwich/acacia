//! The single panic-isolating callback-dispatch primitive.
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
//! thunk's `extern "C-unwind"` ABI (see [`crate::abi`]) is what lets the panic
//! reach the [`catch_unwind`] here instead of aborting at the ABI boundary.

use std::panic::{catch_unwind, AssertUnwindSafe};

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::time::TimeResource;

use crate::abi::CallbackThunk;
use crate::ctx::{ComponentIds, ScriptCtx};
use crate::mask::Callback;

/// RAII guard that opens a deferred-command window on construction and closes it
/// on drop. While it is held, structural commands a callback issues through its
/// [`ScriptCtx`] are buffered (not applied); the owning pass flushes them after
/// the guard drops. Shared by the stage runners and the teardown observer so the
/// deferral discipline is identical everywhere.
pub(crate) struct DeferredScope;

impl DeferredScope {
    /// Open a deferred window.
    pub(crate) fn enter() -> Self {
        script_commands::enter_deferred();
        DeferredScope
    }
}

impl Drop for DeferredScope {
    fn drop(&mut self) {
        script_commands::exit_deferred();
    }
}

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
            Some(time) => Self {
                delta_time: time.delta_time,
                fixed_delta_time: time.fixed_delta_time,
                elapsed: time.elapsed,
            },
            None => Self::default(),
        }
    }
}

/// Invoke one callback `thunk` on `entity`'s live instance in column `cid`,
/// through a fresh [`ScriptCtx`], catching a script `panic!` so one bad script
/// cannot poison the rest of the pass.
///
/// Returns `true` if the callback ran to completion, `false` if the instance was
/// absent or the callback panicked (in which case it was logged and skipped).
#[allow(clippy::too_many_arguments)]
pub(crate) fn invoke_callback(
    world: &mut World,
    ids: &ComponentIds,
    entity: Entity,
    cid: ComponentTypeId,
    thunk: CallbackThunk,
    timing: FrameTiming,
    script_name: &str,
    callback: Callback,
) -> bool {
    // Re-fetch the instance pointer fresh: this releases its world borrow before
    // the context re-borrows the world (the two never overlap at the type level).
    // SAFETY: `cid`'s column stores the script type; `entity` is alive here.
    let Some(instance) = (unsafe { world.get_component_ptr_mut_by_id(entity, cid) }) else {
        return false;
    };
    let mut ctx = ScriptCtx::new(
        entity,
        timing.delta_time,
        timing.fixed_delta_time,
        timing.elapsed,
        world,
        ids,
    );

    // SAFETY (AssertUnwindSafe): on a caught panic we discard `ctx` and never
    // touch `instance` or the (possibly logically-inconsistent) script state
    // again in this call. The shared deferred-command buffer is a plain `Vec` a
    // panic cannot corrupt, and every structural effect is deferred, so no
    // half-applied world mutation is ever exposed - continuing is sound.
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `instance` is a live instance of the script type; `ctx` is a
        // live `ScriptCtx` over the same world (its exclusive-access invariant
        // holds - no other borrow is live, and any structural command the
        // callback issues is deferred, so `instance` cannot move under it).
        unsafe { thunk(instance.cast(), &mut ctx as *mut ScriptCtx) }
    }));

    match outcome {
        Ok(()) => true,
        Err(payload) => {
            eprintln!(
                "acacia-script-rs: script `{script_name}` panicked in {} on {entity:?}: {}; \
                 skipping this callback (other scripts continue)",
                callback.trait_name(),
                panic_message(&*payload),
            );
            false
        }
    }
}

/// Best-effort human-readable text from a caught panic payload (the common
/// `&str` / `String` cases; anything else is described generically).
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "<non-string panic payload>"
    }
}

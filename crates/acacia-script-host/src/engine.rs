//! Cross-crate engine plumbing for constructing [`ScriptCtx`](crate::ctx::ScriptCtx)
//! outside `acacia-script-host`.

use acacia_ecs::{Access, Entity, WorldAccess};

use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::mask::Callback;

/// Build an exclusive [`ScriptCtx`] for `entity` over `cell` and `seams`.
pub fn new_script_ctx<'w>(
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
    cell: WorldAccess<'w>,
    seams: &'w ScriptSeams,
) -> ScriptCtx<'w> {
    ScriptCtx::new(entity, delta_time, fixed_delta_time, elapsed, cell, seams)
}

/// Build a declared-access [`ScriptCtx`] for `entity` gated by `access`.
#[allow(clippy::too_many_arguments)]
pub fn new_declared_script_ctx<'w>(
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
    cell: WorldAccess<'w>,
    access: &'w Access,
    seams: &'w ScriptSeams,
    script_name: &'w str,
    callback: Callback,
) -> ScriptCtx<'w> {
    ScriptCtx::new_declared(
        entity,
        delta_time,
        fixed_delta_time,
        elapsed,
        cell,
        access,
        seams,
        script_name,
        callback,
    )
}

/// Populate unscaled `"real"` timing fields on a freshly constructed [`ScriptCtx`].
pub fn script_ctx_with_unscaled_timing<'w>(
    ctx: ScriptCtx<'w>,
    unscaled_delta_time: f32,
    unscaled_elapsed: f64,
) -> ScriptCtx<'w> {
    ctx.with_unscaled_timing(unscaled_delta_time, unscaled_elapsed)
}

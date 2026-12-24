//! Cross-crate engine plumbing for constructing [`ScriptCtx`](crate::ctx::ScriptCtx)
//! outside `acacia-script-host`, and the seal of
//! [`ResourceSet`](crate::ctx::ResourceSet).

use core::any::Any;

use acacia_core::Asset;
use acacia_ecs::{Access, Entity, WorldAccess};

use crate::ctx::{AssetError, AssetHandle, ScriptCtx, ScriptSeams};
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

/// Seal supertrait for [`ResourceSet`](crate::ctx::ResourceSet), holding the
/// lend of each resource in the set so game crates cannot implement it.
pub trait ResourceSetSeal {
    /// What [`ScriptCtx::resources_mut`] hands back: the exclusive guard of
    /// each resource in the set, `None` for one the host does not expose or
    /// the world does not hold.
    type Guards<'a>;

    /// Lend every resource in the set for writing, through `ctx`.
    fn lend<'a>(ctx: &'a mut ScriptCtx<'_>) -> Self::Guards<'a>;
}

/// Bind the host's loader handle for `asset` into `slot`, an
/// `acacia_loader::Handle<T>` inside a component a script call is writing.
///
/// A domain crate resolves the asset id with
/// [`ScriptCtx::load_asset_by_id`], which checks `T` against the catalog,
/// and stores the result here. The loader handle is made, and the one `slot`
/// held dropped, by the image that owns the asset table, so a Rust script
/// plugin binds host handles without touching a `Handle<T>` itself. A slot of
/// another type fails with [`AssetError::WrongType`] and is left as it was.
pub fn store_loader_handle<T: Asset>(asset: &AssetHandle<T>, slot: &mut dyn Any) -> Result<(), AssetError> {
    asset.store_loader_handle(slot)
}

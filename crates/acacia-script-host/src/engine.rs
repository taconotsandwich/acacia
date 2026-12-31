//! Cross-crate engine plumbing for constructing [`ScriptCtx`](crate::ctx::ScriptCtx)
//! outside `acacia-script-host`, the seal of
//! [`ResourceSet`](crate::ctx::ResourceSet), and what an engine type a script
//! holds needs of the context its owner hands it. Script code uses none of it.

use alloc::boxed::Box;
use core::any::Any;

use acacia_core::{Asset, AssetId};
use acacia_ecs::{Access, Borrow, Entity, Resource, World, WorldAccess};
use acacia_scripting_core::ScriptTypeId;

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
/// A domain crate resolves the asset reference with
/// [`Assets::load`](crate::ctx::Assets::load), which checks `T` against the catalog,
/// and stores the result here. The loader handle is made, and the one `slot`
/// held dropped, by the image that owns the asset table, so a Rust script
/// plugin binds host handles without touching a `Handle<T>` itself. A slot of
/// another type fails with [`AssetError::WrongType`] and is left as it was.
pub fn store_loader_handle<T: Asset>(asset: &AssetHandle<T>, slot: &mut dyn Any) -> Result<(), AssetError> {
    asset.store_loader_handle(slot)
}

/// The script handle of `loader`, the `acacia_loader::UntypedHandle` an engine
/// package holds for asset `id`, so a script receives the asset as
/// [`Assets::load`](crate::ctx::Assets::load) hands one over.
pub fn adopt_loader_handle<T: Asset>(
    cx: &ScriptCtx<'_>,
    id: AssetId,
    loader: &dyn core::any::Any,
) -> Result<AssetHandle<T>, AssetError> {
    AssetHandle::of_loader_handle(loader, id, *cx.seams().assets())
}

/// The type and the attachment identity of the script instance `cx` runs,
/// which name one attachment to the packages' detach hooks. `None` for a
/// context no script instance runs.
pub fn script_attachment(cx: &ScriptCtx<'_>) -> Option<(ScriptTypeId, u64)> {
    cx.attachment()
}

/// The world `cx` runs in, for engine code that keeps its own rules about
/// what it reaches; the script's declaration does not gate it.
pub fn world_access<'a>(cx: &'a ScriptCtx<'_>) -> WorldAccess<'a> {
    cx.release_component_borrow();
    cx.world_access()
}

/// The `R` an engine plugin inserted for its own types in script fields. It
/// needs no entry in the host's script-facing resource names, so a script can
/// neither read nor declare it.
pub fn host_resource<'a, R: Resource>(cx: &'a ScriptCtx<'_>) -> Option<Borrow<'a, R>> {
    cx.world_access().resources().borrow::<R>()
}

/// Whether `node`'s `T` is enabled and the node active in the hierarchy.
/// False for a node without one.
pub fn component_is_active<T: acacia_ecs::Component>(cx: &ScriptCtx<'_>, node: Entity) -> bool {
    cx.component_is_active::<T>(node)
}

/// Queue `command` behind the structural commands the running callback has
/// issued, in the image that owns the queue.
pub fn push_world_command(cx: &ScriptCtx<'_>, command: Box<dyn FnOnce(&mut World) + Send + Sync>) {
    cx.push_world_command(command);
}

/// Whether `cx` runs under a declared access that does not name `component`
/// in `write`. Never so in a callback that has the whole world, nor for a
/// component the world does not register.
pub fn undeclared_write(cx: &ScriptCtx<'_>, component: &str) -> bool {
    cx.undeclared_write(component)
}

/// Gives `harness`'s world a queue for `E` and exposes it to scripts under
/// its name, so a package tests what its script API does with an engine event.
#[cfg(all(feature = "std", feature = "test-harness"))]
pub fn expose_harness_event<E: acacia_ecs::Event>(harness: &mut crate::test_harness::ScriptHarness) {
    harness.expose_event::<E>();
}

/// Makes the events sent in `harness`'s world since the last swap the batch
/// scripts read, as the engine does at the top of a frame.
#[cfg(all(feature = "std", feature = "test-harness"))]
pub fn swap_harness_events(harness: &mut crate::test_harness::ScriptHarness) {
    harness.swap_events();
}

/// Runs `system`, an exclusive system of a package, over `harness`'s world as
/// the engine's schedule runs it, then raises the faults of the script
/// callbacks it called. Bound callbacks reach the harness's scripts.
#[cfg(all(feature = "std", feature = "test-harness"))]
pub fn run_harness_system<R>(
    harness: &mut crate::test_harness::ScriptHarness,
    system: impl FnOnce(&mut World) -> R,
) -> R {
    harness.run_system(system)
}

//! The asset operations that need the world, on [`ScriptCtx`].
//!
//! Loading is a world operation - the catalog and the loader both live on the
//! `AssetServer` the world holds - so it stays on the context. Everything a
//! handle can answer on its own moved onto [`AssetHandle`] instead, which is
//! what lets a script keep an asset past the callback that loaded it.
//!
//! # Why no access declaration
//!
//! A script reaches these without naming an axis in `#[script(access(..))]`,
//! and there is deliberately no `asset_read` / `asset_write` to name. Every
//! world-touching entry on [`AssetSeam`](super::AssetSeam) takes a shared
//! `&World` and a shared `&AssetServer`; all the mutation behind it - the
//! residency map, the handle table, the reference counts - is interior and
//! internally synchronized. Nothing that *runs* in the parallel window takes the
//! server exclusively: every `&mut AssetServer` in the workspace is held by a
//! world-exclusive caller (a `Plugin::build`, a loading routine over
//! `&mut World`, or a test), never by a scheduled system. An axis would
//! therefore add a wire record field and a claim the scheduler could learn
//! nothing from.
//!
//! Registering `AssetServer` as a script-visible resource would be worse than
//! redundant. The same registry backs
//! [`ScriptCtx::resource`](crate::ctx::ScriptCtx::resource) and
//! [`resource_mut`](crate::ctx::ScriptCtx::resource_mut), so it would hand a plugin
//! a `&mut AssetServer` whose layout depends on the `assets` feature, across an
//! image boundary the two sides do not agree on.

use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::{Asset, AssetId, AssetRef};
use acacia_ecs::World;

use super::super::ScriptCtx;
use super::super::violation::ADD_CATALOG_GUIDANCE;
use super::{AssetError, AssetGroupHandle, AssetHandle, AssetSeam, Assets};

impl ScriptCtx<'_> {
    /// The asset seam these operations route through, copied out of the host
    /// identity seams so a handle can outlive this context.
    pub(super) fn asset_seam(&self) -> AssetSeam {
        *self.seams().assets()
    }

    /// Run `operation` against the world this context reaches.
    ///
    /// The seam's world-touching entries want a shared `&World`, which is what
    /// the context's own world helper hands back, so both arms share one path.
    /// Exclusive callback dispatch owns the whole world, so a shared reborrow
    /// of it for the length of this call aliases nothing; and in the declared
    /// arm everything reached through the reference - the asset server, its
    /// residency map, the handle table - is read shared and mutated only
    /// through interior synchronization, so it aliases no concurrent worker's
    /// projection either.
    pub(super) fn with_world<R>(&self, operation: impl FnOnce(&World) -> R) -> R {
        operation(self.world_ref())
    }
}

impl Assets {
    /// Load `asset` as a `T`, refusing the load when the catalog says `asset`
    /// is not compatible with `T`.
    ///
    /// The returned [`AssetHandle`] holds the asset resident until the last
    /// clone of it drops. Loading is asynchronous unless the asset is already
    /// resident; poll [`AssetHandle::is_loaded`] or await [`AssetHandle::ready`].
    pub fn load<T: Asset>(ctx: &ScriptCtx<'_>, asset: AssetRef<T>) -> Result<AssetHandle<T>, AssetError> {
        let seam = ctx.asset_seam();
        if asset.is_nil() {
            // Preserve `Unavailable` when no asset seam is installed.
            let _ = ctx.with_world(|world| seam.type_compatible(world, AssetId::NIL, T::TYPE_NAME))?;
            return Err(AssetError::AssetIdNotFound);
        }
        let id = asset.id();
        if !ctx.with_world(|world| seam.type_compatible(world, id, T::TYPE_NAME))? {
            return Err(AssetError::WrongType);
        }
        let raw = ctx.with_world(|world| seam.load_id(world, id))?;
        Ok(AssetHandle::adopt(raw, id, seam))
    }

    /// Return a handle for `asset` if it is already loaded as `T`, without
    /// starting a load.
    ///
    /// Twin of C# `Assets.TryGetLoaded<T>(AssetRef<T>, out AssetHandle<T>)`.
    /// Answers `Ok(None)` when `asset` is nil, not resident, still loading,
    /// failed, missing, or loaded as a different type.
    pub fn get_loaded<T: Asset>(ctx: &ScriptCtx<'_>, asset: AssetRef<T>) -> Result<Option<AssetHandle<T>>, AssetError> {
        let seam = ctx.asset_seam();
        if asset.is_nil() {
            return Ok(None);
        }
        let id = asset.id();
        let raw = ctx.with_world(|world| seam.get_loaded(world, id, T::TYPE_NAME))?;
        Ok(raw.map(|raw| AssetHandle::adopt(raw, id, seam)))
    }

    /// Resolve a runtime catalog key to a typed [`AssetRef`] without loading
    /// its payload.
    ///
    /// Fails with [`AssetError::AssetIdNotFound`] when the key is blank or not
    /// in the catalog, and [`AssetError::WrongType`] when its catalog type does
    /// not match `T`.
    pub fn resolve<T: Asset>(ctx: &ScriptCtx<'_>, key: &str) -> Result<AssetRef<T>, AssetError> {
        let seam = ctx.asset_seam();
        let id = ctx.with_world(|world| seam.resolve_key(world, key))?;
        if !ctx.with_world(|world| seam.type_compatible(world, id, T::TYPE_NAME))? {
            return Err(AssetError::WrongType);
        }
        Ok(AssetRef::new(id))
    }

    /// Whether `asset`'s catalog type is compatible with `T`.
    ///
    /// Answers `Ok(false)` for [`AssetRef::nil`] and for a catalog asset of a
    /// different type; fails with [`AssetError::AssetIdNotFound`] when a
    /// non-nil id is not in the catalog.
    pub fn is_compatible<T: Asset>(ctx: &ScriptCtx<'_>, asset: AssetRef<T>) -> Result<bool, AssetError> {
        if asset.is_nil() {
            return Ok(false);
        }
        let seam = ctx.asset_seam();
        ctx.with_world(|world| seam.type_compatible(world, asset.id(), T::TYPE_NAME))
    }

    /// Reload an already tracked asset from raw bytes using its registered
    /// loader.
    pub fn reload<T: Asset>(ctx: &ScriptCtx<'_>, asset: AssetRef<T>, bytes: &[u8]) -> Result<(), AssetError> {
        let seam = ctx.asset_seam();
        if asset.is_nil() {
            return Err(AssetError::AssetIdNotFound);
        }
        ctx.with_world(|world| seam.reload(world, asset.id(), bytes))
    }

    /// Count assets of type `T` currently resident in the asset server,
    /// including both catalog assets and runtime-created anonymous assets.
    pub fn resident_count<T: Asset>(ctx: &ScriptCtx<'_>) -> Result<usize, AssetError> {
        let seam = ctx.asset_seam();
        ctx.with_world(|world| seam.resident_count(world, T::TYPE_NAME))
    }

    /// Add a binary DLC catalog to the world's asset server.
    ///
    /// Exclusive callbacks only: adding a catalog mutates the server while
    /// parallel declared scripts may read it.
    pub fn add_catalog(ctx: &mut ScriptCtx<'_>, data: &[u8]) -> Result<(), AssetError> {
        if let Some(view) = ctx.declared_view() {
            view.structural_violation("Assets::add_catalog", ADD_CATALOG_GUIDANCE);
        }
        let seam = ctx.asset_seam();
        ctx.with_world(|world| seam.add_catalog(world, data))
    }

    /// The catalog type name recorded for `id`, e.g. `acacia.loader.text`.
    ///
    /// This is the same name [`Asset::TYPE_NAME`] carries, so a script can ask
    /// what an id is before deciding how to load it.
    pub fn get_catalog_type(ctx: &ScriptCtx<'_>, id: AssetId) -> Result<String, AssetError> {
        let seam = ctx.asset_seam();
        let mut name = String::new();
        ctx.with_world(|world| seam.type_name(world, id, &mut name))?;
        Ok(name)
    }

    /// The first catalog key recorded for `id`.
    pub fn get_path(ctx: &ScriptCtx<'_>, id: AssetId) -> Result<String, AssetError> {
        let seam = ctx.asset_seam();
        let mut path = String::new();
        ctx.with_world(|world| seam.path(world, id, &mut path))?;
        Ok(path)
    }

    /// The catalog dependencies `id` declares.
    pub fn get_dependencies(ctx: &ScriptCtx<'_>, id: AssetId) -> Result<Vec<AssetId>, AssetError> {
        let seam = ctx.asset_seam();
        let mut ids = Vec::new();
        ctx.with_world(|world| (seam.dependencies)(world, id, &mut ids))?;
        Ok(ids)
    }

    /// The catalog assets that declare a dependency on `id`.
    pub fn get_dependents(ctx: &ScriptCtx<'_>, id: AssetId) -> Result<Vec<AssetId>, AssetError> {
        let seam = ctx.asset_seam();
        let mut ids = Vec::new();
        ctx.with_world(|world| (seam.dependents)(world, id, &mut ids))?;
        Ok(ids)
    }

    /// Load every asset carrying `label`.
    pub fn load_label(ctx: &ScriptCtx<'_>, label: &str) -> Result<AssetGroupHandle, AssetError> {
        let seam = ctx.asset_seam();
        let raw = ctx.with_world(|world| (seam.load_label)(world, label))?;
        Ok(AssetGroupHandle::adopt(raw, seam))
    }

    /// Load every asset carrying `label` at critical priority, so none of
    /// them is evicted.
    pub fn preload_label(ctx: &ScriptCtx<'_>, label: &str) -> Result<AssetGroupHandle, AssetError> {
        let seam = ctx.asset_seam();
        let raw = ctx.with_world(|world| (seam.preload_label)(world, label))?;
        Ok(AssetGroupHandle::adopt(raw, seam))
    }

    /// Load every asset in the content group `group_id`.
    pub fn load_group(ctx: &ScriptCtx<'_>, group_id: u32) -> Result<AssetGroupHandle, AssetError> {
        let seam = ctx.asset_seam();
        let raw = ctx.with_world(|world| (seam.load_group)(world, group_id))?;
        Ok(AssetGroupHandle::adopt(raw, seam))
    }

    /// Unload every cached asset carrying `label`, answering how many went.
    /// An asset still loading is left to finish, and handles scripts hold stay
    /// valid.
    pub fn unload_label(ctx: &ScriptCtx<'_>, label: &str) -> Result<usize, AssetError> {
        let seam = ctx.asset_seam();
        ctx.with_world(|world| (seam.unload_label)(world, label))
    }
}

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

use acacia_core::{Asset, AssetId};
use acacia_ecs::World;

use super::super::ScriptCtx;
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

    /// Load the asset the catalog files under `key`, as a `T`.
    ///
    /// The returned [`AssetHandle`] holds the asset resident until the last
    /// clone of it drops. Loading is asynchronous unless the asset is already
    /// resident, so a fresh handle is usually still
    /// [`AssetState::Loading`](acacia_core::AssetState::Loading); poll it with
    /// [`is_loaded`](AssetHandle::is_loaded) and read the payload once it
    /// arrives.
    ///
    /// # `T` is unchecked here
    ///
    /// A key names an asset the catalog may not have an entry for at all - the
    /// host resolves it and answers with a handle - so there is nothing to
    /// compare `T` against before the load. A wrong `T` therefore surfaces later,
    /// at [`bytes`](AssetHandle::bytes) or [`text`](AssetHandle::text), as
    /// [`AssetError::NotLoaded`]. Use
    /// [`load_asset_by_id`](Self::load_asset_by_id) where the claim matters: an
    /// id has a catalog type name to check it against.
    pub fn load_asset<T: Asset>(&self, key: &str) -> Result<AssetHandle<T>, AssetError> {
        let seam = self.asset_seam();
        let raw = self.with_world(|world| seam.load_key(world, key))?;
        match seam.asset_id(raw) {
            Ok(id) => Ok(AssetHandle::adopt(raw, id, seam)),
            Err(error) => {
                let _ = seam.release(raw);
                Err(error)
            }
        }
    }

    /// Load the asset with the stable id `id`, as a `T`, refusing the load when
    /// the catalog says `id` is not a `T` at all.
    ///
    /// The check is the catalog's type name for `id` against
    /// [`Asset::TYPE_NAME`], and a mismatch fails with
    /// [`AssetError::WrongType`] without taking a reference to anything. That
    /// makes this the entry to prefer wherever an id is available.
    pub fn load_asset_by_id<T: Asset>(&self, id: AssetId) -> Result<AssetHandle<T>, AssetError> {
        if Assets::get_catalog_type(self, id)? != T::TYPE_NAME {
            return Err(AssetError::WrongType);
        }
        let seam = self.asset_seam();
        let raw = self.with_world(|world| seam.load_id(world, id))?;
        Ok(AssetHandle::adopt(raw, id, seam))
    }
}

impl Assets {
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

//! A live asset reference that owns its share of the host's reference count.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;

use acacia_core::{Asset, AssetId, AssetRef, AssetState};

use super::{AssetError, AssetSeam};
use crate::behavior::{BehaviorStep, Wait};

/// One live reference to a loaded - or loading, or failed - asset, typed by the
/// asset `T` the script expects it to be.
///
/// A handle is what [`Assets::load`](super::Assets::load) and
/// [`Assets::get_loaded`](super::Assets::get_loaded) answer with. It
/// holds one reference in the host's asset handle table for as long as it is
/// alive: [`Clone`] takes another and [`Drop`] gives one back, so an asset stays
/// resident exactly as long as some script still names it.
///
/// # Why the handle carries the seam by value
///
/// [`AssetSeam`] is [`Copy`] and holds plain host function pointers, and the handle
/// stores a copy rather than borrowing one from a
/// [`ScriptCtx`](crate::ctx::ScriptCtx). That is deliberate: `Drop` runs wherever the
/// handle happens to die - after the callback returned, inside a script struct's
/// own field, in a collection outliving the dispatch - and has no context to ask
/// for the seam. A handle that could not reach the table would leak a host
/// reference for the life of the process, so it carries its own way back.
///
/// # `T` is a claim, not a proof
///
/// Nothing about the handle's existence proves the asset really is a `T`. The
/// host stores assets untyped and answers the payload accessors by *asking* for
/// the concrete type, so [`bytes`](Self::bytes) and [`text`](Self::text) answer
/// only for assets that really are `acacia_loader::Bytes` and
/// `acacia_loader::Text`; for anything else - including a `T` the asset simply
/// is not - the host answers [`AssetError::NotLoaded`]. [`Assets::load`](super::Assets::load)
/// and [`Assets::resolve`](super::Assets::resolve) check `T` against the catalog up front.
///
/// The payload accessors carry no bound naming those two types on purpose: the
/// bound would put `acacia-loader` in the signature, and the methods would then
/// vanish from a build without the `assets` feature instead of answering
/// [`AssetError::Unavailable`] like the rest of the surface.
pub struct AssetHandle<T: Asset> {
    raw: u64,
    asset_id: AssetId,
    seam: AssetSeam,
    _marker: PhantomData<fn() -> T>,
}

impl<T: Asset> AssetHandle<T> {
    /// Borrow the loaded payload through the owning host (the Rust twin of C#
    /// `AssetHandle<T>.Asset`). No loader handle or payload ownership crosses
    /// the boundary; the borrow ends with `read`.
    /// A key loaded as the wrong type answers `WrongType` before calling `read`.
    /// This requires identical Rust type identity in the host and caller.
    /// Separately built plugins with a different dependency graph can therefore
    /// receive `WrongType` even for an asset with the same catalog type name.
    pub fn asset<R>(&self, read: impl FnOnce(&T) -> R) -> Result<R, AssetError> {
        let mut read = Some(read);
        let mut result = Err(AssetError::NotLoaded);
        (self.seam.with_loaded)(self.raw, &mut |payload| {
            if let Some(read) = read.take() {
                result = payload.downcast_ref::<T>().map(read).ok_or(AssetError::WrongType);
            }
        })?;
        result
    }
    /// Overwrite `slot`, an `acacia_loader::Handle<T>`, with the host's loader
    /// handle for this asset, in the image that owns the table.
    ///
    /// A slot of another type fails with [`AssetError::WrongType`] and is left
    /// as it was.
    pub(crate) fn store_loader_handle(&self, slot: &mut dyn core::any::Any) -> Result<(), AssetError> {
        (self.seam.store_loader_handle)(self.raw, slot)
    }

    /// The script handle of `loader`, an `acacia_loader::UntypedHandle` of
    /// asset `asset_id`, in the table of the image `seam` reaches.
    pub(crate) fn of_loader_handle(
        loader: &dyn core::any::Any,
        asset_id: AssetId,
        seam: AssetSeam,
    ) -> Result<Self, AssetError> {
        (seam.adopt_loader_handle)(loader).map(|raw| Self::adopt(raw, asset_id, seam))
    }

    /// Adopt the reference `raw` already stands for.
    ///
    /// The caller must have just taken it - every load entry answers with a
    /// handle that already holds one reference - because the returned value
    /// gives exactly one back when it drops.
    pub(crate) fn adopt(raw: u64, asset_id: AssetId, seam: AssetSeam) -> Self {
        Self {
            raw,
            asset_id,
            seam,
            _marker: PhantomData,
        }
    }

    /// The stable asset reference this handle stands for.
    pub fn asset_ref(&self) -> AssetRef<T> {
        AssetRef::new(self.asset_id)
    }

    pub(super) fn spawn_node(
        &self,
        world: &acacia_ecs::World,
        options: super::SpawnOptions,
    ) -> Result<acacia_core::Entity, acacia_scripting_core::StatusCode> {
        (self.seam.spawn_node)(world, self.raw, options)
    }

    /// How far along the asset this handle stands for is.
    ///
    /// A handle the table no longer answers for reads as
    /// [`AssetState::Missing`] - "nothing answers to this asset" is exactly what
    /// a vanished entry means, and a script branching on the state has nothing
    /// else to do about it either way.
    pub fn state(&self) -> AssetState {
        self.seam.state(self.raw).unwrap_or(AssetState::Missing)
    }

    /// Whether the asset is resident and readable.
    pub fn is_loaded(&self) -> bool {
        self.state() == AssetState::Loaded
    }

    /// Whether the asset has reached a terminal state (`Loaded`, `Failed`, or `Missing`).
    pub fn is_done(&self) -> bool {
        matches!(
            self.state(),
            AssetState::Loaded | AssetState::Failed | AssetState::Missing
        )
    }

    /// Whether the asset failed to load or is missing.
    pub fn has_failed(&self) -> bool {
        matches!(self.state(), AssetState::Failed | AssetState::Missing)
    }

    /// Wait until this asset reaches a terminal state ([`is_done`](Self::is_done)).
    ///
    /// Twin of C# `AssetHandle<T>.Ready`: clones the handle so the asset stays
    /// resident while the behavior waits, resumes immediately when already done,
    /// and otherwise polls once per `Update` frame until done.
    pub fn ready(&self) -> BehaviorStep {
        let handle = self.clone();
        Wait::until_condition(move || handle.is_done())
    }

    /// The fraction of this asset that has arrived, from 0.0 to 1.0.
    ///
    /// An asset is all or nothing, so this is 1.0 once loaded and 0.0 before -
    /// including for a handle the table no longer answers for.
    pub fn progress(&self) -> f32 {
        self.seam.progress(self.raw).unwrap_or(0.0)
    }

    /// The message of the load error this handle carries, if it carries one.
    ///
    /// `None` covers both "the load did not fail" and "the table no longer
    /// answers for this handle": neither has a message to report, and the seam
    /// distinguishes them through [`state`](Self::state) already.
    pub fn error(&self) -> Option<String> {
        let mut message = String::new();
        match self.seam.error_message(self.raw, &mut message) {
            Ok(true) => Some(message),
            Ok(false) | Err(_) => None,
        }
    }

    /// The bytes of the loaded binary payload.
    ///
    /// Fails with [`AssetError::NotLoaded`] when the asset has not arrived or is
    /// not `acacia_loader::Bytes` - see the [type docs](Self#t-is-a-claim-not-a-proof).
    pub fn bytes(&self) -> Result<Vec<u8>, AssetError> {
        // The buffer is allocated and freed on this side of the image boundary,
        // which is the whole reason the seam takes an out-parameter.
        let mut bytes = Vec::new();
        self.seam.binary_bytes(self.raw, &mut bytes)?;
        Ok(bytes)
    }

    /// The loaded text payload.
    ///
    /// Fails with [`AssetError::NotLoaded`] when the asset has not arrived or is
    /// not `acacia_loader::Text` - see the [type docs](Self#t-is-a-claim-not-a-proof).
    pub fn text(&self) -> Result<String, AssetError> {
        // Allocated here and freed here, as in `bytes`.
        let mut text = String::new();
        self.seam.text(self.raw, &mut text)?;
        Ok(text)
    }
}

impl<T: Asset> Clone for AssetHandle<T> {
    /// Take one more reference to the same asset, so the clone keeps it
    /// resident on its own.
    ///
    /// A refused `add_ref` is swallowed rather than panicking, and stays
    /// balanced: the host refuses only when its entry is gone or already at
    /// zero, and releasing such an entry is itself a no-op, so the clone's
    /// `Drop` gives back exactly what this took - nothing.
    fn clone(&self) -> Self {
        let _ = self.seam.add_ref(self.raw);
        Self {
            raw: self.raw,
            asset_id: self.asset_id,
            seam: self.seam,
            _marker: PhantomData,
        }
    }
}

impl<T: Asset> Drop for AssetHandle<T> {
    /// Give back the one reference this handle held; the host forgets the asset
    /// once the last one goes.
    fn drop(&mut self) {
        // A drop has nowhere to report a failure and must not panic, and a
        // refusal means the reference is already gone - which is the outcome
        // asked for.
        let _ = self.seam.release(self.raw);
    }
}

impl<T: Asset> fmt::Debug for AssetHandle<T> {
    /// Names the host handle and the asset type claimed for it. Written by hand
    /// because `T` is only ever a marker here and need not be [`Debug`] itself.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AssetHandle")
            .field("raw", &self.raw)
            .field("asset_id", &self.asset_id)
            .field("type_name", &T::TYPE_NAME)
            .finish()
    }
}

//! Script-facing owned runtime composite skin ([`RuntimeSkin2D`]) backed by the
//! host-owned [`RuntimeSkinTable2D`] vtable so plugin dylibs never touch
//! process-global statics or drop host `Handle<Sprite>` pins across images.

use std::fmt;
#[cfg(feature = "native-scripts")]
use std::sync::Arc;
use std::sync::Weak;

use super::skin::{RuntimeSkinHandle2D, RuntimeSkinStore2D, RuntimeSkinStoreError};
#[cfg(feature = "native-scripts")]
use super::skin::{RuntimeSkinPin2D, RuntimeSkinTable2D};
use super::types::SlotIndex;

/// Why an operation on a [`RuntimeSkin2D`] failed.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeSkin2DError {
    /// The world has no [`super::RuntimeSkinTable2D`] resource.
    NoSkinStore,
    /// The supplied skeleton or skin asset reference is empty.
    EmptyAsset,
    /// The asset server could not resolve or has not loaded the referenced asset.
    UnresolvedAsset,
    /// The source skin targets a different [`super::Skeleton2D`] than this composite skin.
    SkeletonMismatch,
    /// The composite skin handle was already released or is invalid.
    SkinNotFound,
    /// The requested `(slot, entry_name)` does not exist in the source skin.
    SlotEntryNotFound,
    /// The runtime skin table or entry limit was reached.
    CapacityExceeded,
    /// The owning world was dropped before this operation ran.
    WorldDropped,
}

impl From<RuntimeSkinStoreError> for RuntimeSkin2DError {
    fn from(err: RuntimeSkinStoreError) -> Self {
        match err {
            RuntimeSkinStoreError::SkinNotFound => Self::SkinNotFound,
            RuntimeSkinStoreError::SkeletonMismatch => Self::SkeletonMismatch,
            RuntimeSkinStoreError::SlotEntryNotFound => Self::SlotEntryNotFound,
            RuntimeSkinStoreError::CapacityExceeded => Self::CapacityExceeded,
        }
    }
}

impl fmt::Display for RuntimeSkin2DError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSkinStore => "the world has no RuntimeSkinTable2D store",
            Self::EmptyAsset => "the skeleton or skin asset reference is empty",
            Self::UnresolvedAsset => "the referenced skeleton or skin asset is not loaded",
            Self::SkeletonMismatch => "the source skin belongs to a different Skeleton2D",
            Self::SkinNotFound => "the runtime skin handle is invalid or already released",
            Self::SlotEntryNotFound => "the source skin has no attachment for that slot and name",
            Self::CapacityExceeded => "runtime skin table or entry capacity exceeded",
            Self::WorldDropped => "the world owning this RuntimeSkin2D was dropped",
        })
    }
}

impl std::error::Error for RuntimeSkin2DError {}

/// Owned runtime composite skin combining attachments, bones, and constraints
/// from multiple [`super::Skin2D`] assets (for equipment, costumes, etc.).
///
/// Dropping this handle releases its entry inside the host's
/// [`super::RuntimeSkinTable2D`].
#[derive(Debug)]
pub struct RuntimeSkin2D {
    store: Weak<dyn RuntimeSkinStore2D>,
    handle: RuntimeSkinHandle2D,
}

impl Drop for RuntimeSkin2D {
    fn drop(&mut self) {
        if self.handle.is_valid()
            && let Some(store) = self.store.upgrade()
        {
            let _ = store.release(self.handle);
        }
        self.handle = RuntimeSkinHandle2D::INVALID;
    }
}

impl RuntimeSkin2D {
    /// What an animator of the world that owns `table` holds to show this
    /// skin, or `None` when the skin was made in another world.
    #[cfg(feature = "native-scripts")]
    pub(crate) fn pin_binding(
        &self,
        table: &RuntimeSkinTable2D,
    ) -> Option<(RuntimeSkinHandle2D, Arc<RuntimeSkinPin2D>)> {
        if !Weak::ptr_eq(&self.store, &table.weak_store()) {
            return None;
        }
        let pin = self.store.upgrade()?.pin_binding(&self.store, self.handle).ok()?;
        Some((self.handle, pin))
    }

    /// Removes the attachment entry at `(slot, entry_name)`, returning `true`
    /// if an entry was removed.
    pub fn remove_slot_entry(&mut self, slot: SlotIndex, entry_name: &str) -> Result<bool, RuntimeSkin2DError> {
        let store = self.store.upgrade().ok_or(RuntimeSkin2DError::WorldDropped)?;
        store
            .remove_slot_entry(self.handle, slot.value, entry_name)
            .map_err(Into::into)
    }

    /// Clears all entries, bones, and constraints from this composite skin.
    pub fn clear(&mut self) -> Result<(), RuntimeSkin2DError> {
        let store = self.store.upgrade().ok_or(RuntimeSkin2DError::WorldDropped)?;
        store.clear(self.handle).map_err(Into::into)
    }
}

#[cfg(feature = "native-scripts")]
mod native_script {
    use acacia_core::AssetRef;
    use acacia_script_host::access::{CallAccess, layout_claim};
    use acacia_script_host::ctx::{Assets, ScriptCtx};
    use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, LayoutClaim};

    use super::{RuntimeSkin2D, RuntimeSkin2DError};
    use crate::skeleton::{RuntimeSkinData2D, RuntimeSkinTable2D, Skeleton2D, Skin2D, SlotIndex};

    impl CallAccess for RuntimeSkin2D {
        const READ: &'static [LayoutClaim] = &[layout_claim::<RuntimeSkinTable2D>(
            "RuntimeSkinTable2D",
            CLAIM_AXIS_RESOURCE_READ,
        )];
        const WRITE: &'static [LayoutClaim] = &[];
    }

    impl RuntimeSkin2D {
        /// Creates a new empty composite skin targeting `skeleton`.
        pub fn new(ctx: &ScriptCtx<'_>, skeleton: AssetRef<Skeleton2D>) -> Result<Self, RuntimeSkin2DError> {
            if skeleton.is_nil() {
                return Err(RuntimeSkin2DError::EmptyAsset);
            }
            let table = ctx
                .resource::<RuntimeSkinTable2D>()
                .ok_or(RuntimeSkin2DError::NoSkinStore)?;
            let handle = table
                .insert(RuntimeSkinData2D::new(skeleton.id()))
                .ok_or(RuntimeSkin2DError::CapacityExceeded)?;
            Ok(Self {
                store: table.weak_store(),
                handle,
            })
        }

        /// Merges all attachments, required bones, and constraints from `skin`.
        pub fn add_skin(&mut self, ctx: &ScriptCtx<'_>, skin: AssetRef<Skin2D>) -> Result<(), RuntimeSkin2DError> {
            if skin.is_nil() {
                return Err(RuntimeSkin2DError::EmptyAsset);
            }
            let store = self.store.upgrade().ok_or(RuntimeSkin2DError::WorldDropped)?;
            let asset = Assets::load(ctx, skin).map_err(|_| RuntimeSkin2DError::UnresolvedAsset)?;
            asset
                .asset(|loaded| store.add_skin(self.handle, loaded).map_err(RuntimeSkin2DError::from))
                .map_err(|_| RuntimeSkin2DError::UnresolvedAsset)?
        }

        /// Copies one `(slot, entry_name)` attachment entry from `source_skin`.
        pub fn copy_slot_entry(
            &mut self,
            ctx: &ScriptCtx<'_>,
            slot: SlotIndex,
            entry_name: &str,
            source_skin: AssetRef<Skin2D>,
        ) -> Result<(), RuntimeSkin2DError> {
            if source_skin.is_nil() {
                return Err(RuntimeSkin2DError::EmptyAsset);
            }
            let store = self.store.upgrade().ok_or(RuntimeSkin2DError::WorldDropped)?;
            let asset = Assets::load(ctx, source_skin).map_err(|_| RuntimeSkin2DError::UnresolvedAsset)?;
            asset
                .asset(|loaded| {
                    store
                        .copy_slot_entry(self.handle, slot.value, entry_name, loaded)
                        .map_err(RuntimeSkin2DError::from)
                })
                .map_err(|_| RuntimeSkin2DError::UnresolvedAsset)?
        }
    }
}

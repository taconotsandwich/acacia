//! Script-facing owned runtime composite skin ([`CustomSkin2D`]) backed by the
//! host-owned [`CustomSkinTable2D`] vtable so plugin dylibs never touch
//! process-global statics or drop host `Handle<Sprite>` pins across images.

use std::fmt;
#[cfg(any(test, feature = "render"))]
use std::sync::Arc;
use std::sync::Weak;

#[cfg(any(test, feature = "render"))]
use super::skin::CustomSkinPin2D;
use super::skin::{CustomSkinHandle2D, CustomSkinStore2D, CustomSkinStoreError};
use super::types::SlotIndex;

/// Why an operation on a [`CustomSkin2D`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomSkin2DError {
    /// The world has no [`super::CustomSkinTable2D`] resource.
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
    /// The custom skin table or entry limit was reached.
    CapacityExceeded,
    /// The owning world was dropped before this operation ran.
    WorldDropped,
}

impl From<CustomSkinStoreError> for CustomSkin2DError {
    fn from(err: CustomSkinStoreError) -> Self {
        match err {
            CustomSkinStoreError::SkinNotFound => Self::SkinNotFound,
            CustomSkinStoreError::SkeletonMismatch => Self::SkeletonMismatch,
            CustomSkinStoreError::SlotEntryNotFound => Self::SlotEntryNotFound,
            CustomSkinStoreError::CapacityExceeded => Self::CapacityExceeded,
        }
    }
}

impl fmt::Display for CustomSkin2DError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSkinStore => "the world has no CustomSkinTable2D store",
            Self::EmptyAsset => "the skeleton or skin asset reference is empty",
            Self::UnresolvedAsset => "the referenced skeleton or skin asset is not loaded",
            Self::SkeletonMismatch => "the source skin belongs to a different Skeleton2D",
            Self::SkinNotFound => "the custom skin handle is invalid or already released",
            Self::SlotEntryNotFound => "the source skin has no attachment for that slot and name",
            Self::CapacityExceeded => "custom skin table or entry capacity exceeded",
            Self::WorldDropped => "the world owning this CustomSkin2D was dropped",
        })
    }
}

impl std::error::Error for CustomSkin2DError {}

/// Owned runtime composite skin combining attachments, bones, and constraints
/// from multiple [`super::Skin2D`] assets (for equipment, costumes, etc.).
///
/// Dropping this handle releases its entry inside the host's
/// [`super::CustomSkinTable2D`].
#[derive(Debug)]
pub struct CustomSkin2D {
    store: Weak<dyn CustomSkinStore2D>,
    handle: CustomSkinHandle2D,
}

impl Drop for CustomSkin2D {
    fn drop(&mut self) {
        if self.handle.is_valid()
            && let Some(store) = self.store.upgrade()
        {
            let _ = store.release(self.handle);
        }
        self.handle = CustomSkinHandle2D::INVALID;
    }
}

impl CustomSkin2D {
    #[cfg(any(test, feature = "render"))]
    pub(crate) fn handle(&self) -> CustomSkinHandle2D {
        self.handle
    }

    #[cfg(any(test, feature = "render"))]
    pub(crate) fn pin_binding(&self) -> Option<Arc<CustomSkinPin2D>> {
        let store = self.store.upgrade()?;
        store.pin_binding(&self.store, self.handle).ok()
    }

    /// Removes the attachment entry at `(slot, entry_name)`, returning `true`
    /// if an entry was removed.
    pub fn remove_slot_entry(&mut self, slot: SlotIndex, entry_name: &str) -> Result<bool, CustomSkin2DError> {
        let store = self.store.upgrade().ok_or(CustomSkin2DError::WorldDropped)?;
        store
            .remove_slot_entry(self.handle, slot.value, entry_name)
            .map_err(Into::into)
    }

    /// Clears all entries, bones, and constraints from this composite skin.
    pub fn clear(&mut self) -> Result<(), CustomSkin2DError> {
        let store = self.store.upgrade().ok_or(CustomSkin2DError::WorldDropped)?;
        store.clear(self.handle).map_err(Into::into)
    }
}

#[cfg(feature = "native-scripts")]
mod native_script {
    use acacia_core::AssetRef;
    use acacia_script_host::access::{CallAccess, layout_claim};
    use acacia_script_host::ctx::ScriptCtx;
    use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, LayoutClaim};

    use super::{CustomSkin2D, CustomSkin2DError};
    use crate::skeleton::{CustomSkinData2D, CustomSkinTable2D, Skeleton2D, Skin2D, SlotIndex};

    impl CallAccess for CustomSkin2D {
        const READ: &'static [LayoutClaim] = &[layout_claim::<CustomSkinTable2D>(
            "CustomSkinTable2D",
            CLAIM_AXIS_RESOURCE_READ,
        )];
        const WRITE: &'static [LayoutClaim] = &[];
    }

    impl CustomSkin2D {
        /// Creates a new empty composite skin targeting `skeleton`.
        pub fn new(ctx: &ScriptCtx<'_>, skeleton: AssetRef<Skeleton2D>) -> Result<Self, CustomSkin2DError> {
            if skeleton.is_nil() {
                return Err(CustomSkin2DError::EmptyAsset);
            }
            let table = ctx
                .resource::<CustomSkinTable2D>()
                .ok_or(CustomSkin2DError::NoSkinStore)?;
            let handle = table
                .insert(CustomSkinData2D::new(skeleton.id()))
                .ok_or(CustomSkin2DError::CapacityExceeded)?;
            Ok(Self {
                store: table.weak_store(),
                handle,
            })
        }

        /// Merges all attachments, required bones, and constraints from `skin`.
        pub fn add_skin(&mut self, ctx: &ScriptCtx<'_>, skin: AssetRef<Skin2D>) -> Result<(), CustomSkin2DError> {
            if skin.is_nil() {
                return Err(CustomSkin2DError::EmptyAsset);
            }
            let store = self.store.upgrade().ok_or(CustomSkin2DError::WorldDropped)?;
            let asset = ctx
                .load_asset_by_id::<Skin2D>(skin.id())
                .map_err(|_| CustomSkin2DError::UnresolvedAsset)?;
            asset
                .asset(|loaded| store.add_skin(self.handle, loaded).map_err(CustomSkin2DError::from))
                .map_err(|_| CustomSkin2DError::UnresolvedAsset)?
        }

        /// Copies one `(slot, entry_name)` attachment entry from `source_skin`.
        pub fn copy_slot_entry(
            &mut self,
            ctx: &ScriptCtx<'_>,
            slot: SlotIndex,
            entry_name: &str,
            source_skin: AssetRef<Skin2D>,
        ) -> Result<(), CustomSkin2DError> {
            if source_skin.is_nil() {
                return Err(CustomSkin2DError::EmptyAsset);
            }
            let store = self.store.upgrade().ok_or(CustomSkin2DError::WorldDropped)?;
            let asset = ctx
                .load_asset_by_id::<Skin2D>(source_skin.id())
                .map_err(|_| CustomSkin2DError::UnresolvedAsset)?;
            asset
                .asset(|loaded| {
                    store
                        .copy_slot_entry(self.handle, slot.value, entry_name, loaded)
                        .map_err(CustomSkin2DError::from)
                })
                .map_err(|_| CustomSkin2DError::UnresolvedAsset)?
        }
    }
}

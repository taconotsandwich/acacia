//! Immutable `Skin2D` tables and generational [`acacia_core::SlotTable`]-backed
//! runtime mix-and-match `RuntimeSkinData2D`.

use std::fmt;
use std::sync::{Arc, Mutex, Weak};

use acacia_core::{Asset, AssetId, Resource, SlotTable};
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;
use serde::{Deserialize, Serialize};

use super::attachment::{Attachment2D, ResolvedAttachment2D, SkinEntryKey};
use super::types::{MAX_SKIN_ENTRIES_2D, SKELETON2D_FORMAT_VERSION, SkeletonValidationError};

/// One stored `(slot, name) -> Attachment2D` row in a [`StoredSkin2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSkinEntry2D {
    pub slot: u16,
    pub name: String,
    pub attachment: Attachment2D,
}

/// On-disk payload of a standalone or embedded 2D skin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSkin2D {
    pub version: u32,
    pub name: String,
    pub skeleton: AssetId,
    pub bones: Vec<u16>,
    pub ik_constraints: Vec<u16>,
    pub transform_constraints: Vec<u16>,
    pub path_constraints: Vec<u16>,
    pub physics_constraints: Vec<u16>,
    pub entries: Vec<StoredSkinEntry2D>,
}

/// Runtime-resolved skin entry ordered by `(slot, name)` for deterministic binary search.
#[derive(Debug, Clone)]
pub struct ResolvedSkinEntry2D {
    pub key: SkinEntryKey,
    pub attachment: ResolvedAttachment2D,
}

#[derive(Debug, Clone, Copy)]
pub struct SkeletonCounts2D {
    pub bones: u16,
    pub slots: u16,
    pub ik_constraints: u16,
    pub transform_constraints: u16,
    pub path_constraints: u16,
    pub physics_constraints: u16,
}

/// Immutable runtime 2D skin asset (`acacia.animation2d.skin2d`).
#[derive(Debug, Clone)]
pub struct Skin2D {
    name: String,
    skeleton: AssetId,
    bones: Vec<u16>,
    ik_constraints: Vec<u16>,
    transform_constraints: Vec<u16>,
    path_constraints: Vec<u16>,
    physics_constraints: Vec<u16>,
    entries: Vec<ResolvedSkinEntry2D>,
    sprite_dependencies: Vec<AssetId>,
}

impl Resource for Skin2D {}

impl Asset for Skin2D {
    const TYPE_NAME: &'static str = "acacia.animation2d.skin2d";
}

impl Skin2D {
    pub(crate) fn from_stored(
        stored: &StoredSkin2D,
        counts: Option<SkeletonCounts2D>,
    ) -> Result<Self, SkeletonValidationError> {
        if stored.version != SKELETON2D_FORMAT_VERSION {
            return Err(SkeletonValidationError::UnsupportedVersion(stored.version));
        }
        if stored.entries.len() > MAX_SKIN_ENTRIES_2D {
            return Err(SkeletonValidationError::TooManySkinEntries(stored.entries.len()));
        }
        let max_bones = counts.map_or(u16::MAX, |c| c.bones);
        let max_slots = counts.map_or(u16::MAX, |c| c.slots);
        if let Some(c) = counts {
            if let Some(&b) = stored.bones.iter().find(|&&b| b >= c.bones) {
                return Err(SkeletonValidationError::SkinBoneOutOfRange(b));
            }
            if let Some(&idx) = stored.ik_constraints.iter().find(|&&i| i >= c.ik_constraints) {
                return Err(SkeletonValidationError::SkinConstraintOutOfRange(idx));
            }
            if let Some(&idx) = stored
                .transform_constraints
                .iter()
                .find(|&&i| i >= c.transform_constraints)
            {
                return Err(SkeletonValidationError::SkinConstraintOutOfRange(idx));
            }
            if let Some(&idx) = stored.path_constraints.iter().find(|&&i| i >= c.path_constraints) {
                return Err(SkeletonValidationError::SkinConstraintOutOfRange(idx));
            }
            if let Some(&idx) = stored.physics_constraints.iter().find(|&&i| i >= c.physics_constraints) {
                return Err(SkeletonValidationError::SkinConstraintOutOfRange(idx));
            }
        }

        let mut sprite_dependencies = Vec::new();
        let mut register_sprite = |id: AssetId| {
            sprite_dependencies.push(id);
            Handle::<Sprite>::new(id)
        };

        let mut entries = Vec::with_capacity(stored.entries.len());
        for entry in &stored.entries {
            if entry.slot >= max_slots {
                return Err(SkeletonValidationError::SkinSlotOutOfRange(entry.slot));
            }
            if entry.name.is_empty() {
                return Err(SkeletonValidationError::EmptySkinEntryName(entry.slot));
            }
            let resolved = entry.attachment.validate_and_resolve(
                entry.slot,
                &entry.name,
                max_bones,
                max_slots,
                &mut register_sprite,
            )?;
            entries.push(ResolvedSkinEntry2D {
                key: SkinEntryKey {
                    slot: entry.slot,
                    name: entry.name.clone(),
                },
                attachment: resolved,
            });
        }
        entries.sort_by(|a, b| a.key.cmp(&b.key));
        for pair in entries.windows(2) {
            if pair[0].key == pair[1].key {
                return Err(SkeletonValidationError::DuplicateSkinEntry {
                    slot: pair[0].key.slot,
                    name: pair[0].key.name.clone(),
                });
            }
        }

        sprite_dependencies.sort_unstable_by_key(AssetId::value);
        sprite_dependencies.dedup();

        Ok(Self {
            name: stored.name.clone(),
            skeleton: stored.skeleton,
            bones: dedup_sorted(&stored.bones),
            ik_constraints: dedup_sorted(&stored.ik_constraints),
            transform_constraints: dedup_sorted(&stored.transform_constraints),
            path_constraints: dedup_sorted(&stored.path_constraints),
            physics_constraints: dedup_sorted(&stored.physics_constraints),
            entries,
            sprite_dependencies,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn skeleton_id(&self) -> AssetId {
        self.skeleton
    }

    pub(crate) fn bones(&self) -> &[u16] {
        &self.bones
    }

    pub(crate) fn ik_constraints(&self) -> &[u16] {
        &self.ik_constraints
    }

    pub(crate) fn transform_constraints(&self) -> &[u16] {
        &self.transform_constraints
    }

    pub(crate) fn path_constraints(&self) -> &[u16] {
        &self.path_constraints
    }

    pub(crate) fn physics_constraints(&self) -> &[u16] {
        &self.physics_constraints
    }

    pub(crate) fn entries(&self) -> &[ResolvedSkinEntry2D] {
        &self.entries
    }

    pub(crate) fn sprite_dependencies(&self) -> &[AssetId] {
        &self.sprite_dependencies
    }

    pub(crate) fn attachment(&self, slot: u16, name: &str) -> Option<&ResolvedAttachment2D> {
        self.entries
            .binary_search_by(|entry| {
                entry
                    .key
                    .slot
                    .cmp(&slot)
                    .then_with(|| entry.key.name.as_str().cmp(name))
            })
            .ok()
            .map(|idx| &self.entries[idx].attachment)
    }
}

/// Generational handle into [`RuntimeSkinTable2D`]. Generation `0` is `INVALID`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RuntimeSkinHandle2D {
    index: u32,
    generation: u32,
}

impl RuntimeSkinHandle2D {
    pub const INVALID: Self = Self {
        index: 0,
        generation: 0,
    };

    pub const fn is_valid(self) -> bool {
        self.generation != 0
    }

    pub const fn to_raw(self) -> u64 {
        ((self.generation as u64) << 32) | (self.index as u64)
    }

    pub const fn from_raw(raw: u64) -> Self {
        Self {
            index: raw as u32,
            generation: (raw >> 32) as u32,
        }
    }
}

/// Refcounted binding token held by every [`crate::Animator2D`] and checkpoint
/// snapshot bound to a runtime [`super::RuntimeSkin2D`].
///
/// While at least one [`Arc<RuntimeSkinPin2D>`] exists, a managed GC finalizer
/// (`release_finalized`) marks the slot ownerless without removing its data;
/// dropping the last pin then frees the slot automatically. An explicit
/// `Dispose()` / Rust `Drop` (`release`) removes the slot immediately.
#[derive(Debug)]
pub struct RuntimeSkinPin2D {
    store: Weak<dyn RuntimeSkinStore2D>,
    handle: RuntimeSkinHandle2D,
}

impl Drop for RuntimeSkinPin2D {
    fn drop(&mut self) {
        if let Some(store) = self.store.upgrade() {
            store.on_last_pin_dropped(self.handle);
        }
    }
}

/// Process-unique FFI owner entry holding a weak store handle and a
/// [`RuntimeSkinHandle2D`] without pinning the world or triggering `Drop` on
/// clone.
#[derive(Debug, Clone)]
pub struct RuntimeSkinOwnerRef2D {
    store: Weak<dyn RuntimeSkinStore2D>,
    handle: RuntimeSkinHandle2D,
}

impl RuntimeSkinOwnerRef2D {
    pub fn is_world_alive(&self) -> bool {
        self.store.strong_count() > 0
    }

    pub fn belongs_to_table(&self, table: &RuntimeSkinTable2D) -> bool {
        Weak::ptr_eq(&self.store, &table.weak_store())
    }

    pub fn handle(&self) -> RuntimeSkinHandle2D {
        self.handle
    }

    pub fn add_skin(&self, skin: &Skin2D) -> Result<(), super::RuntimeSkin2DError> {
        let store = self.store.upgrade().ok_or(super::RuntimeSkin2DError::WorldDropped)?;
        store.add_skin(self.handle, skin).map_err(Into::into)
    }

    pub fn copy_slot_entry(
        &self,
        slot: u16,
        entry_name: &str,
        source_skin: &Skin2D,
    ) -> Result<(), super::RuntimeSkin2DError> {
        let store = self.store.upgrade().ok_or(super::RuntimeSkin2DError::WorldDropped)?;
        store
            .copy_slot_entry(self.handle, slot, entry_name, source_skin)
            .map_err(Into::into)
    }

    pub fn remove_slot_entry(&self, slot: u16, entry_name: &str) -> Result<bool, super::RuntimeSkin2DError> {
        let store = self.store.upgrade().ok_or(super::RuntimeSkin2DError::WorldDropped)?;
        store
            .remove_slot_entry(self.handle, slot, entry_name)
            .map_err(Into::into)
    }

    pub fn clear(&self) -> Result<(), super::RuntimeSkin2DError> {
        let store = self.store.upgrade().ok_or(super::RuntimeSkin2DError::WorldDropped)?;
        store.clear(self.handle).map_err(Into::into)
    }

    pub fn pin_binding(&self) -> Result<(RuntimeSkinHandle2D, Arc<RuntimeSkinPin2D>), super::RuntimeSkin2DError> {
        let store = self.store.upgrade().ok_or(super::RuntimeSkin2DError::WorldDropped)?;
        let pin = store.pin_binding(&self.store, self.handle)?;
        Ok((self.handle, pin))
    }

    pub fn release_explicit(&self) {
        if self.handle.is_valid()
            && let Some(store) = self.store.upgrade()
        {
            let _ = store.release(self.handle);
        }
    }

    pub fn release_finalized(&self) {
        if self.handle.is_valid()
            && let Some(store) = self.store.upgrade()
        {
            store.release_finalized(self.handle);
        }
    }
}

/// Host-side vtable backing [`RuntimeSkinTable2D`] and owned [`super::RuntimeSkin2D`]
/// handles so plugin dylibs never mutate or drop host-allocated `Handle<Sprite>`
/// entries across image boundaries.
pub(crate) trait RuntimeSkinStore2D: Send + Sync + fmt::Debug {
    fn len(&self) -> usize;
    fn insert(&self, skin: RuntimeSkinData2D) -> Option<RuntimeSkinHandle2D>;
    fn get(&self, handle: RuntimeSkinHandle2D) -> Option<Arc<RuntimeSkinData2D>>;
    fn add_skin(&self, handle: RuntimeSkinHandle2D, skin: &Skin2D) -> Result<(), RuntimeSkinStoreError>;
    fn copy_slot_entry(
        &self,
        handle: RuntimeSkinHandle2D,
        slot: u16,
        entry_name: &str,
        source_skin: &Skin2D,
    ) -> Result<(), RuntimeSkinStoreError>;
    fn remove_slot_entry(
        &self,
        handle: RuntimeSkinHandle2D,
        slot: u16,
        entry_name: &str,
    ) -> Result<bool, RuntimeSkinStoreError>;
    fn clear(&self, handle: RuntimeSkinHandle2D) -> Result<(), RuntimeSkinStoreError>;
    fn pin_binding(
        &self,
        self_weak: &Weak<dyn RuntimeSkinStore2D>,
        handle: RuntimeSkinHandle2D,
    ) -> Result<Arc<RuntimeSkinPin2D>, RuntimeSkinStoreError>;
    fn release(&self, handle: RuntimeSkinHandle2D) -> Option<RuntimeSkinData2D>;
    fn release_finalized(&self, handle: RuntimeSkinHandle2D);
    fn on_last_pin_dropped(&self, handle: RuntimeSkinHandle2D);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuntimeSkinStoreError {
    SkinNotFound,
    SkeletonMismatch,
    SlotEntryNotFound,
    CapacityExceeded,
}

#[derive(Debug)]
struct RuntimeSkinSlot2D {
    data: Arc<RuntimeSkinData2D>,
    binding_pin: Weak<RuntimeSkinPin2D>,
    owner_alive: bool,
}

#[derive(Debug, Default)]
struct HostRuntimeSkinStore2D {
    slots: Mutex<SlotTable<RuntimeSkinSlot2D>>,
}

impl RuntimeSkinStore2D for HostRuntimeSkinStore2D {
    fn len(&self) -> usize {
        self.slots.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    fn insert(&self, skin: RuntimeSkinData2D) -> Option<RuntimeSkinHandle2D> {
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let (index, generation) = slots.insert(RuntimeSkinSlot2D {
            data: Arc::new(skin),
            binding_pin: Weak::new(),
            owner_alive: true,
        })?;
        Some(RuntimeSkinHandle2D { index, generation })
    }

    fn get(&self, handle: RuntimeSkinHandle2D) -> Option<Arc<RuntimeSkinData2D>> {
        if !handle.is_valid() {
            return None;
        }
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots
            .get(handle.index, handle.generation)
            .ok()
            .map(|slot| Arc::clone(&slot.data))
    }

    fn add_skin(&self, handle: RuntimeSkinHandle2D, skin: &Skin2D) -> Result<(), RuntimeSkinStoreError> {
        if !handle.is_valid() {
            return Err(RuntimeSkinStoreError::SkinNotFound);
        }
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let slot = slots
            .get_mut(handle.index, handle.generation)
            .map_err(|_| RuntimeSkinStoreError::SkinNotFound)?;
        Arc::make_mut(&mut slot.data).add_skin(skin).map_err(|err| match err {
            SkeletonValidationError::SkinSkeletonMismatch => RuntimeSkinStoreError::SkeletonMismatch,
            _ => RuntimeSkinStoreError::CapacityExceeded,
        })
    }

    fn copy_slot_entry(
        &self,
        handle: RuntimeSkinHandle2D,
        slot_idx: u16,
        entry_name: &str,
        source_skin: &Skin2D,
    ) -> Result<(), RuntimeSkinStoreError> {
        if !handle.is_valid() {
            return Err(RuntimeSkinStoreError::SkinNotFound);
        }
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let slot = slots
            .get_mut(handle.index, handle.generation)
            .map_err(|_| RuntimeSkinStoreError::SkinNotFound)?;
        match Arc::make_mut(&mut slot.data).copy_slot_entry(slot_idx, entry_name, source_skin) {
            Ok(true) => Ok(()),
            Ok(false) => Err(RuntimeSkinStoreError::SlotEntryNotFound),
            Err(SkeletonValidationError::SkinSkeletonMismatch) => Err(RuntimeSkinStoreError::SkeletonMismatch),
            Err(_) => Err(RuntimeSkinStoreError::CapacityExceeded),
        }
    }

    fn remove_slot_entry(
        &self,
        handle: RuntimeSkinHandle2D,
        slot_idx: u16,
        entry_name: &str,
    ) -> Result<bool, RuntimeSkinStoreError> {
        if !handle.is_valid() {
            return Err(RuntimeSkinStoreError::SkinNotFound);
        }
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let slot = slots
            .get_mut(handle.index, handle.generation)
            .map_err(|_| RuntimeSkinStoreError::SkinNotFound)?;
        Ok(Arc::make_mut(&mut slot.data).remove_slot_entry(slot_idx, entry_name))
    }

    fn clear(&self, handle: RuntimeSkinHandle2D) -> Result<(), RuntimeSkinStoreError> {
        if !handle.is_valid() {
            return Err(RuntimeSkinStoreError::SkinNotFound);
        }
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let slot = slots
            .get_mut(handle.index, handle.generation)
            .map_err(|_| RuntimeSkinStoreError::SkinNotFound)?;
        Arc::make_mut(&mut slot.data).clear();
        Ok(())
    }

    fn pin_binding(
        &self,
        self_weak: &Weak<dyn RuntimeSkinStore2D>,
        handle: RuntimeSkinHandle2D,
    ) -> Result<Arc<RuntimeSkinPin2D>, RuntimeSkinStoreError> {
        if !handle.is_valid() {
            return Err(RuntimeSkinStoreError::SkinNotFound);
        }
        let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let slot = slots
            .get_mut(handle.index, handle.generation)
            .map_err(|_| RuntimeSkinStoreError::SkinNotFound)?;
        if let Some(pin) = slot.binding_pin.upgrade() {
            return Ok(pin);
        }
        let pin = Arc::new(RuntimeSkinPin2D {
            store: Weak::clone(self_weak),
            handle,
        });
        slot.binding_pin = Arc::downgrade(&pin);
        Ok(pin)
    }

    fn release(&self, handle: RuntimeSkinHandle2D) -> Option<RuntimeSkinData2D> {
        if !handle.is_valid() {
            return None;
        }
        let removed = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.remove(handle.index, handle.generation).ok()
        };
        removed.map(|slot| Arc::unwrap_or_clone(slot.data))
    }

    fn release_finalized(&self, handle: RuntimeSkinHandle2D) {
        if !handle.is_valid() {
            return;
        }
        let removed = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            let Ok(slot) = slots.get_mut(handle.index, handle.generation) else {
                return;
            };
            slot.owner_alive = false;
            if slot.binding_pin.strong_count() == 0 {
                slots.remove(handle.index, handle.generation).ok()
            } else {
                None
            }
        };
        drop(removed);
    }

    fn on_last_pin_dropped(&self, handle: RuntimeSkinHandle2D) {
        if !handle.is_valid() {
            return;
        }
        let removed = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            let should_remove = slots
                .get(handle.index, handle.generation)
                .is_ok_and(|slot| !slot.owner_alive && slot.binding_pin.strong_count() == 0);
            if should_remove {
                slots.remove(handle.index, handle.generation).ok()
            } else {
                None
            }
        };
        drop(removed);
    }
}

/// World/session storage of runtime [`RuntimeSkinData2D`] instances backed by
/// [`acacia_core::SlotTable`] behind a host-owned trait object so stale or
/// double-released handles never alias and plugin dylibs drop safely.
#[derive(Debug)]
pub struct RuntimeSkinTable2D {
    store: Arc<dyn RuntimeSkinStore2D>,
}

impl Default for RuntimeSkinTable2D {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for RuntimeSkinTable2D {}

impl RuntimeSkinTable2D {
    pub fn new() -> Self {
        Self {
            store: Arc::new(HostRuntimeSkinStore2D::default()),
        }
    }

    pub fn len(&self) -> usize {
        self.store.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn weak_store(&self) -> Weak<dyn RuntimeSkinStore2D> {
        Arc::downgrade(&self.store)
    }

    pub fn create_owner(&self, skeleton_id: AssetId) -> Option<RuntimeSkinOwnerRef2D> {
        let handle = self.insert(RuntimeSkinData2D::new(skeleton_id))?;
        Some(RuntimeSkinOwnerRef2D {
            store: self.weak_store(),
            handle,
        })
    }

    pub fn insert(&self, skin: RuntimeSkinData2D) -> Option<RuntimeSkinHandle2D> {
        self.store.insert(skin)
    }

    pub fn get(&self, handle: RuntimeSkinHandle2D) -> Option<Arc<RuntimeSkinData2D>> {
        self.store.get(handle)
    }

    pub fn add_skin(&self, handle: RuntimeSkinHandle2D, skin: &Skin2D) -> Result<(), super::RuntimeSkin2DError> {
        self.store.add_skin(handle, skin).map_err(Into::into)
    }

    pub fn copy_slot_entry(
        &self,
        handle: RuntimeSkinHandle2D,
        slot: u16,
        entry_name: &str,
        source_skin: &Skin2D,
    ) -> Result<(), super::RuntimeSkin2DError> {
        self.store
            .copy_slot_entry(handle, slot, entry_name, source_skin)
            .map_err(Into::into)
    }

    pub fn remove_slot_entry(
        &self,
        handle: RuntimeSkinHandle2D,
        slot: u16,
        entry_name: &str,
    ) -> Result<bool, super::RuntimeSkin2DError> {
        self.store
            .remove_slot_entry(handle, slot, entry_name)
            .map_err(Into::into)
    }

    pub fn clear_skin(&self, handle: RuntimeSkinHandle2D) -> Result<(), super::RuntimeSkin2DError> {
        self.store.clear(handle).map_err(Into::into)
    }

    pub fn remove(&self, handle: RuntimeSkinHandle2D) -> Option<RuntimeSkinData2D> {
        self.store.release(handle)
    }
}

/// Runtime composite skin combining entries and required bones/constraints from
/// multiple [`Skin2D`] assets (e.g., armor + weapon + hair + expression).
#[derive(Debug, Clone)]
pub struct RuntimeSkinData2D {
    skeleton: AssetId,
    revision: u64,
    bones: Vec<u16>,
    ik_constraints: Vec<u16>,
    transform_constraints: Vec<u16>,
    path_constraints: Vec<u16>,
    physics_constraints: Vec<u16>,
    entries: Vec<ResolvedSkinEntry2D>,
}

impl RuntimeSkinData2D {
    pub fn new(skeleton: AssetId) -> Self {
        Self {
            skeleton,
            revision: 1,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries: Vec::new(),
        }
    }

    pub fn skeleton_id(&self) -> AssetId {
        self.skeleton
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn add_skin(&mut self, skin: &Skin2D) -> Result<(), SkeletonValidationError> {
        if self.skeleton != AssetId::NIL && skin.skeleton != AssetId::NIL && self.skeleton != skin.skeleton {
            return Err(SkeletonValidationError::SkinSkeletonMismatch);
        }
        merge_sorted(&mut self.bones, &skin.bones);
        merge_sorted(&mut self.ik_constraints, &skin.ik_constraints);
        merge_sorted(&mut self.transform_constraints, &skin.transform_constraints);
        merge_sorted(&mut self.path_constraints, &skin.path_constraints);
        merge_sorted(&mut self.physics_constraints, &skin.physics_constraints);
        for entry in &skin.entries {
            self.upsert_entry(entry.clone())?;
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn copy_slot_entry(
        &mut self,
        slot: u16,
        entry_name: &str,
        source_skin: &Skin2D,
    ) -> Result<bool, SkeletonValidationError> {
        if self.skeleton != AssetId::NIL
            && source_skin.skeleton != AssetId::NIL
            && self.skeleton != source_skin.skeleton
        {
            return Err(SkeletonValidationError::SkinSkeletonMismatch);
        }
        let Some(attachment) = source_skin.attachment(slot, entry_name) else {
            return Ok(false);
        };
        self.upsert_entry(ResolvedSkinEntry2D {
            key: SkinEntryKey {
                slot,
                name: entry_name.to_owned(),
            },
            attachment: attachment.clone(),
        })?;
        Ok(true)
    }

    pub fn remove_slot_entry(&mut self, slot: u16, entry_name: &str) -> bool {
        if let Ok(idx) = self
            .entries
            .binary_search_by(|e| e.key.slot.cmp(&slot).then_with(|| e.key.name.as_str().cmp(entry_name)))
        {
            self.entries.remove(idx);
            self.revision = self.revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.bones.clear();
        self.ik_constraints.clear();
        self.transform_constraints.clear();
        self.path_constraints.clear();
        self.physics_constraints.clear();
        self.entries.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn attachment(&self, slot: u16, name: &str) -> Option<&ResolvedAttachment2D> {
        self.entries
            .binary_search_by(|e| e.key.slot.cmp(&slot).then_with(|| e.key.name.as_str().cmp(name)))
            .ok()
            .map(|idx| &self.entries[idx].attachment)
    }

    pub fn entries(&self) -> &[ResolvedSkinEntry2D] {
        &self.entries
    }

    pub fn bones(&self) -> &[u16] {
        &self.bones
    }

    pub fn ik_constraints(&self) -> &[u16] {
        &self.ik_constraints
    }

    pub fn transform_constraints(&self) -> &[u16] {
        &self.transform_constraints
    }

    pub fn path_constraints(&self) -> &[u16] {
        &self.path_constraints
    }

    pub fn physics_constraints(&self) -> &[u16] {
        &self.physics_constraints
    }

    fn upsert_entry(&mut self, entry: ResolvedSkinEntry2D) -> Result<(), SkeletonValidationError> {
        match self.entries.binary_search_by(|e| e.key.cmp(&entry.key)) {
            Ok(idx) => {
                self.entries[idx] = entry;
                self.revision = self.revision.wrapping_add(1);
                Ok(())
            }
            Err(idx) => {
                if self.entries.len() >= MAX_SKIN_ENTRIES_2D {
                    return Err(SkeletonValidationError::TooManySkinEntries(self.entries.len() + 1));
                }
                self.entries.insert(idx, entry);
                self.revision = self.revision.wrapping_add(1);
                Ok(())
            }
        }
    }
}

fn dedup_sorted(values: &[u16]) -> Vec<u16> {
    let mut out = values.to_vec();
    out.sort_unstable();
    out.dedup();
    out
}

fn merge_sorted(target: &mut Vec<u16>, incoming: &[u16]) {
    target.extend_from_slice(incoming);
    target.sort_unstable();
    target.dedup();
}

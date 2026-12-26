//! Immutable `Skin2D` tables and generational [`acacia_core::SlotTable`]-backed
//! runtime mix-and-match `CustomSkinData2D`.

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
    pub fn from_stored(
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

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn skeleton_id(&self) -> AssetId {
        self.skeleton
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

    pub fn entries(&self) -> &[ResolvedSkinEntry2D] {
        &self.entries
    }

    pub fn sprite_dependencies(&self) -> &[AssetId] {
        &self.sprite_dependencies
    }

    pub fn attachment(&self, slot: u16, name: &str) -> Option<&ResolvedAttachment2D> {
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

/// Generational handle into [`CustomSkinTable2D`]. Generation `0` is `INVALID`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CustomSkinHandle2D {
    index: u32,
    generation: u32,
}

impl CustomSkinHandle2D {
    pub const INVALID: Self = Self {
        index: 0,
        generation: 0,
    };

    pub const fn is_valid(self) -> bool {
        self.generation != 0
    }
}

/// World/session storage of runtime [`CustomSkinData2D`] instances backed by
/// [`acacia_core::SlotTable`] so stale or double-released handles never alias.
#[derive(Debug, Default)]
pub struct CustomSkinTable2D {
    slots: SlotTable<CustomSkinData2D>,
}

impl Resource for CustomSkinTable2D {}

impl CustomSkinTable2D {
    pub const fn new() -> Self {
        Self {
            slots: SlotTable::new(),
        }
    }

    pub fn insert(&mut self, skin: CustomSkinData2D) -> Option<CustomSkinHandle2D> {
        let (index, generation) = self.slots.insert(skin)?;
        Some(CustomSkinHandle2D { index, generation })
    }

    pub fn get(&self, handle: CustomSkinHandle2D) -> Option<&CustomSkinData2D> {
        if !handle.is_valid() {
            return None;
        }
        self.slots.get(handle.index, handle.generation).ok()
    }

    pub fn get_mut(&mut self, handle: CustomSkinHandle2D) -> Option<&mut CustomSkinData2D> {
        if !handle.is_valid() {
            return None;
        }
        self.slots.get_mut(handle.index, handle.generation).ok()
    }

    pub fn remove(&mut self, handle: CustomSkinHandle2D) -> Option<CustomSkinData2D> {
        if !handle.is_valid() {
            return None;
        }
        self.slots.remove(handle.index, handle.generation).ok()
    }
}

/// Runtime composite skin combining entries and required bones/constraints from
/// multiple [`Skin2D`] assets (e.g., armor + weapon + hair + expression).
#[derive(Debug, Clone)]
pub struct CustomSkinData2D {
    skeleton: AssetId,
    revision: u64,
    bones: Vec<u16>,
    ik_constraints: Vec<u16>,
    transform_constraints: Vec<u16>,
    path_constraints: Vec<u16>,
    physics_constraints: Vec<u16>,
    entries: Vec<ResolvedSkinEntry2D>,
}

impl CustomSkinData2D {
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

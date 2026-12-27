//! Immutable `Skeleton2D` static asset, structural validation, and deterministic
//! bone/constraint update-plan compiler.

use std::collections::BTreeSet;

use acacia_animation_core::BoneIndex;
use acacia_core::{Asset, AssetId, AssetRef, Resource};
use serde::{Deserialize, Serialize};

use crate::tracks::AnimationClip2D;

use super::attachment::ResolvedAttachment2D;
use super::skin::{SkeletonCounts2D, Skin2D, StoredSkin2D};
use super::types::{
    BoneData2D, IKConstraintData2D, IKConstraintIndex, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_NAMED_SUBASSETS_2D,
    MAX_SLOTS_2D, PathConstraintData2D, PathConstraintIndex, PhysicsConstraintData2D, PhysicsConstraintIndex,
    SKELETON2D_FORMAT_VERSION, SkeletonValidationError, SlotData2D, SlotIndex, TransformConstraintData2D,
    TransformConstraintIndex, is_valid_unit_color,
};

/// One step in the precompiled, allocation-free per-frame skeleton evaluation schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOp2D {
    BoneRange { start: u16, end: u16 },
    Bone(u16),
    IK(u16),
    Transform(u16),
    Path(u16),
    Physics(u16),
}

/// On-disk stored representation of a [`Skeleton2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSkeleton2D {
    pub version: u32,
    pub name: String,
    pub bones: Vec<BoneData2D>,
    pub slots: Vec<SlotData2D>,
    pub default_skin: StoredSkin2D,
    pub ik_constraints: Vec<IKConstraintData2D>,
    pub transform_constraints: Vec<TransformConstraintData2D>,
    pub path_constraints: Vec<PathConstraintData2D>,
    pub physics_constraints: Vec<PhysicsConstraintData2D>,
    pub named_skins: Vec<(String, AssetId)>,
    pub named_clips: Vec<(String, AssetId)>,
}

/// Immutable compiled 2D skeletal rig asset (`acacia.animation2d.skeleton2d`).
#[derive(Debug, Clone)]
pub struct Skeleton2D {
    name: String,
    bones: Vec<BoneData2D>,
    slots: Vec<SlotData2D>,
    default_skin: Skin2D,
    ik_constraints: Vec<IKConstraintData2D>,
    transform_constraints: Vec<TransformConstraintData2D>,
    path_constraints: Vec<PathConstraintData2D>,
    physics_constraints: Vec<PhysicsConstraintData2D>,
    named_skins: Vec<(String, AssetId)>,
    named_clips: Vec<(String, AssetId)>,
    update_plan: Vec<UpdateOp2D>,
}

impl Resource for Skeleton2D {}

impl Asset for Skeleton2D {
    const TYPE_NAME: &'static str = "acacia.animation2d.skeleton2d";
}

impl Skeleton2D {
    pub(crate) fn from_stored(stored: StoredSkeleton2D) -> Result<Self, SkeletonValidationError> {
        if stored.version != SKELETON2D_FORMAT_VERSION {
            return Err(SkeletonValidationError::UnsupportedVersion(stored.version));
        }
        if stored.bones.is_empty() {
            return Err(SkeletonValidationError::EmptyBones);
        }
        if stored.bones.len() > MAX_BONES_2D {
            return Err(SkeletonValidationError::TooManyBones(stored.bones.len()));
        }
        if stored.slots.len() > MAX_SLOTS_2D {
            return Err(SkeletonValidationError::TooManySlots(stored.slots.len()));
        }
        let bone_count = stored.bones.len() as u16;
        let slot_count = stored.slots.len() as u16;

        validate_bones(&stored.bones)?;
        validate_slots(&stored.slots, bone_count)?;
        validate_constraints(
            &stored.bones,
            slot_count,
            &stored.ik_constraints,
            &stored.transform_constraints,
            &stored.path_constraints,
            &stored.physics_constraints,
        )?;

        let named_skins = validate_subasset_dir(stored.named_skins)?;
        let named_clips = validate_subasset_dir(stored.named_clips)?;

        let counts = SkeletonCounts2D {
            bones: bone_count,
            slots: slot_count,
            ik_constraints: stored.ik_constraints.len() as u16,
            transform_constraints: stored.transform_constraints.len() as u16,
            path_constraints: stored.path_constraints.len() as u16,
            physics_constraints: stored.physics_constraints.len() as u16,
        };
        let default_skin = Skin2D::from_stored(&stored.default_skin, Some(counts))?;
        let update_plan = build_update_plan(
            &stored.bones,
            &stored.slots,
            &default_skin,
            &stored.ik_constraints,
            &stored.transform_constraints,
            &stored.path_constraints,
            &stored.physics_constraints,
        );

        Ok(Self {
            name: stored.name,
            bones: stored.bones,
            slots: stored.slots,
            default_skin,
            ik_constraints: stored.ik_constraints,
            transform_constraints: stored.transform_constraints,
            path_constraints: stored.path_constraints,
            physics_constraints: stored.physics_constraints,
            named_skins,
            named_clips,
            update_plan,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn bones(&self) -> &[BoneData2D] {
        &self.bones
    }

    pub(crate) fn slots(&self) -> &[SlotData2D] {
        &self.slots
    }

    pub(crate) fn default_skin(&self) -> &Skin2D {
        &self.default_skin
    }

    pub(crate) fn ik_constraints(&self) -> &[IKConstraintData2D] {
        &self.ik_constraints
    }

    pub(crate) fn transform_constraints(&self) -> &[TransformConstraintData2D] {
        &self.transform_constraints
    }

    pub(crate) fn path_constraints(&self) -> &[PathConstraintData2D] {
        &self.path_constraints
    }

    pub(crate) fn physics_constraints(&self) -> &[PhysicsConstraintData2D] {
        &self.physics_constraints
    }

    pub(crate) fn update_plan(&self) -> &[UpdateOp2D] {
        &self.update_plan
    }

    pub(crate) fn sprite_dependencies(&self) -> &[AssetId] {
        self.default_skin.sprite_dependencies()
    }

    pub(crate) fn bone_index(&self, name: &str) -> Option<u16> {
        self.bones
            .iter()
            .position(|bone| bone.name == name)
            .map(|idx| idx as u16)
    }

    pub(crate) fn slot_index(&self, name: &str) -> Option<u16> {
        self.slots
            .iter()
            .position(|slot| slot.name == name)
            .map(|idx| idx as u16)
    }

    pub(crate) fn ik_constraint_index(&self, name: &str) -> Option<u16> {
        self.ik_constraints
            .iter()
            .position(|c| c.name == name)
            .map(|idx| idx as u16)
    }

    pub(crate) fn transform_constraint_index(&self, name: &str) -> Option<u16> {
        self.transform_constraints
            .iter()
            .position(|c| c.name == name)
            .map(|idx| idx as u16)
    }

    pub(crate) fn path_constraint_index(&self, name: &str) -> Option<u16> {
        self.path_constraints
            .iter()
            .position(|c| c.name == name)
            .map(|idx| idx as u16)
    }

    pub(crate) fn physics_constraint_index(&self, name: &str) -> Option<u16> {
        self.physics_constraints
            .iter()
            .position(|c| c.name == name)
            .map(|idx| idx as u16)
    }

    pub(crate) fn named_skin(&self, name: &str) -> Option<AssetId> {
        self.named_skins
            .binary_search_by(|(k, _)| k.as_str().cmp(name))
            .ok()
            .map(|idx| self.named_skins[idx].1)
    }

    pub(crate) fn named_clip(&self, name: &str) -> Option<AssetId> {
        self.named_clips
            .binary_search_by(|(k, _)| k.as_str().cmp(name))
            .ok()
            .map(|idx| self.named_clips[idx].1)
    }

    pub(crate) fn default_attachment(&self, slot: u16, name: &str) -> Option<&ResolvedAttachment2D> {
        self.default_skin.attachment(slot, name)
    }

    // --- Script-facing asset queries ----------------------------------------

    pub fn bone_count(&self) -> u16 {
        self.bones.len() as u16
    }

    pub fn slot_count(&self) -> u16 {
        self.slots.len() as u16
    }

    pub fn get_bone_index(&self, name: &str) -> Option<BoneIndex> {
        self.bone_index(name).map(|value| BoneIndex { value })
    }

    pub fn get_slot_index(&self, name: &str) -> Option<SlotIndex> {
        self.slot_index(name).map(|value| SlotIndex { value })
    }

    pub fn get_ik_constraint_index(&self, name: &str) -> Option<IKConstraintIndex> {
        self.ik_constraint_index(name).map(|value| IKConstraintIndex { value })
    }

    pub fn get_transform_constraint_index(&self, name: &str) -> Option<TransformConstraintIndex> {
        self.transform_constraint_index(name)
            .map(|value| TransformConstraintIndex { value })
    }

    pub fn get_path_constraint_index(&self, name: &str) -> Option<PathConstraintIndex> {
        self.path_constraint_index(name)
            .map(|value| PathConstraintIndex { value })
    }

    pub fn get_physics_constraint_index(&self, name: &str) -> Option<PhysicsConstraintIndex> {
        self.physics_constraint_index(name)
            .map(|value| PhysicsConstraintIndex { value })
    }

    pub fn get_clip(&self, name: &str) -> Option<AssetRef<AnimationClip2D>> {
        self.named_clip(name).map(AssetRef::new)
    }

    pub fn get_skin(&self, name: &str) -> Option<AssetRef<Skin2D>> {
        self.named_skin(name).map(AssetRef::new)
    }
}

fn validate_bones(bones: &[BoneData2D]) -> Result<(), SkeletonValidationError> {
    let mut names = BTreeSet::new();
    for (idx, bone) in bones.iter().enumerate() {
        let bone_idx = idx as u16;
        if bone.name.is_empty() {
            return Err(SkeletonValidationError::EmptyBoneName(bone_idx));
        }
        if !names.insert(bone.name.as_str()) {
            return Err(SkeletonValidationError::DuplicateBoneName(bone.name.clone()));
        }
        if let Some(parent) = bone.parent
            && parent >= bone_idx
        {
            return Err(SkeletonValidationError::InvalidParentOrder { bone: bone_idx, parent });
        }
        if !bone.length.is_finite() || bone.length < 0.0 || !bone.setup.is_finite() {
            return Err(SkeletonValidationError::InvalidBonePose(bone_idx));
        }
    }
    Ok(())
}

fn validate_slots(slots: &[SlotData2D], bone_count: u16) -> Result<(), SkeletonValidationError> {
    let mut names = BTreeSet::new();
    for (idx, slot) in slots.iter().enumerate() {
        let slot_idx = idx as u16;
        if slot.name.is_empty() {
            return Err(SkeletonValidationError::EmptySlotName(slot_idx));
        }
        if !names.insert(slot.name.as_str()) {
            return Err(SkeletonValidationError::DuplicateSlotName(slot.name.clone()));
        }
        if slot.bone >= bone_count {
            return Err(SkeletonValidationError::SlotBoneOutOfRange {
                slot: slot_idx,
                bone: slot.bone,
            });
        }
        if !is_valid_unit_color(slot.color) || slot.dark_color.is_some_and(|dark| !is_valid_unit_color(dark)) {
            return Err(SkeletonValidationError::InvalidSlotColor(slot_idx));
        }
    }
    Ok(())
}

fn check_constraint_name<'a>(names: &mut BTreeSet<&'a str>, name: &'a str) -> Result<(), SkeletonValidationError> {
    if name.is_empty() {
        return Err(SkeletonValidationError::EmptyConstraintName);
    }
    if !names.insert(name) {
        return Err(SkeletonValidationError::DuplicateConstraintName(name.to_owned()));
    }
    Ok(())
}

fn validate_constraint_bone_list(
    bones: &[BoneData2D],
    name: &str,
    list: &[u16],
    pos_scratch: &mut [Option<usize>],
    require_ancestor_first: bool,
) -> Result<(), SkeletonValidationError> {
    let bone_count = bones.len() as u16;
    if list.is_empty() || list.len() > bones.len() {
        return Err(SkeletonValidationError::InvalidConstraintBoneList(name.to_owned()));
    }
    pos_scratch.fill(None);
    for (pos, &b) in list.iter().enumerate() {
        if b >= bone_count {
            return Err(SkeletonValidationError::ConstraintTargetOutOfRange {
                name: name.to_owned(),
                index: b,
            });
        }
        let slot = &mut pos_scratch[usize::from(b)];
        if slot.is_some() {
            return Err(SkeletonValidationError::InvalidConstraintBoneList(name.to_owned()));
        }
        *slot = Some(pos);
    }
    if require_ancestor_first {
        // `validate_bones` already guaranteed `parent < child`, so one forward pass
        // over `bones` carries down the latest list position among listed ancestors
        // and refuses any listed bone whose ancestor appears after it in `list`.
        for (idx, bone) in bones.iter().enumerate() {
            let latest_ancestor_pos = bone.parent.and_then(|p| pos_scratch[usize::from(p)]);
            if let (Some(own_pos), Some(anc_pos)) = (pos_scratch[idx], latest_ancestor_pos)
                && anc_pos > own_pos
            {
                return Err(SkeletonValidationError::InvalidConstraintBoneList(name.to_owned()));
            }
            pos_scratch[idx] = pos_scratch[idx].max(latest_ancestor_pos);
        }
    }
    Ok(())
}

fn validate_constraints(
    bones: &[BoneData2D],
    slot_count: u16,
    ik: &[IKConstraintData2D],
    transform: &[TransformConstraintData2D],
    path: &[PathConstraintData2D],
    physics: &[PhysicsConstraintData2D],
) -> Result<(), SkeletonValidationError> {
    let total = ik.len() + transform.len() + path.len() + physics.len();
    if total > MAX_CONSTRAINTS_2D {
        return Err(SkeletonValidationError::TooManyConstraints(total));
    }
    let bone_count = bones.len() as u16;
    let mut pos_scratch = vec![None; bones.len()];

    let mut ik_names = BTreeSet::new();
    for c in ik {
        check_constraint_name(&mut ik_names, &c.name)?;
        if c.target >= bone_count {
            return Err(SkeletonValidationError::ConstraintTargetOutOfRange {
                name: c.name.clone(),
                index: c.target,
            });
        }
        if c.bones.is_empty() || c.bones.len() > 2 || (c.bend_direction != -1 && c.bend_direction != 1) {
            return Err(SkeletonValidationError::InvalidIKChain(c.name.clone()));
        }
        for &b in &c.bones {
            if b >= bone_count {
                return Err(SkeletonValidationError::ConstraintTargetOutOfRange {
                    name: c.name.clone(),
                    index: b,
                });
            }
        }
        if c.bones.len() == 2 && bones[usize::from(c.bones[1])].parent != Some(c.bones[0]) {
            return Err(SkeletonValidationError::InvalidIKChain(c.name.clone()));
        }
        if !c.softness.is_finite() || c.softness < 0.0 || !c.mix.is_finite() {
            return Err(SkeletonValidationError::InvalidConstraintParameter(c.name.clone()));
        }
    }

    let mut transform_names = BTreeSet::new();
    for c in transform {
        check_constraint_name(&mut transform_names, &c.name)?;
        if c.target >= bone_count {
            return Err(SkeletonValidationError::ConstraintTargetOutOfRange {
                name: c.name.clone(),
                index: c.target,
            });
        }
        validate_constraint_bone_list(bones, &c.name, &c.bones, &mut pos_scratch, true)?;
        let mixes = [
            c.mix_rotate,
            c.mix_x,
            c.mix_y,
            c.mix_scale_x,
            c.mix_scale_y,
            c.mix_shear_y,
        ];
        if !c.offset.is_finite() || mixes.into_iter().any(|m| !m.is_finite()) {
            return Err(SkeletonValidationError::InvalidConstraintParameter(c.name.clone()));
        }
    }

    let mut path_names = BTreeSet::new();
    for c in path {
        check_constraint_name(&mut path_names, &c.name)?;
        if c.target_slot >= slot_count {
            return Err(SkeletonValidationError::ConstraintTargetOutOfRange {
                name: c.name.clone(),
                index: c.target_slot,
            });
        }
        validate_constraint_bone_list(bones, &c.name, &c.bones, &mut pos_scratch, false)?;
        let scalars = [c.offset_rotation, c.position, c.spacing, c.mix_rotate, c.mix_x, c.mix_y];
        if scalars.into_iter().any(|v| !v.is_finite()) {
            return Err(SkeletonValidationError::InvalidConstraintParameter(c.name.clone()));
        }
    }

    let mut physics_names = BTreeSet::new();
    for c in physics {
        check_constraint_name(&mut physics_names, &c.name)?;
        if c.bone >= bone_count {
            return Err(SkeletonValidationError::ConstraintTargetOutOfRange {
                name: c.name.clone(),
                index: c.bone,
            });
        }
        let scalars = [
            c.inertia,
            c.strength,
            c.damping,
            c.mass_inverse,
            c.wind,
            c.gravity,
            c.mix,
            c.limit,
            c.x,
            c.y,
            c.rotate,
            c.scale_x,
            c.shear_x,
        ];
        if c.limit < 0.0 || scalars.into_iter().any(|v| !v.is_finite()) {
            return Err(SkeletonValidationError::InvalidConstraintParameter(c.name.clone()));
        }
    }

    Ok(())
}

fn validate_subasset_dir(
    mut entries: Vec<(String, AssetId)>,
) -> Result<Vec<(String, AssetId)>, SkeletonValidationError> {
    if entries.len() > MAX_NAMED_SUBASSETS_2D {
        return Err(SkeletonValidationError::InvalidSubassetDirectory(entries.len()));
    }
    if entries.iter().any(|(name, id)| name.is_empty() || *id == AssetId::NIL) {
        return Err(SkeletonValidationError::InvalidSubassetDirectory(entries.len()));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for pair in entries.windows(2) {
        if pair[0].0 == pair[1].0 {
            return Err(SkeletonValidationError::InvalidSubassetDirectory(entries.len()));
        }
    }
    Ok(entries)
}

#[derive(Clone, Copy)]
enum OrderedConstraint {
    IK(u32, u16),
    Transform(u32, u16),
    Path(u32, u16),
    Physics(u32, u16),
}

impl OrderedConstraint {
    fn sort_key(self) -> (u32, u8, u16) {
        match self {
            Self::IK(order, idx) => (order, 0, idx),
            Self::Transform(order, idx) => (order, 1, idx),
            Self::Path(order, idx) => (order, 2, idx),
            Self::Physics(order, idx) => (order, 3, idx),
        }
    }
}

fn build_update_plan(
    bones: &[BoneData2D],
    slots: &[SlotData2D],
    default_skin: &Skin2D,
    ik: &[IKConstraintData2D],
    transform: &[TransformConstraintData2D],
    path: &[PathConstraintData2D],
    physics: &[PhysicsConstraintData2D],
) -> Vec<UpdateOp2D> {
    let bone_count = bones.len();
    let mut ordered = Vec::with_capacity(ik.len() + transform.len() + path.len() + physics.len());
    for (i, c) in ik.iter().enumerate() {
        ordered.push(OrderedConstraint::IK(c.order, i as u16));
    }
    for (i, c) in transform.iter().enumerate() {
        ordered.push(OrderedConstraint::Transform(c.order, i as u16));
    }
    for (i, c) in path.iter().enumerate() {
        ordered.push(OrderedConstraint::Path(c.order, i as u16));
    }
    for (i, c) in physics.iter().enumerate() {
        ordered.push(OrderedConstraint::Physics(c.order, i as u16));
    }
    ordered.sort_by_key(|c| c.sort_key());

    if ordered.is_empty() {
        return vec![UpdateOp2D::BoneRange {
            start: 0,
            end: bone_count as u16,
        }];
    }

    let mut bone_sorted = vec![false; bone_count];
    let mut root_mask = vec![false; bone_count];
    let mut ops = Vec::with_capacity(bone_count + ordered.len());

    let sort_bone = |mut b: u16, sorted: &mut [bool], out: &mut Vec<UpdateOp2D>| {
        let mut chain = Vec::new();
        loop {
            let idx = usize::from(b);
            if sorted[idx] {
                break;
            }
            sorted[idx] = true;
            chain.push(b);
            let Some(parent) = bones[idx].parent else {
                break;
            };
            b = parent;
        }
        for &ancestor in chain.iter().rev() {
            push_bone_op(out, ancestor);
        }
    };

    let mut reset_descendants = |roots: &[u16], sorted: &mut [bool]| {
        for &r in roots {
            root_mask[usize::from(r)] = true;
        }
        for b in 0..bone_count {
            if let Some(parent) = bones[b].parent
                && (root_mask[usize::from(parent)] || !sorted[usize::from(parent)])
            {
                sorted[b] = false;
            }
        }
        for &r in roots {
            root_mask[usize::from(r)] = false;
        }
    };

    for entry in ordered {
        match entry {
            OrderedConstraint::IK(_, idx) => {
                let c = &ik[usize::from(idx)];
                sort_bone(c.target, &mut bone_sorted, &mut ops);
                for &b in &c.bones {
                    sort_bone(b, &mut bone_sorted, &mut ops);
                }
                ops.push(UpdateOp2D::IK(idx));
                reset_descendants(&c.bones, &mut bone_sorted);
            }
            OrderedConstraint::Transform(_, idx) => {
                let c = &transform[usize::from(idx)];
                if !c.local {
                    sort_bone(c.target, &mut bone_sorted, &mut ops);
                }
                for &b in &c.bones {
                    sort_bone(b, &mut bone_sorted, &mut ops);
                }
                ops.push(UpdateOp2D::Transform(idx));
                reset_descendants(&c.bones, &mut bone_sorted);
            }
            OrderedConstraint::Path(_, idx) => {
                let c = &path[usize::from(idx)];
                let slot_bone = slots[usize::from(c.target_slot)].bone;
                sort_bone(slot_bone, &mut bone_sorted, &mut ops);
                for entry in default_skin.entries() {
                    if entry.key.slot == c.target_slot
                        && let ResolvedAttachment2D::Path(path_att) = &entry.attachment
                        && let super::attachment::VertexVertices2D::Weighted { influences, .. } = &path_att.vertices
                    {
                        for v in 0..influences.vertex_count() {
                            if let Some(slice) = influences.vertex(v) {
                                for inf in slice {
                                    if usize::from(inf.joint) < bone_count {
                                        sort_bone(inf.joint, &mut bone_sorted, &mut ops);
                                    }
                                }
                            }
                        }
                    }
                }
                for &b in &c.bones {
                    sort_bone(b, &mut bone_sorted, &mut ops);
                }
                ops.push(UpdateOp2D::Path(idx));
                reset_descendants(&c.bones, &mut bone_sorted);
            }
            OrderedConstraint::Physics(_, idx) => {
                let c = &physics[usize::from(idx)];
                sort_bone(c.bone, &mut bone_sorted, &mut ops);
                ops.push(UpdateOp2D::Physics(idx));
                reset_descendants(&[c.bone], &mut bone_sorted);
            }
        }
    }

    for b in 0..(bone_count as u16) {
        sort_bone(b, &mut bone_sorted, &mut ops);
    }

    ops
}

fn push_bone_op(ops: &mut Vec<UpdateOp2D>, bone: u16) {
    match ops.last_mut() {
        Some(UpdateOp2D::Bone(prev)) if *prev + 1 == bone => {
            let start = *prev;
            *ops.last_mut().expect("checked Some") = UpdateOp2D::BoneRange { start, end: bone + 1 };
        }
        Some(UpdateOp2D::BoneRange { end, .. }) if *end == bone => {
            *end = bone + 1;
        }
        _ => ops.push(UpdateOp2D::Bone(bone)),
    }
}

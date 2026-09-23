use std::collections::HashMap;

use glam::{Mat4, Quat};

use super::{BonePath, FORMAT_VERSION, RetargetError, RetargetMap, Skeleton, SkeletonSide};

pub(super) fn validate_skeleton(
    skeleton: &Skeleton,
    side: SkeletonSide,
) -> Result<(), RetargetError> {
    let count = skeleton.bone_count as usize;
    let invalid = |reason: String| RetargetError::InvalidSkeleton { side, reason };
    if count == 0
        || [
            skeleton.bone_names.len(),
            skeleton.parent_indices.len(),
            skeleton.rest_pose.len(),
            skeleton.inverse_bind_matrices.len(),
        ]
        .iter()
        .any(|length| *length != count)
    {
        return Err(invalid(
            "bone count and the four skeleton arrays must agree and be non-empty".into(),
        ));
    }
    for (bone, (&parent, pose)) in skeleton
        .parent_indices
        .iter()
        .zip(&skeleton.rest_pose)
        .enumerate()
    {
        if parent < -1 || (parent >= 0 && parent as usize >= bone) {
            return Err(invalid(format!("bone {bone} has invalid parent {parent}")));
        }
        if skeleton.bone_names[bone].is_empty() {
            return Err(invalid(format!("bone {bone} has an empty name")));
        }
        if !pose.translation.is_finite()
            || !pose.scale.is_finite()
            || pose.scale.min_element() <= 0.0
            || !unit_rotation(pose.rotation)
        {
            return Err(invalid(format!(
                "bone {bone} needs a finite rest transform, positive scale and unit rotation"
            )));
        }
    }
    Ok(())
}

pub(super) fn unit_rotation(rotation: Quat) -> bool {
    rotation.is_finite() && (rotation.length_squared() - 1.0).abs() <= 1e-3
}

#[cfg(test)]
thread_local! {
    /// Skeletons hashed on this thread; tests count validation work with it.
    pub(crate) static SIGNATURES_COMPUTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn skeleton_signature(skeleton: &Skeleton) -> u64 {
    #[cfg(test)]
    SIGNATURES_COMPUTED.with(|count| count.set(count.get() + 1));
    let mut bytes = b"Acacia.RetargetSkeleton\0".to_vec();
    bytes.extend_from_slice(&skeleton.bone_count.to_le_bytes());
    for ((name, parent), pose) in skeleton
        .bone_names
        .iter()
        .zip(&skeleton.parent_indices)
        .zip(&skeleton.rest_pose)
    {
        bytes.extend_from_slice(&(name.len() as u64).to_le_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&parent.to_le_bytes());
        for value in pose
            .translation
            .to_array()
            .into_iter()
            .chain(pose.rotation.to_array())
            .chain(pose.scale.to_array())
        {
            bytes.extend_from_slice(&value.to_bits().to_le_bytes());
        }
    }
    xxhash_rust::xxh64::xxh64(&bytes, 0)
}

pub(super) struct SkeletonLookup {
    children: HashMap<(Option<u16>, String), Vec<u16>>,
    pub parents: Vec<Option<u16>>,
    pub models: Vec<Mat4>,
    pub rotations: Vec<Quat>,
    pub side: SkeletonSide,
}

impl SkeletonLookup {
    pub fn new(skeleton: &Skeleton, side: SkeletonSide) -> Result<Self, RetargetError> {
        validate_skeleton(skeleton, side)?;
        let count = skeleton.bone_count as usize;
        let mut lookup = Self {
            children: HashMap::new(),
            parents: Vec::with_capacity(count),
            models: Vec::with_capacity(count),
            rotations: Vec::with_capacity(count),
            side,
        };
        for (bone, (&parent, pose)) in skeleton
            .parent_indices
            .iter()
            .zip(&skeleton.rest_pose)
            .enumerate()
        {
            let parent = (parent >= 0).then_some(parent as u16);
            lookup
                .children
                .entry((parent, skeleton.bone_names[bone].clone()))
                .or_default()
                .push(bone as u16);
            let model = parent.map_or(Mat4::IDENTITY, |parent| lookup.models[parent as usize])
                * pose.to_mat4();
            let rotation = (parent
                .map_or(Quat::IDENTITY, |parent| lookup.rotations[parent as usize])
                * pose.rotation)
                .normalize();
            if !model.is_finite() || !model.inverse().is_finite() {
                return Err(RetargetError::InvalidSkeleton {
                    side,
                    reason: format!(
                        "bone {bone} has a singular or unrepresentable model-space rest transform"
                    ),
                });
            }
            lookup.parents.push(parent);
            lookup.models.push(model);
            lookup.rotations.push(rotation);
        }
        Ok(lookup)
    }

    pub fn parent_model(&self, bone: u16) -> Mat4 {
        self.parents[bone as usize].map_or(Mat4::IDENTITY, |parent| self.models[parent as usize])
    }

    pub fn resolve(&self, path: &BonePath) -> Result<u16, RetargetError> {
        let missing = || RetargetError::MissingBone {
            side: self.side,
            path: path.clone(),
        };
        let mut parent = None;
        for name in &path.0 {
            let matches = self
                .children
                .get(&(parent, name.clone()))
                .ok_or_else(missing)?;
            if matches.len() != 1 {
                return Err(RetargetError::AmbiguousBone {
                    side: self.side,
                    path: path.clone(),
                });
            }
            parent = Some(matches[0]);
        }
        parent.ok_or_else(missing)
    }

    /// `None` for a missing optional path; an ambiguous path fails regardless.
    pub fn resolve_optional(
        &self,
        path: &BonePath,
        optional: bool,
    ) -> Result<Option<u16>, RetargetError> {
        match self.resolve(path) {
            Ok(bone) => Ok(Some(bone)),
            Err(RetargetError::MissingBone { .. }) if optional => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl RetargetMap {
    pub(super) fn validate(&self) -> Result<(), RetargetError> {
        let invalid = |reason: &str| RetargetError::InvalidMap(reason.into());
        if self.format_version != FORMAT_VERSION {
            return Err(invalid("unsupported format version"));
        }
        if self.source_skeleton == acacia_core::AssetId::NIL
            || self.target_skeleton == acacia_core::AssetId::NIL
        {
            return Err(invalid(
                "source and target skeleton references must be non-empty",
            ));
        }
        if self.source_bone_count == 0
            || self.target_bone_count == 0
            || !unit_rotation(self.rest_alignment)
        {
            return Err(invalid("invalid bone counts or rest alignment"));
        }
        let mut last_target = None;
        for bone in &self.bones {
            if bone.source >= self.source_bone_count || bone.target >= self.target_bone_count {
                return Err(invalid("bone index is outside its skeleton"));
            }
            if last_target.is_some_and(|last| bone.target <= last) {
                return Err(invalid(
                    "target bindings must be unique and in hierarchy order",
                ));
            }
            if !unit_rotation(bone.rotation_offset) || !bone.translation_basis.is_finite() {
                return Err(invalid(
                    "bone correction is non-finite or has an invalid rotation",
                ));
            }
            if let Some(blend) = &bone.blend {
                if blend.source >= self.source_bone_count {
                    return Err(invalid("bone index is outside its skeleton"));
                }
                // Written positively so a NaN weight fails too.
                let valid = blend.weight > 0.0
                    && blend.weight < 1.0
                    && unit_rotation(blend.rotation_offset)
                    && blend.translation_basis.is_finite();
                if !valid {
                    return Err(invalid(
                        "chain blend needs a weight strictly between 0 and 1 and valid corrections",
                    ));
                }
            }
            last_target = Some(bone.target);
        }
        if let Some(root) = &self.root_motion
            && (!self.bones.iter().any(|bone| {
                bone.source == root.source && bone.target == root.target && bone.blend.is_none()
            }) || !unit_rotation(root.basis)
                || !root.scale.is_finite()
                || root.scale <= 0.0)
        {
            return Err(invalid(
                "root motion must reference a single-source mapped pair and have a valid basis and positive scale",
            ));
        }
        let mut last_root = None;
        for goal in &self.goals {
            // Written positively so a NaN setting fails too. Parent links are
            // checked against the skeleton in `validate_skeletons`.
            let valid = goal.chain.len() >= 3
                && goal.chain.windows(2).all(|link| link[0] < link[1])
                && goal.chain[goal.chain.len() - 1] < self.target_bone_count
                && last_root.is_none_or(|last| last < goal.chain[0])
                && goal.source_root < self.source_bone_count
                && goal.source_tip < self.source_bone_count
                && (0.0..=1.0).contains(&goal.weight)
                && goal.scale.is_finite()
                && goal.tolerance.is_finite()
                && goal.tolerance >= 0.0;
            if !valid {
                return Err(invalid(
                    "chain goals need in-range chains of at least three bones in hierarchy order, sorted by root, a weight within [0, 1] and finite settings",
                ));
            }
            last_root = Some(goal.chain[0]);
        }
        Ok(())
    }
}

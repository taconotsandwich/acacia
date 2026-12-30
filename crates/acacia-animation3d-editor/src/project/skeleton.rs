use std::path::Path;

use acacia_animation3d::Skeleton3D;
use acacia_asset::{FailedLoad, ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use glam::{Mat4, Vec3};

use acacia_editor::state::{EditorState, SkeletonBoneView, SkeletonInspectionView, SkeletonPoseView};

use super::draft::report_undecodable;

/// Why reading an imported skeleton from the project's import store failed.
pub(crate) enum SkeletonBonesReadError {
    MissingImport(String),
    Decode(String),
}

#[cfg(feature = "graph")]
impl SkeletonBonesReadError {
    pub(crate) fn message(self) -> String {
        match self {
            Self::MissingImport(message) | Self::Decode(message) => message,
        }
    }
}

/// Read the imported [`Skeleton3D`] `id` from `project_path` for `target`,
/// notifying `on_failed_load` if the stored bytes fail to decode.
pub(crate) fn read_imported_skeleton_from_project(
    project_path: &Path,
    target: &ImportTarget,
    id: AssetId,
    on_failed_load: &mut dyn FnMut(FailedLoad),
) -> Result<Skeleton3D, SkeletonBonesReadError> {
    let store = ProjectImportStore::open(project_path)
        .map_err(|error| SkeletonBonesReadError::MissingImport(error.to_string()))?;
    let output = store.manifest(target).and_then(|manifest| manifest.output(id));
    if !output.is_some_and(|output| output.type_name == Skeleton3D::TYPE_NAME) {
        return Err(SkeletonBonesReadError::MissingImport(format!(
            "Skeleton {id} has no imported output. Reimport it for the editor target."
        )));
    }
    let bytes = store
        .read_output(target, id)
        .map_err(|error| SkeletonBonesReadError::MissingImport(error.to_string()))?
        .ok_or_else(|| {
            SkeletonBonesReadError::MissingImport("Skeleton output is unavailable. Reimport the asset.".to_string())
        })?;
    acacia_animation3d::asset_codec::decode(&bytes).map_err(|error| {
        let message = format!("Cannot decode skeleton {id}: {error}");
        if let Some(failed) = store.failed_load(target, id, &message) {
            on_failed_load(failed);
        }
        SkeletonBonesReadError::Decode(message)
    })
}

/// The imported skeleton `id`, for what solves against it.
#[cfg(feature = "graph")]
pub(crate) fn read_imported_skeleton(
    state: &EditorState,
    target: &ImportTarget,
    id: AssetId,
) -> Result<Skeleton3D, String> {
    read_imported_skeleton_from_project(Path::new(state.project_path()), target, id, &mut |failed| {
        state.report_failed_load(failed);
    })
    .map_err(SkeletonBonesReadError::message)
}

pub(crate) fn selected_skeleton_view(
    state: &EditorState,
    target: Result<&ImportTarget, String>,
) -> Option<SkeletonInspectionView> {
    skeleton_view_for_asset(state, &state.selected_asset()?.id, target)
}

pub(crate) fn skeleton_view_for_asset(
    state: &EditorState,
    asset_id: &str,
    target: Result<&ImportTarget, String>,
) -> Option<SkeletonInspectionView> {
    let asset = state
        .assets()
        .iter()
        .find(|asset| asset.id == asset_id && asset.kind == Skeleton3D::TYPE_NAME)?;
    let mut view = SkeletonInspectionView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        object_sha256: String::new(),
        data: Err(String::new()),
    };
    view.data = (|| {
        let target = target?;
        let id: AssetId = asset
            .id
            .parse()
            .map_err(|error| format!("Invalid skeleton asset id: {error}"))?;
        let store = ProjectImportStore::open(state.project_path()).map_err(|error| error.to_string())?;
        let output = store
            .manifest(target)
            .and_then(|manifest| manifest.output(id))
            .ok_or_else(|| {
                format!(
                    "Skeleton {} has no imported output for {}. Reimport it for the editor target.",
                    asset.path,
                    target.cache_key()
                )
            })?;
        if output.type_name != Skeleton3D::TYPE_NAME {
            return Err(format!(
                "Expected {}, found {} in the imported output.",
                Skeleton3D::TYPE_NAME,
                output.type_name
            ));
        }
        view.object_sha256 = output.object_sha256.to_string();
        let bytes = store
            .read_output(target, id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "Skeleton output is unavailable. Reimport the asset.".to_string())?;
        let skeleton: Skeleton3D = acacia_animation3d::asset_codec::decode(&bytes).map_err(|error| {
            let message = format!("Cannot decode skeleton {}: {error}", asset.path);
            report_undecodable(state, &store, target, id, &message);
            message
        })?;
        inspect_skeleton(&skeleton)
    })();
    Some(view)
}

pub(crate) fn inspect_skeleton(skeleton: &Skeleton3D) -> Result<SkeletonPoseView, String> {
    let count = usize::from(acacia_animation3d::engine::skeleton_bone_count(skeleton));
    let bone_names = acacia_animation3d::engine::skeleton_bone_names(skeleton);
    let parent_indices = acacia_animation3d::engine::skeleton_parent_indices(skeleton);
    let rest_pose = acacia_animation3d::engine::skeleton_rest_pose(skeleton);
    let inverse_bind_matrices = acacia_animation3d::engine::skeleton_inverse_bind_matrices(skeleton);
    if count == 0
        || [
            bone_names.len(),
            parent_indices.len(),
            rest_pose.len(),
            inverse_bind_matrices.len(),
        ]
        .into_iter()
        .any(|length| length != count)
    {
        return Err("Skeleton bone arrays must be nonempty and match bone_count.".into());
    }
    let mut bones: Vec<SkeletonBoneView> = Vec::with_capacity(count);
    let mut bounds_min = Vec3::splat(f32::INFINITY);
    let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
    for index in 0..count {
        let raw_parent = parent_indices[index];
        if raw_parent < -1 || raw_parent >= 0 && raw_parent as usize >= index {
            return Err(format!(
                "Bone {index} ({}) has invalid parent {raw_parent}; parents must precede children.",
                bone_names[index]
            ));
        }
        let parent = (raw_parent >= 0).then_some(raw_parent as usize);
        let local = rest_pose[index];
        if !local.translation.is_finite()
            || !local.scale.is_finite()
            || !local.rotation.is_finite()
            || (local.rotation.length_squared() - 1.0).abs() > 1e-3
        {
            return Err(format!(
                "Bone {index} has a nonfinite rest transform or a non-unit quaternion."
            ));
        }
        let rest_model = parent.map_or(Mat4::IDENTITY, |parent| {
            Mat4::from_cols_array(&bones[parent].rest_model)
        }) * local.to_mat4();
        let inverse_bind = inverse_bind_matrices[index];
        if !valid_affine(inverse_bind) || inverse_bind.determinant() == 0.0 {
            return Err(format!(
                "Bone {index} has a nonfinite, non-affine, or singular inverse bind matrix."
            ));
        }
        let bind_model = inverse_bind.inverse();
        if !valid_affine(rest_model) || !valid_affine(bind_model) {
            return Err(format!("Bone {index} produces a nonfinite model-space transform."));
        }
        let mut path = parent.map_or_else(Vec::new, |parent| bones[parent].path.clone());
        path.push(bone_names[index].clone());
        for position in [rest_model.w_axis.truncate(), bind_model.w_axis.truncate()] {
            bounds_min = bounds_min.min(position);
            bounds_max = bounds_max.max(position);
        }
        bones.push(SkeletonBoneView {
            index,
            parent,
            path,
            rest_translation: local.translation.to_array(),
            rest_rotation: local.rotation.to_array(),
            rest_scale: local.scale.to_array(),
            rest_model: rest_model.to_cols_array(),
            inverse_bind: inverse_bind.to_cols_array(),
            bind_model: bind_model.to_cols_array(),
        });
    }
    Ok(SkeletonPoseView {
        bones,
        bounds_min: bounds_min.to_array(),
        bounds_max: bounds_max.to_array(),
    })
}

fn valid_affine(matrix: Mat4) -> bool {
    matrix.is_finite()
        && matrix.x_axis.w.abs() < 1e-5
        && matrix.y_axis.w.abs() < 1e-5
        && matrix.z_axis.w.abs() < 1e-5
        && (matrix.w_axis.w - 1.0).abs() < 1e-5
}

#[cfg(test)]
#[path = "../tests/project/skeleton.rs"]
mod tests;

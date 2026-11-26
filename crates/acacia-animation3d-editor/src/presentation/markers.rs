//! The markers a pose preview draws in the viewport: a box per bone, a bar to
//! its parent, and the selected bone's axes, all in model space. Colours index
//! the viewport's marker palette: 0 blue, 1 orange, 2 yellow, then the red,
//! green and blue of the X, Y and Z axes.

use acacia_editor::package::{PreviewMarker, PreviewMarkers};
use acacia_editor::state::{SkeletonPoseView, SkeletonPreviewMode};
use glam::{Mat4, Quat, Vec3};

use crate::clip_preview::{ClipPosePreview, ClipPreviewSnapshot};
#[cfg(feature = "graph")]
use crate::ik_authoring::IkPosePreview;
use crate::pose_preview::PosePreviewFrame;
use crate::retarget_authoring::RetargetPosePreview;

/// A skeleton's rest pose in blue, its bind pose in orange, or both.
pub(crate) fn skeleton(
    pose: &SkeletonPoseView,
    mode: SkeletonPreviewMode,
    selected: Option<usize>,
) -> PreviewMarkers {
    framed(
        pose_markers(pose, mode, selected),
        pose.bounds_min,
        pose.bounds_max,
    )
}

/// The source pose in blue and the target pose in orange.
pub(crate) fn retarget(pose: &RetargetPosePreview) -> PreviewMarkers {
    let thickness = thickness(pose.bounds_min, pose.bounds_max);
    let mut markers = Vec::new();
    for (pose, color) in [(&pose.source, 0), (&pose.target, 1)] {
        let bones: Vec<_> = pose
            .parents
            .iter()
            .copied()
            .zip(pose.model_matrices.iter().map(Mat4::from_cols_array))
            .collect();
        append_pose_markers(&mut markers, &bones, |_| color, None, thickness);
    }
    framed(markers, pose.bounds_min, pose.bounds_max)
}

/// The solved pose, with the bones the node names and the targets a drag can
/// move standing out from it.
#[cfg(feature = "graph")]
pub(crate) fn ik(pose: &IkPosePreview) -> PreviewMarkers {
    framed(ik_pose_markers(pose), pose.bounds_min, pose.bounds_max)
}

/// The sampled pose in place, with the path the clip's root motion takes and
/// where along it this frame is.
pub(crate) fn clip(
    preview: &ClipPreviewSnapshot,
    pose: &ClipPosePreview,
    selected: Option<usize>,
) -> PreviewMarkers {
    framed(
        clip_pose_markers(preview, pose, selected),
        preview.facts.bounds_min,
        preview.facts.bounds_max,
    )
}

/// One evaluated pose, the way a retarget preview shows its source.
pub(crate) fn pose_frame(pose: &PosePreviewFrame) -> PreviewMarkers {
    framed(
        weighted_markers(pose, &|_| 0, None),
        pose.bounds_min,
        pose.bounds_max,
    )
}

/// One pose with each bone coloured by what a mask lets through to it.
pub(crate) fn bone_weights(
    pose: &PosePreviewFrame,
    weights: &[f64],
    selected: Option<usize>,
) -> PreviewMarkers {
    let color = |bone: usize| weights.get(bone).map_or(0, |weight| weight_color(*weight));
    framed(
        weighted_markers(pose, &color, selected),
        pose.bounds_min,
        pose.bounds_max,
    )
}

fn framed(
    markers: Vec<PreviewMarker>,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
) -> PreviewMarkers {
    PreviewMarkers {
        markers,
        bounds_min,
        bounds_max,
    }
}

/// Bars and boxes scale with the pose, so a small rig and a large one read
/// alike.
fn thickness(bounds_min: [f32; 3], bounds_max: [f32; 3]) -> f32 {
    ((Vec3::from_array(bounds_max) - Vec3::from_array(bounds_min)).length() * 0.006).max(0.001)
}

fn marker(position: Vec3, rotation: Quat, scale: Vec3, color: usize) -> PreviewMarker {
    PreviewMarker {
        position: position.to_array(),
        rotation: rotation.to_array(),
        scale: scale.to_array(),
        color,
    }
}

fn pose_markers(
    pose: &SkeletonPoseView,
    mode: SkeletonPreviewMode,
    selected: Option<usize>,
) -> Vec<PreviewMarker> {
    let thickness = thickness(pose.bounds_min, pose.bounds_max);
    let mut markers = Vec::new();
    for (bind, color) in [(false, 0), (true, 1)] {
        if bind && mode == SkeletonPreviewMode::Rest || !bind && mode == SkeletonPreviewMode::Bind {
            continue;
        }
        let bones: Vec<_> = pose
            .bones
            .iter()
            .map(|bone| {
                (
                    bone.parent,
                    Mat4::from_cols_array(if bind {
                        &bone.bind_model
                    } else {
                        &bone.rest_model
                    }),
                )
            })
            .collect();
        append_pose_markers(&mut markers, &bones, |_| color, selected, thickness);
    }
    markers
}

/// Blue where a mask keeps the layer out, green where it lets it through whole,
/// orange in between.
fn weight_color(weight: f64) -> usize {
    if weight <= 0.0 {
        0
    } else if weight >= 1.0 {
        4
    } else {
        1
    }
}

fn weighted_markers(
    pose: &PosePreviewFrame,
    color: &dyn Fn(usize) -> usize,
    selected: Option<usize>,
) -> Vec<PreviewMarker> {
    let thickness = thickness(pose.bounds_min, pose.bounds_max);
    let bones: Vec<_> = pose
        .parents
        .iter()
        .copied()
        .zip(pose.model_matrices.iter().map(Mat4::from_cols_array))
        .collect();
    let mut markers = Vec::new();
    append_pose_markers(&mut markers, &bones, color, selected, thickness);
    markers
}

fn clip_pose_markers(
    preview: &ClipPreviewSnapshot,
    pose: &ClipPosePreview,
    selected: Option<usize>,
) -> Vec<PreviewMarker> {
    let facts = &preview.facts;
    let thickness = thickness(facts.bounds_min, facts.bounds_max);
    let bones: Vec<_> = pose
        .parents
        .iter()
        .copied()
        .zip(
            pose.bones
                .iter()
                .map(|bone| Mat4::from_cols_array(&bone.model)),
        )
        .collect();
    let mut markers = Vec::new();
    append_pose_markers(&mut markers, &bones, |_| 0, selected, thickness);
    for step in facts.root_motion_trail.windows(2) {
        let (start, end) = (Vec3::from_array(step[0]), Vec3::from_array(step[1]));
        markers.extend(link(start, end, thickness, 1));
    }
    if let Some(root) = &preview.frame.root_motion {
        markers.push(marker(
            Vec3::from_array(root.translation),
            Quat::IDENTITY,
            Vec3::splat(thickness * 3.0),
            1,
        ));
    }
    markers
}

#[cfg(feature = "graph")]
fn ik_pose_markers(pose: &IkPosePreview) -> Vec<PreviewMarker> {
    let thickness = thickness(pose.bounds_min, pose.bounds_max);
    let bones: Vec<_> = pose
        .frame
        .parents
        .iter()
        .copied()
        .zip(pose.frame.model_matrices.iter().map(Mat4::from_cols_array))
        .collect();
    let mut markers = Vec::new();
    append_pose_markers(&mut markers, &bones, |_| 0, None, thickness);
    let cube = |position: Vec3, size: f32, color: usize| {
        marker(
            position,
            Quat::IDENTITY,
            Vec3::splat(thickness * size),
            color,
        )
    };
    for (_, matrix) in pose.bones.iter().filter_map(|bone| bones.get(*bone)) {
        markers.push(cube(matrix.w_axis.truncate(), 3.0, 2));
    }
    for handle in &pose.handles {
        markers.push(cube(Vec3::from_array(handle.position), 5.0, 1));
    }
    markers
}

fn append_pose_markers(
    markers: &mut Vec<PreviewMarker>,
    bones: &[(Option<usize>, Mat4)],
    color: impl Fn(usize) -> usize,
    selected: Option<usize>,
    thickness: f32,
) {
    for (index, (parent, matrix)) in bones.iter().enumerate() {
        let position = matrix.w_axis.truncate();
        let highlighted = selected == Some(index);
        let color = if highlighted { 2 } else { color(index) };
        markers.push(marker(
            position,
            Quat::IDENTITY,
            Vec3::splat(thickness * if highlighted { 3.0 } else { 2.0 }),
            color,
        ));
        if let Some((_, matrix)) = parent.and_then(|index| bones.get(index))
            && let Some(marker) = link(matrix.w_axis.truncate(), position, thickness, color)
        {
            markers.push(marker);
        }
        if highlighted {
            for (index, axis) in [matrix.x_axis, matrix.y_axis, matrix.z_axis]
                .into_iter()
                .enumerate()
            {
                let end = position + axis.truncate().normalize_or_zero() * thickness * 12.0;
                if let Some(marker) = link(position, end, thickness, 3 + index) {
                    markers.push(marker);
                }
            }
        }
    }
}

fn link(start: Vec3, end: Vec3, thickness: f32, color: usize) -> Option<PreviewMarker> {
    let delta = end - start;
    let length = delta.length();
    if !length.is_finite() || length <= f32::EPSILON {
        return None;
    }
    Some(marker(
        (start + end) * 0.5,
        Quat::from_rotation_arc(Vec3::Y, delta / length),
        Vec3::new(thickness, length, thickness),
        color,
    ))
}

#[cfg(test)]
#[path = "../tests/presentation/markers.rs"]
mod tests;

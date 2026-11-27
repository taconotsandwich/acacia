use super::*;
use acacia_editor::state::SkeletonBoneView;

fn at(marker: &PreviewMarker) -> Vec3 {
    Vec3::from_array(marker.position)
}

// The bind pose sits above the ground plane: on it, the grid's red X axis would
// cover the orange bind markers in the rasterized preview.
fn bind(index: usize) -> Vec3 {
    Vec3::new(index as f32, 1.0, 0.0)
}

pub(crate) fn pose() -> SkeletonPoseView {
    SkeletonPoseView {
        bones: (0..2)
            .map(|index| SkeletonBoneView {
                index,
                parent: (index == 1).then_some(0),
                path: vec![format!("bone{index}")],
                rest_translation: [0.0, index as f32, 0.0],
                rest_rotation: Quat::IDENTITY.to_array(),
                rest_scale: [1.0; 3],
                rest_model: Mat4::from_translation(Vec3::Y * index as f32).to_cols_array(),
                inverse_bind: Mat4::from_translation(-bind(index)).to_cols_array(),
                bind_model: Mat4::from_translation(bind(index)).to_cols_array(),
            })
            .collect(),
        bounds_min: [0.0; 3],
        bounds_max: [1.0, 1.0, 0.0],
    }
}

#[test]
fn preview_geometry_exposes_rest_bind_difference_in_the_actual_mesh_transforms() {
    let rest = pose_markers(&pose(), SkeletonPreviewMode::Rest, None);
    let bind = pose_markers(&pose(), SkeletonPreviewMode::Bind, None);
    assert_eq!(rest.len(), 3);
    assert_eq!(bind.len(), 3);
    assert_eq!(at(&rest[1]), Vec3::Y);
    assert_eq!(at(&bind[1]), Vec3::new(1.0, 1.0, 0.0));
    assert!(rest.iter().all(|marker| marker.color == 0));
    assert!(bind.iter().all(|marker| marker.color == 1));
    let overlay = pose_markers(&pose(), SkeletonPreviewMode::Overlay, Some(1));
    assert_eq!(overlay.len(), 12);
    assert_eq!(overlay.iter().filter(|marker| marker.color == 2).count(), 4);
}

fn clip_output(position: Vec3) -> crate::clip_preview::ClipBoneOutput {
    let model = Mat4::from_translation(position);
    crate::clip_preview::ClipBoneOutput {
        local: acacia_animation3d::BoneTransform::IDENTITY,
        model: model.to_cols_array(),
        skinning: model.to_cols_array(),
        rigid: Ok(acacia_animation3d::BoneTransform::IDENTITY),
    }
}

#[cfg(feature = "graph")]
#[test]
fn a_solved_pose_marks_the_bones_the_node_names_and_the_targets_a_drag_can_move() {
    use crate::ik_authoring::{IkHandle, IkPosePreview};
    use crate::retarget_authoring::RetargetPoseFrame;
    let at_matrix = |position: Vec3| Mat4::from_translation(position).to_cols_array();
    let pose = IkPosePreview {
        frame: RetargetPoseFrame {
            parents: vec![None, Some(0), Some(1)],
            model_matrices: vec![
                at_matrix(Vec3::ZERO),
                at_matrix(Vec3::Y),
                at_matrix(Vec3::Y * 2.0),
            ],
        },
        bones: vec![1, 2, 9],
        handles: vec![IkHandle {
            variable: acacia_graph::VariableId::new(),
            label: "Target".into(),
            position: [1.0, 2.0, 3.0],
        }],
        bounds_min: [0.0; 3],
        bounds_max: [0.0, 2.0, 0.0],
    };
    let markers = ik_pose_markers(&pose);
    let named: Vec<_> = markers.iter().filter(|marker| marker.color == 2).collect();
    assert_eq!(named.len(), 2, "the bone the skeleton lacks draws nothing");
    assert_eq!(at(named[0]), Vec3::Y);
    assert_eq!(at(named[1]), Vec3::Y * 2.0);
    let target = markers.last().unwrap();
    assert_eq!(target.color, 1);
    assert_eq!(at(target), Vec3::new(1.0, 2.0, 3.0));
    assert!(
        target.scale[0] > named[0].scale[0],
        "a target stands out from the bones"
    );
}

#[test]
fn a_clip_frame_draws_the_sampled_pose_and_where_root_motion_has_reached() {
    use crate::clip_preview::{
        ClipPosePreview, ClipPreviewFacts, ClipPreviewFrame, ClipPreviewSnapshot,
        ClipRootMotionPreview,
    };
    let pose = ClipPosePreview {
        parents: vec![None, Some(0)],
        bones: vec![clip_output(Vec3::ZERO), clip_output(Vec3::Y * 3.0)],
    };
    let mut facts = ClipPreviewFacts::unreadable("");
    facts.bounds_min = [0.0; 3];
    facts.bounds_max = [0.0, 3.0, 2.0];
    facts.root_motion_trail = vec![[0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 2.0]];
    let preview = ClipPreviewSnapshot {
        asset_id: "clip".into(),
        playing: false,
        revision: 1,
        facts,
        frame: ClipPreviewFrame {
            time: 0.5,
            pose: Ok(pose.clone()),
            morphs: Vec::new(),
            root_motion: Some(ClipRootMotionPreview {
                translation: [0.0, 0.0, 1.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
            }),
        },
        notices: Vec::new(),
    };

    let markers = clip_pose_markers(&preview, &pose, None);
    let in_pose: Vec<_> = markers.iter().filter(|marker| marker.color == 0).collect();
    assert!(
        in_pose.iter().any(|marker| at(marker) == Vec3::Y * 3.0),
        "the bone sits where the sample put it"
    );
    let on_trail: Vec<_> = markers.iter().filter(|marker| marker.color == 1).collect();
    assert_eq!(
        on_trail.len(),
        3,
        "two trail steps and the frame's position"
    );
    assert_eq!(at(on_trail[2]), Vec3::new(0.0, 0.0, 1.0));

    let selected = clip_pose_markers(&preview, &pose, Some(1));
    assert!(selected.iter().any(|marker| marker.color == 2));
    assert!(!markers.iter().any(|marker| marker.color == 2));
}

#[test]
fn link_ends_and_selected_axes_match_model_space_without_zero_length_nans() {
    let marker = link(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, -2.0, 3.0), 0.01, 0).unwrap();
    let matrix = Mat4::from_scale_rotation_translation(
        Vec3::from_array(marker.scale),
        Quat::from_array(marker.rotation),
        Vec3::from_array(marker.position),
    );
    assert!((matrix.transform_point3(Vec3::Y * -0.5) - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-5);
    assert!((matrix.transform_point3(Vec3::Y * 0.5) - Vec3::new(1.0, -2.0, 3.0)).length() < 1e-5);
    assert!(link(Vec3::ZERO, Vec3::ZERO, 0.01, 0).is_none());
    assert!(link(Vec3::ZERO, Vec3::NAN, 0.01, 0).is_none());
}

/// A preview's frame draws a marker per bone and one per bone with a parent, as
/// every other pose preview does; the viewport spawns one box per marker.
#[test]
fn pose_graph_frame_draws_a_marker_per_bone_and_link() {
    let frame = PosePreviewFrame {
        parents: vec![None, Some(0)],
        model_matrices: vec![
            Mat4::IDENTITY.to_cols_array(),
            Mat4::from_translation(Vec3::Y).to_cols_array(),
        ],
        bounds_min: [0.0; 3],
        bounds_max: [0.0, 1.0, 0.0],
    };
    assert_eq!(pose_frame(&frame).markers.len(), 3);
    assert_eq!(
        bone_weights(&frame, &[0.0, 1.0], Some(1)).markers.len(),
        6,
        "the selected bone adds its axes"
    );
}

/// A mask colours each bone and the link to its parent by what it lets through.
#[test]
fn bone_weights_colour_each_bone_and_keep_the_selected_one_marked() {
    let frame = PosePreviewFrame {
        parents: vec![None, Some(0), Some(1)],
        model_matrices: (0..3)
            .map(|index| Mat4::from_translation(Vec3::Y * index as f32).to_cols_array())
            .collect(),
        bounds_min: [0.0; 3],
        bounds_max: [0.0, 2.0, 0.0],
    };
    let weights = [0.0, 0.5, 1.0];
    let color = |bone: usize| weight_color(weights[bone]);
    let colors = |selected| -> Vec<usize> {
        weighted_markers(&frame, &color, selected)
            .iter()
            .map(|marker| marker.color)
            .collect()
    };
    // A bone, then its link, then the next bone.
    assert_eq!(colors(None), [0, 1, 1, 4, 4]);
    assert_eq!(colors(Some(1))[1..3], [2, 2]);
}

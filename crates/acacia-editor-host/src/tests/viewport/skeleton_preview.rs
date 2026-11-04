use super::*;
use acacia_editor::pose_preview::PosePreviewFrame;
use acacia_editor::state::SkeletonBoneView;

// The bind pose sits above the ground plane: on it, the grid's red X axis would
// cover the orange bind markers in the rasterized preview.
fn bind(index: usize) -> Vec3 {
    Vec3::new(index as f32, 1.0, 0.0)
}

fn pose() -> SkeletonPoseView {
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
    assert_eq!(rest[1].transform.position, Vec3::Y);
    assert_eq!(bind[1].transform.position, Vec3::new(1.0, 1.0, 0.0));
    assert!(rest.iter().all(|marker| marker.color == 0));
    assert!(bind.iter().all(|marker| marker.color == 1));
    let overlay = pose_markers(&pose(), SkeletonPreviewMode::Overlay, Some(1));
    assert_eq!(overlay.len(), 12);
    assert_eq!(overlay.iter().filter(|marker| marker.color == 2).count(), 4);
}

fn clip_output(position: Vec3) -> acacia_editor::clip_preview::ClipBoneOutput {
    let model = Mat4::from_translation(position);
    acacia_editor::clip_preview::ClipBoneOutput {
        local: acacia_animation3d::BoneTransform::IDENTITY,
        model: model.to_cols_array(),
        skinning: model.to_cols_array(),
        rigid: Ok(acacia_animation3d::BoneTransform::IDENTITY),
    }
}

#[cfg(feature = "editor-package-acacia-graph")]
#[test]
fn a_solved_pose_marks_the_bones_the_node_names_and_the_targets_a_drag_can_move() {
    use acacia_editor::ik_authoring::{IkHandle, IkPosePreview};
    use acacia_editor::retarget_authoring::RetargetPoseFrame;
    let at = |position: Vec3| Mat4::from_translation(position).to_cols_array();
    let pose = IkPosePreview {
        frame: RetargetPoseFrame {
            parents: vec![None, Some(0), Some(1)],
            model_matrices: vec![at(Vec3::ZERO), at(Vec3::Y), at(Vec3::Y * 2.0)],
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
    assert_eq!(named[0].transform.position, Vec3::Y);
    assert_eq!(named[1].transform.position, Vec3::Y * 2.0);
    let target = markers.last().unwrap();
    assert_eq!(target.color, 1);
    assert_eq!(target.transform.position, Vec3::new(1.0, 2.0, 3.0));
    assert!(
        target.transform.scale.x > named[0].transform.scale.x,
        "a target stands out from the bones"
    );
}

#[test]
fn a_clip_frame_draws_the_sampled_pose_and_where_root_motion_has_reached() {
    use acacia_editor::clip_preview::{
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
        in_pose
            .iter()
            .any(|marker| marker.transform.position == Vec3::Y * 3.0),
        "the bone sits where the sample put it"
    );
    let on_trail: Vec<_> = markers.iter().filter(|marker| marker.color == 1).collect();
    assert_eq!(
        on_trail.len(),
        3,
        "two trail steps and the frame's position"
    );
    assert_eq!(on_trail[2].transform.position, Vec3::new(0.0, 0.0, 1.0));

    let selected = clip_pose_markers(&preview, &pose, Some(1));
    assert!(selected.iter().any(|marker| marker.color == 2));
    assert!(!markers.iter().any(|marker| marker.color == 2));
}

#[test]
fn link_ends_and_selected_axes_match_model_space_without_zero_length_nans() {
    let marker = link(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, -2.0, 3.0), 0.01, 0).unwrap();
    let matrix = Mat4::from_scale_rotation_translation(
        marker.transform.scale,
        marker.transform.rotation,
        marker.transform.position,
    );
    assert!((matrix.transform_point3(Vec3::Y * -0.5) - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-5);
    assert!((matrix.transform_point3(Vec3::Y * 0.5) - Vec3::new(1.0, -2.0, 3.0)).length() < 1e-5);
    assert!(link(Vec3::ZERO, Vec3::ZERO, 0.01, 0).is_none());
    assert!(link(Vec3::ZERO, Vec3::NAN, 0.01, 0).is_none());
}

/// A preview's frame draws a marker per bone and one per bone with a parent, as
/// every other pose preview does.
#[test]
fn pose_graph_frame_draws_a_marker_per_bone_and_link() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    let frame = PosePreviewFrame {
        parents: vec![None, Some(0)],
        model_matrices: vec![
            Mat4::IDENTITY.to_cols_array(),
            Mat4::from_translation(Vec3::Y).to_cols_array(),
        ],
        bounds_min: [0.0; 3],
        bounds_max: [0.0, 1.0, 0.0],
    };
    let before = renderer.world_entity_count();
    renderer.show_pose_frame(&frame, true);
    assert_eq!(renderer.world_entity_count(), before + 3);
    // Markers add up until the preview's caller reloads the world.
    let before = renderer.world_entity_count();
    renderer.show_bone_weights(&frame, &[0.0, 1.0], Some(1), false);
    assert_eq!(
        renderer.world_entity_count(),
        before + 6,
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

#[test]
fn skeleton_preview_rasterizes_both_poses_and_replaces_previous_markers() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(256, 256, gpu);
    let world = acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: AssetId::new().uuid(),
            name: "Skeleton preview".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: AssetId::new().uuid(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    let render = |renderer: &mut ViewportRenderer| {
        renderer
            .capture_frame(
                acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap()
    };
    renderer.reload_world(&world).unwrap();
    let root_entities = renderer.world_entity_count();
    renderer.show_skeleton_pose(&pose(), SkeletonPreviewMode::Rest, None, true);
    assert_eq!(renderer.world_entity_count(), root_entities + 3);
    let old_entities = renderer.world_entities.clone();
    let rest = render(&mut renderer);
    renderer.reload_world(&world).unwrap();
    assert_eq!(renderer.world_entity_count(), root_entities);
    for entity in old_entities {
        assert!(
            renderer
                .app
                .world
                .get_component::<MeshFilter3D>(entity)
                .is_none()
        );
    }
    renderer.show_skeleton_pose(&pose(), SkeletonPreviewMode::Bind, None, false);
    assert_eq!(renderer.world_entity_count(), root_entities + 3);
    let bind = render(&mut renderer);
    let changed = rest
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bind.as_chunks::<4>().0)
        .filter(|(rest, bind)| rest != bind)
        .count();
    assert!(
        changed > 32,
        "changing rest to bind must change rendered pixels; changed {changed}"
    );
    renderer.reload_world(&world).unwrap();
    assert_eq!(renderer.world_entity_count(), root_entities);
    let empty = render(&mut renderer);
    let blue = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|rgba| u16::from(rgba[2]) > u16::from(rgba[0]) + 30 && rgba[2] > rgba[1])
            .count()
    };
    let orange = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|rgba| u16::from(rgba[0]) > u16::from(rgba[2]) + 30 && rgba[0] > rgba[1])
            .count()
    };
    assert!(
        blue(&rest) > blue(&empty) + 32,
        "the rest pose must rasterize blue markers; rest {}, empty {}",
        blue(&rest),
        blue(&empty)
    );
    assert!(
        orange(&bind) > orange(&empty) + 32,
        "the bind pose must rasterize orange markers; bind {}, empty {}",
        orange(&bind),
        orange(&empty)
    );
}

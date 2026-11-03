use super::*;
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

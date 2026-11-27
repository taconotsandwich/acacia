use super::*;
use crate::viewport_contract::ViewportRenderer;
#[cfg(feature = "editor-package-acacia-rendering3d")]
use crate::viewport_preview_key::{ViewportPreviewKey, ViewportSourceStamp, viewport_source_stamp};
#[cfg(feature = "editor-package-acacia-rendering3d")]
use std::path::Path;

#[test]
fn missing_world_document_loads_an_empty_preview_then_stays_idle() {
    let session = EditorSession::new();
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let mut renderer = ViewportRenderer::new(64, 64);
    let mut active_key = None;

    assert_eq!(
        sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key),
        Ok(true)
    );
    assert_eq!(
        active_key,
        Some(ViewportPreviewKey::Empty { context: "world" })
    );
    assert_eq!(
        sync_authoring_viewport_preview(&session, &mut renderer, &mut active_key),
        Ok(false)
    );
}

#[test]
#[cfg(feature = "editor-package-acacia-rendering3d")]
fn ui_document_selection_change_keeps_preview_content_current() {
    let source_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let source_stamp: ViewportSourceStamp =
        viewport_source_stamp(&source_path).expect("shell manifest must have source metadata");
    let mut preview = empty_viewport_preview_world("asset");
    preview.key = ViewportPreviewKey::UiDocument {
        asset_id: "document-id".to_string(),
        source_path: "ui/hud.html".to_string(),
        preview_mode: "document",
        render_size: [1920, 1080],
        source_stamp,
    };
    preview.ui_selection = Some("first".to_string());
    let active_key = preview.key.clone();

    preview.ui_selection = Some("second".to_string());

    assert_eq!(preview.ui_selection.as_deref(), Some("second"));
    assert!(preview_content_matches(Some(&active_key), &preview.key));
}
#[cfg(test)]
mod thumbnail_tests {
    use super::super::*;

    fn quat(rotation: [f32; 4]) -> Quat {
        Quat::from_array(rotation)
    }

    #[test]
    fn framing_is_finite_and_looks_from_the_default_three_quarter_angle() {
        let framing = frame_thumbnail_camera([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let position = Vec3::from_array(framing.transform.position);
        assert!(position.is_finite(), "camera position must be finite");
        assert!(framing.near.is_finite() && framing.near > 0.0);
        assert!(framing.far.is_finite() && framing.far > framing.near);

        // The eye sits above and offset from the centered box: the editor's
        // -135deg yaw / +35deg pitch puts the camera in the (+x, +y, +z) octant
        // (forward = rotation * +Z points back toward the origin along (-,-,-)).
        assert!(position.y > 0.0, "3/4 look is pitched down from above");
        assert!(
            position.z > 0.0 && position.x > 0.0,
            "camera sits off a front corner"
        );

        // The view vector (rotation * +Z) points back toward the centered model.
        let forward = quat(framing.transform.rotation) * Vec3::Z;
        let to_center = (Vec3::ZERO - position).normalize();
        assert!(
            forward.dot(to_center) > 0.9,
            "camera must look at the model center, got dot {}",
            forward.dot(to_center)
        );
    }

    #[test]
    fn degenerate_bounds_still_frame_a_finite_camera() {
        for (min, max) in [
            ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),    // zero-size point
            ([1.0, 1.0, 1.0], [-1.0, -1.0, -1.0]), // inverted extents
            ([f32::NAN, 0.0, 0.0], [f32::INFINITY, 1.0, 1.0]), // non-finite
        ] {
            let framing = frame_thumbnail_camera(min, max);
            assert!(
                Vec3::from_array(framing.transform.position).is_finite(),
                "position must be finite for bounds {min:?}..{max:?}"
            );
            assert!(quat(framing.transform.rotation).is_finite());
            assert!(framing.near.is_finite() && framing.near > 0.0);
            assert!(framing.far.is_finite() && framing.far > framing.near);
        }
    }

    #[test]
    fn a_larger_model_pushes_the_camera_further_out() {
        let near = frame_thumbnail_camera([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
        let far = frame_thumbnail_camera([-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]);
        assert!(
            Vec3::from_array(far.transform.position).length()
                > Vec3::from_array(near.transform.position).length(),
            "the camera must back off to keep a bigger model framed"
        );
    }

    #[test]
    fn preview_world_has_deterministic_ids_and_the_expected_nodes() {
        let a = thumbnail_preview_world("assets/hero.fbx#node.acacia", None);
        let b = thumbnail_preview_world("assets/hero.fbx#node.acacia", None);
        assert_eq!(a.header.id, b.header.id, "ids must be stable across builds");
        let ids_a: Vec<_> = a.nodes.iter().map(|n| n.id).collect();
        let ids_b: Vec<_> = b.nodes.iter().map(|n| n.id).collect();
        assert_eq!(ids_a, ids_b);

        // Probe world (no bounds): root + instance + light, no camera.
        assert_eq!(a.nodes.len(), 3);
        let instance = a
            .nodes
            .iter()
            .find(|n| n.instance.as_deref() == Some("assets/hero.fbx#node.acacia"))
            .expect("an instance node of the model fragment");
        assert_eq!(instance.dimension.as_deref(), Some("3d"));
        assert!(
            a.nodes
                .iter()
                .any(|n| n.components.contains_key("DirectionalLight3D"))
        );
        assert!(
            !a.nodes
                .iter()
                .any(|n| n.components.contains_key("Camera3D"))
        );
    }

    #[test]
    fn framed_preview_world_adds_a_child_camera_and_light_under_one_root() {
        let world = thumbnail_preview_world(
            "assets/hero.fbx#node.acacia",
            Some(([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0])),
        );
        assert_eq!(world.nodes.len(), 4, "root + instance + light + camera");
        let root = world
            .nodes
            .iter()
            .find(|n| n.parent.is_none())
            .expect("a single root");
        let camera = world
            .nodes
            .iter()
            .find(|n| n.components.contains_key("Camera3D"))
            .expect("a framed Camera3D");
        let light = world
            .nodes
            .iter()
            .find(|n| n.components.contains_key("DirectionalLight3D"))
            .expect("a DirectionalLight3D");
        assert_eq!(camera.parent, Some(root.id));
        assert_eq!(light.parent, Some(root.id));

        // The camera clears to the studio background as an authored solid color.
        let camera_table = camera.components["Camera3D"].as_table().unwrap();
        assert_eq!(
            camera_table.get("ClearMode").and_then(|v| v.as_str()),
            Some("SolidColor")
        );
        assert!(acacia_node::component_table_enabled(camera_table));
    }
}

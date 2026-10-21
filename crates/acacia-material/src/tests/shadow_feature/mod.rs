use super::*;

#[test]
fn shadow_feature_id() {
    let feature = ShadowFeature;
    assert_eq!(feature.id(), "acacia::shadow_csm");
}

#[test]
fn shadow_feature_produces_depth() {
    let feature = ShadowFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert_eq!(produces[0], PipelineSlot::Depth("shadow_atlas".into()));
}

#[test]
fn shadow_feature_requires_nothing() {
    let feature = ShadowFeature;
    assert!(feature.requires().is_empty());
}

#[test]
fn shadow_feature_builds_pass() {
    let feature = ShadowFeature;
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();
    feature.build(&mut graph, &world);
    assert_eq!(graph.pass_count(), 1);
    assert_eq!(graph.resource_count(), 1);
}

#[test]
fn shadow_feature_is_active_by_default() {
    let feature = ShadowFeature;
    assert!(feature.is_active());
}

#[test]
fn frustum_corners_at_identity_are_finite() {
    let inv_vp = Mat4::IDENTITY;
    let corners = frustum_corners_world(inv_vp, 0.0, 1.0);
    for corner in &corners {
        assert!(corner.x.is_finite());
        assert!(corner.y.is_finite());
        assert!(corner.z.is_finite());
    }
}

#[test]
fn view_depth_to_ndc_supports_each_camera_projection() {
    let near = 0.1;
    let far = 100.0;
    for projection in [
        glam::camera::rh::proj::directx::perspective(1.0, 1.0, near, far),
        glam::camera::rh::proj::directx::orthographic(-8.0, 8.0, -5.0, 5.0, near, far),
    ] {
        let ndc_near = view_depth_to_ndc(near, projection);
        let ndc_far = view_depth_to_ndc(far, projection);
        assert!(
            (ndc_near - 0.0).abs() < 1e-5,
            "near NDC should be ~0: {ndc_near}"
        );
        assert!(
            (ndc_far - 1.0).abs() < 1e-5,
            "far NDC should be ~1: {ndc_far}"
        );
    }
}

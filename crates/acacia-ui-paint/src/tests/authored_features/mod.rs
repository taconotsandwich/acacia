use super::*;

#[test]
fn registers_the_ui_features_for_both_camera_kinds_by_their_asset_types() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);

    let described: Vec<_> = registry
        .descriptors()
        .iter()
        .map(|descriptor| (descriptor.id(), descriptor.asset_type(), descriptor.kinds().len()))
        .collect();
    assert_eq!(
        described,
        [
            ("acacia::ui_overlay", "acacia.uipaint.uioverlayfeature", 2),
            ("acacia::ui_screen_camera", "acacia.uipaint.uiscreencamerafeature", 2),
            ("acacia::ui_world_space", "acacia.uipaint.uiworldspacefeature", 2),
        ]
    );
    for kind in [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D] {
        for descriptor in registry.descriptors() {
            let feature = registry
                .construct(descriptor.id(), &Default::default(), kind)
                .expect("each UI feature constructs for either kind");
            assert_eq!(feature.id(), descriptor.id());
        }
    }
}

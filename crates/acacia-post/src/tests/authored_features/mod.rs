use super::*;
use acacia_render::CameraSourceKind;
use acacia_render::config::authored_feature_catalog;

#[test]
fn registers_exactly_the_post_catalog_features() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);

    for descriptor in authored_feature_catalog() {
        let expected = descriptor.required_package == "acacia-post";
        assert_eq!(
            registry.contains(descriptor.feature_id),
            expected,
            "feature {} presence must match its acacia-post ownership",
            descriptor.feature_id
        );
    }
}

#[test]
fn constructs_a_feature_from_empty_settings() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);

    let feature = registry
        .construct("acacia::bloom", &Table::new(), CameraSourceKind::Camera3D)
        .expect("bloom constructs from empty settings");
    assert_eq!(feature.id(), "acacia::bloom");
}

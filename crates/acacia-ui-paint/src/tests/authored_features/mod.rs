use super::*;
use acacia_render::config::authored_feature_catalog;

#[test]
fn registers_exactly_the_ui_catalog_features() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);

    for descriptor in authored_feature_catalog() {
        let expected = descriptor.required_package == "acacia-ui";
        assert_eq!(
            registry.contains(descriptor.feature_id),
            expected,
            "feature {} presence must match its acacia-ui ownership",
            descriptor.feature_id
        );
    }
}

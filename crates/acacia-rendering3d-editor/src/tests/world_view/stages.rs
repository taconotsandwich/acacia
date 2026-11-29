#[test]
fn pipeline_features_are_owned_by_the_package_stages() {
    let stages_src = include_str!("../../world_view/stages.rs");

    for marker in [
        "fn remove_pipeline_features(",
        "fn add_tonemap_feature(",
        "fn add_composite_feature(",
    ] {
        assert!(
            stages_src.contains(marker),
            "3D World View stages module must own `{marker}` routing"
        );
    }
}

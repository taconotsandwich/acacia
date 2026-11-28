#[test]
fn pipeline_features_are_owned_by_the_package_stages() {
    let stages_src = include_str!("../../world_view/stages.rs");

    assert!(
        stages_src.contains("fn add_pipeline_features("),
        "2D World View stages module must own `add_pipeline_features` routing"
    );
}

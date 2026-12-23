use super::*;

#[test]
fn the_post_package_lets_zone_profiles_hold_the_looks_of_its_effects() {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-core".into(), "acacia-post".into()],
        ..RuntimeConfig::default()
    };

    add_post_plugins(&mut app, &config);

    let registry = app
        .world
        .get_resource::<acacia_zone::ZoneOverrideRegistry>()
        .expect("the post package registers its zone overrides");
    let mut types = acacia_zone::engine::zone_schemas(&registry)
        .into_iter()
        .map(|(schema, _)| schema.type_name)
        .collect::<Vec<_>>();
    types.sort_unstable();
    let mut expected = vec!["acacia.post.Bloom", "acacia.post.ColorGrading", "acacia.post.Tonemap"];
    #[cfg(feature = "acacia-rendering3d")]
    expected.extend(["acacia.post.DepthOfField", "acacia.post.MotionBlur"]);
    expected.sort_unstable();
    assert_eq!(types, expected);
}

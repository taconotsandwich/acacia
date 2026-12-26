use acacia_shader_test_support::set_names;

#[test]
fn all_render_capabilities_cover_the_whole_validation_corpus_once() {
    let registry = crate::package_shaders::registry();
    let registries = acacia_shader_aot::player_shader_registries(
        &registry.groups,
        &[
            "acacia-rendering",
            "acacia-rendering2d",
            "acacia-animation2d",
            "acacia-tilemap",
            "acacia-rendering3d",
            "acacia-post",
            "acacia-lighting2d",
            "acacia-terrain3d",
            "acacia-terrain2d",
            "acacia-ui",
            "acacia-particles2d",
            "acacia-particles3d",
            "acacia-environment3d",
            "acacia-water",
        ],
    );
    let selected_count: usize = registries.iter().map(|(_, sets)| sets.len()).sum();
    let corpus_count: usize = registry.registries.iter().map(|(_, sets)| sets.len()).sum();
    assert_eq!(set_names(&registries), set_names(&registry.registries));
    assert_eq!(selected_count, corpus_count);
}

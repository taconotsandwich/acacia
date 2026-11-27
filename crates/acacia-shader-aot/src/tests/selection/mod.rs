use super::*;
use acacia_shader_test_support::set_names;

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-tilemap",
    feature = "acacia-rendering3d",
    feature = "acacia-post",
    feature = "acacia-lighting2d",
    feature = "acacia-terrain3d",
    feature = "acacia-terrain2d",
    feature = "acacia-ui",
    feature = "acacia-particles2d",
    feature = "acacia-particles3d",
    feature = "acacia-environment3d",
    feature = "acacia-water"
))]
#[test]
fn all_render_capabilities_cover_the_whole_validation_corpus_once() {
    let registries = player_shader_registries(&[
        "acacia-rendering",
        "acacia-rendering2d",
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
    ]);
    let selected_count: usize = registries.iter().map(|(_, sets)| sets.len()).sum();
    let corpus_count: usize = crate::ENGINE_SHADER_REGISTRIES
        .iter()
        .map(|(_, sets)| sets.len())
        .sum();
    assert_eq!(
        set_names(&registries),
        set_names(crate::ENGINE_SHADER_REGISTRIES)
    );
    assert_eq!(selected_count, corpus_count);
}

use acacia_rendering_editor::viewport::test_support::scene_view_2d::square_and_background;

/// A 2D-only player with post effects draws its 2D layer into `hdr`, which
/// its Camera2D's background clears, and tone-maps both. The scene view
/// draws the layer there too, so a square of the background's colour
/// matches it.
#[test]
fn a_2d_only_project_with_post_effects_tone_maps_its_2d_layer() {
    crate::initialize_editor_registry();
    let Some((square, background)) = square_and_background(&["acacia-rendering2d", "acacia-post"])
    else {
        return;
    };
    assert!(
        square
            .iter()
            .zip(background)
            .all(|(a, b)| a.abs_diff(b) <= 2),
        "the square {square:?} should be tone-mapped as the background {background:?} is"
    );
}

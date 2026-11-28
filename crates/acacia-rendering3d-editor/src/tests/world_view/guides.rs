#[test]
fn guide_3d_helpers_are_owned_by_the_package_guides() {
    let guides_src = include_str!("../../world_view/guides.rs");

    for token in ["fn draw_camera3d_frustum", "fn draw_light_guides"] {
        assert!(
            guides_src.contains(token),
            "3D World View guides module must own `{token}`"
        );
    }
}

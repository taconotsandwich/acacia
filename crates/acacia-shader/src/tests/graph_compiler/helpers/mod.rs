use super::*;

#[test]
fn known_helpers_resolve() {
    assert!(builtin_helper("perlin_noise").is_some());
    assert!(builtin_helper("sg_rotate_uv").is_some());
    assert!(builtin_helper("sg_checker").is_some());
    assert!(builtin_helper("nope").is_none());
}

#[test]
fn every_helper_declares_the_function_it_is_named_for() {
    for id in [
        "perlin_noise",
        "sg_rotate_uv",
        "sg_checker",
        "simplex_noise",
        "value_noise",
        "voronoi_noise",
        "sg_sd_circle",
        "sg_sd_rect",
        "sg_sd_rounded_rect",
        "sg_sd_polygon",
        "sg_polar",
        "sg_spherize",
        "sg_flipbook",
        "sg_hsv_to_rgb",
        "sg_rgb_to_hsv",
        "sg_linear_to_srgb",
        "sg_srgb_to_linear",
    ] {
        let body = builtin_helper(id).unwrap_or_else(|| panic!("{id} has no body"));
        assert!(body.contains(&format!("fn {id}(")), "{id} does not declare itself");
    }
}

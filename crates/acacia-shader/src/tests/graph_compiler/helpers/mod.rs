use super::*;

#[test]
fn known_helpers_resolve() {
    assert!(builtin_helper("perlin_noise").is_some());
    assert!(builtin_helper("sg_rotate_uv").is_some());
    assert!(builtin_helper("sg_checker").is_some());
    assert!(builtin_helper("nope").is_none());
}

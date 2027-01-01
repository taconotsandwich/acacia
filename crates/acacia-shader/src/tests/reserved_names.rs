use super::{GLSL_RESERVED, reserved_by};

#[test]
fn the_glsl_names_are_in_the_order_the_search_needs() {
    assert!(GLSL_RESERVED.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn a_name_is_reserved_by_the_language_that_keeps_it() {
    for name in ["fn", "struct", "NULL"] {
        assert_eq!(reserved_by(name), Some("WGSL"), "{name}");
    }
    for name in ["sampler2D", "isampler3D", "usubpassInput", "gl_Position"] {
        assert_eq!(reserved_by(name), Some("GLSL"), "{name}");
    }
    for name in ["tint", "Active", "gloss"] {
        assert_eq!(reserved_by(name), None, "{name}");
    }
}

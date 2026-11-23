mod custom;
mod geometry;
mod math;
mod normals;
mod port_defaults;
mod screen_position;
mod support;
mod textures;
mod uv_procedural;
mod vector_channel;

use super::*;

#[test]
fn identifier_sanitization_matches_layout_rules() {
    let mut used = HashSet::new();
    assert_eq!(unique_wgsl_name("2-D Tint", &mut used), "_2_D_Tint");
    assert_eq!(unique_wgsl_name("2 D Tint", &mut used), "_2_D_Tint_1");
}
mod sampling;

use super::*;
use crate::material::PBR_TEXTURE_BASE_COLOR;

#[test]
fn uniforms_carry_texture_flags() {
    let material = StylizedMaterial::default();
    let uniforms = material.to_uniforms_with_texture_flags(PBR_TEXTURE_BASE_COLOR);
    assert_eq!(uniforms.texture_flags, PBR_TEXTURE_BASE_COLOR);
    assert_eq!(uniforms.double_sided, 1);
}

#[test]
#[cfg(feature = "shader-authoring")]
fn shader_preprocesses_successfully() {
    let source = StylizedMaterial::shader_source();
    assert!(source.contains("fs_main"));
    assert!(source.contains("srgb_to_linear"));
}

#[test]
#[cfg(feature = "shader-authoring")]
fn black_matcap_texels_preserve_the_stylized_base_color() {
    let source = StylizedMaterial::shader_source();
    assert!(source.contains("color = color + matcap * matcap_weight;"));
}

#[test]
#[cfg(feature = "shader-authoring")]
fn rim_and_outline_masks_default_to_full_effect() {
    let source = StylizedMaterial::shader_source();
    assert!(source.contains("var rim_mask = 1.0;"));
    assert!(source.contains("var outline_mask = 1.0;"));
    assert!(source.contains("material.rim_color.a * rim_mask"));
    assert!(source.contains("material.outline_color.a * outline_mask"));
}

use acacia_core::Color;

use super::*;

#[test]
fn default_is_white_opaque() {
    let mat = UnlitMaterial::default();
    assert_eq!(mat.base_color, Color::WHITE);
    assert!(mat.albedo_texture.is_none());
    assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
    assert_eq!(mat.tiling, [1.0, 1.0]);
    assert_eq!(mat.offset, [0.0, 0.0]);
}

#[test]
fn uniforms_layout_size() {
    assert_eq!(std::mem::size_of::<UnlitMaterialUniforms>(), 48);
    assert_eq!(std::mem::align_of::<UnlitMaterialUniforms>(), 4);
}

#[test]
fn uniforms_from_default() {
    let mat = UnlitMaterial::default();
    let u = mat.to_uniforms();
    assert_eq!(u.base_color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(u.tiling, [1.0, 1.0]);
    assert_eq!(u.offset, [0.0, 0.0]);
    assert_eq!(u.alpha_cutoff, 0.0);
    assert_eq!(u.has_texture, 0);
}

#[test]
fn uniforms_with_cutoff() {
    let mat = UnlitMaterial {
        alpha_mode: AlphaMode::Cutoff(0.5),
        ..Default::default()
    };
    let u = mat.to_uniforms();
    assert_eq!(u.alpha_cutoff, 0.5);
}

#[test]
fn uniforms_from_color_helper() {
    let u = UnlitMaterial::uniforms_from_color([1.0, 0.0, 0.0, 1.0]);
    assert_eq!(u.base_color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(u.has_texture, 0);
    assert_eq!(u.tiling, [1.0, 1.0]);
}

#[test]
#[cfg(feature = "shader-authoring")]
fn shader_preprocesses_successfully() {
    let source = UnlitMaterial::shader_source();
    assert!(source.contains("MaterialUniforms"));
    assert!(source.contains("fn vs_main"));
    assert!(source.contains("fn fs_main"));
    assert!(source.contains("albedo_texture"));
}

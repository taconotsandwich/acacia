use acacia_core::Color;

use super::*;

#[test]
fn default_is_white_lit() {
    let mat = LitMaterial::default();
    assert_eq!(mat.base_color, Color::WHITE);
    assert!(mat.albedo_texture.is_none());
    assert_eq!(mat.shininess, 32.0);
    assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
    assert_eq!(mat.tiling, [1.0, 1.0]);
    assert_eq!(mat.offset, [0.0, 0.0]);
}

#[test]
fn uniforms_layout_size() {
    assert_eq!(std::mem::size_of::<LitMaterialUniforms>(), 48);
    assert_eq!(std::mem::align_of::<LitMaterialUniforms>(), 4);
}

#[test]
fn uniforms_from_default() {
    let mat = LitMaterial::default();
    let u = mat.to_uniforms();
    assert_eq!(u.base_color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(u.shininess, 32.0);
    assert_eq!(u.alpha_cutoff, 0.0);
    assert_eq!(u.has_texture, 0);
    assert_eq!(u.tiling, [1.0, 1.0]);
    assert_eq!(u.offset, [0.0, 0.0]);
}

#[test]
fn uniforms_with_cutoff() {
    let mat = LitMaterial {
        alpha_mode: AlphaMode::Cutoff(0.5),
        ..Default::default()
    };
    let u = mat.to_uniforms();
    assert_eq!(u.alpha_cutoff, 0.5);
}

#[test]
fn uniforms_from_params_helper() {
    let u = LitMaterial::uniforms_from_params([1.0, 0.0, 0.0, 1.0], 64.0, 0.0);
    assert_eq!(u.base_color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(u.shininess, 64.0);
    assert_eq!(u.has_texture, 0);
}

#[test]
#[cfg(feature = "shader-authoring")]
fn shader_preprocesses_successfully() {
    let source = LitMaterial::shader_source();
    assert!(source.contains("LitMaterialUniforms"));
    assert!(source.contains("fn vs_main"));
    assert!(source.contains("fn fs_main"));
    assert!(source.contains("blinn_phong_directional"));
    assert!(source.contains("light_buffer"));
}

#[test]
#[cfg(feature = "shader-authoring")]
fn every_lit_variant_reads_the_light_clusters() {
    for defines in crate::shader_registry::LIT_FORWARD.define_sets {
        let defines: BTreeSet<String> = defines.iter().map(|d| d.to_string()).collect();
        let source = LitMaterial::shader_source_with_defines(&defines);
        assert!(source.contains("light_cluster_indices"));
        assert!(source.contains("fn light_list("));
        assert!(!source.contains("FORWARD_PLUS"));
    }
}

#[test]
#[cfg(feature = "shader-authoring")]
fn bindless_shader_variant_preprocesses_with_group3_bindings() {
    let mut defines = BTreeSet::new();
    defines.insert("GPU_DRIVEN_INSTANCING".to_string());
    defines.insert("BINDLESS".to_string());
    let source = LitMaterial::shader_source_with_defines(&defines);
    // Group-3 bindless array + sampler + params storage are declared.
    assert!(source.contains("@group(3) @binding(0) var bindless_textures"));
    assert!(source.contains("@group(3) @binding(1) var bindless_sampler"));
    assert!(source.contains("@group(3) @binding(2) var<storage, read> material_params"));
    // The BINDLESS fragment reads per-instance shininess from its params slot.
    assert!(source.contains("p.shininess"));
    // The GPU-driven vertex path carries the per-instance material index.
    assert!(source.contains("material_index"));
}

/// Every lit shader variant registered by the pipeline (baseline,
/// LOD_CROSSFADE, and the slice-5 GPU_DRIVEN_INSTANCING + BINDLESS) must parse and validate as WGSL. This
/// guards the bindless variant's group-3 bindings + the shared
/// (shininess-parameterised) Blinn-Phong helpers against a malformed module
/// before any GPU pipeline build.
#[test]
#[cfg(feature = "shader-authoring")]
fn lit_shader_variants_are_valid_wgsl() {
    acacia_shader::validate_variant_set(&crate::shader_registry::LIT_FORWARD).unwrap_or_else(|e| panic!("{e}"));
}

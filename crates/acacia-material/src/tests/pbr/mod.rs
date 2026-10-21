use super::*;

#[test]
#[cfg(feature = "shader-authoring")]
fn all_lobes_fit_ten_texture_slots() {
    let source = PbrMaterial::gbuffer_shader_source();
    let textures = source
        .lines()
        .filter(|line| line.contains("@group(3)") && line.contains("texture_2d<f32>"))
        .count();
    assert!(
        textures <= 10,
        "all-lobe material binds {textures} textures"
    );
}

#[test]
fn default_is_white_pbr() {
    let mat = PbrMaterial::default();
    assert_eq!(mat.base_color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(mat.metallic, 0.0);
    assert_eq!(mat.roughness, 0.5);
    assert!(mat.albedo_texture.is_none());
    assert!(mat.normal_texture.is_none());
    assert!(mat.metallic_roughness_texture.is_none());
    assert_eq!(mat.emissive_color, [0.0, 0.0, 0.0]);
    assert!(mat.emissive_texture.is_none());
    assert_eq!(mat.normal_scale, 1.0);
    assert_eq!(mat.occlusion_strength, 1.0);
    assert_eq!(mat.emissive_strength, 1.0);
    assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
    assert_eq!(mat.tiling, [1.0, 1.0]);
    assert_eq!(mat.offset, [0.0, 0.0]);
}

#[test]
fn uniforms_layout_size() {
    assert_eq!(std::mem::size_of::<PbrMaterialUniforms>(), 176);
    assert_eq!(std::mem::align_of::<PbrMaterialUniforms>(), 4);
}

#[test]
fn uniforms_from_default() {
    let mat = PbrMaterial::default();
    let u = mat.to_uniforms();
    assert_eq!(u.base_color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(u.metallic, 0.0);
    assert_eq!(u.roughness, 0.5);
    assert_eq!(u.alpha_cutoff, 0.0);
    assert_eq!(u.emissive_color, [0.0, 0.0, 0.0]);
    assert_eq!(u.normal_scale, 1.0);
    assert_eq!(u.occlusion_strength, 1.0);
    assert_eq!(u.emissive_strength, 1.0);
    assert_eq!(u.tiling, [1.0, 1.0]);
    assert_eq!(u.offset, [0.0, 0.0]);
    assert_eq!(u.texture_flags, [0, 0, 0, 0]);
}

#[test]
fn uniforms_carry_texture_flags() {
    let flags = crate::material::PBR_TEXTURE_BASE_COLOR
        | crate::material::PBR_TEXTURE_NORMAL
        | crate::material::PBR_TEXTURE_METALLIC_ROUGHNESS
        | crate::material::PBR_TEXTURE_EMISSIVE;
    let mat = PbrMaterial::default();
    let u = mat.to_uniforms_with_texture_flags(flags);
    assert_eq!(u.texture_flags, [flags, 0, 0, 0]);
}

#[test]
fn uniforms_with_emissive() {
    let mat = PbrMaterial {
        emissive_color: [1.0, 0.5, 0.0],
        ..PbrMaterial::default()
    };
    let u = mat.to_uniforms();
    assert_eq!(u.emissive_color, [1.0, 0.5, 0.0]);
}

#[test]
fn uniforms_alpha_cutoff_from_cutoff_mode() {
    let mat = PbrMaterial {
        alpha_mode: AlphaMode::Cutoff(0.5),
        ..PbrMaterial::default()
    };
    let u = mat.to_uniforms();
    assert_eq!(u.alpha_cutoff, 0.5);
}

#[test]
fn uniforms_from_params_helper() {
    let u = PbrMaterial::uniforms_from_params([1.0, 0.0, 0.0, 1.0], 1.0, 0.2, 0.0);
    assert_eq!(u.base_color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(u.metallic, 1.0);
    assert_eq!(u.roughness, 0.2);
    assert_eq!(u.alpha_cutoff, 0.0);
}

#[test]
#[cfg(feature = "shader-authoring")]
fn gbuffer_shader_preprocesses_successfully() {
    let source = PbrMaterial::gbuffer_shader_source();
    assert!(source.contains("PbrMaterialUniforms"));
    assert!(source.contains("fn vs_main"));
    assert!(source.contains("fn fs_main"));
    assert!(source.contains("fn fs_forward_main"));
    assert!(source.contains("GBufferOutput"));
    assert!(source.contains("mr_texture"));
    assert!(source.contains("albedo_texture"));
}

#[test]
#[cfg(feature = "shader-authoring")]
fn lighting_shader_preprocesses_successfully() {
    let source = PbrMaterial::lighting_shader_source();
    assert!(source.contains("fn vs_main"));
    assert!(source.contains("fn fs_main"));
    assert!(source.contains("gbuffer_albedo"));
    assert!(source.contains("gbuffer_emissive"));
    assert!(source.contains("distribution_ggx"));
    assert!(source.contains("light_buffer"));
}

/// `HAS_IBL`-enabled lighting shader must expose the IBL bindings
/// at group 3 that `DeferredLightingPipelineRes` reserves.
#[test]
#[cfg(feature = "shader-authoring")]
fn lighting_shader_ibl_variant_contains_bindings() {
    let mut defines = BTreeSet::new();
    defines.insert("HAS_IBL".to_string());
    let source = PbrMaterial::lighting_shader_source_with_defines(&defines);
    assert!(source.contains("ibl_prefilter"));
    assert!(source.contains("ibl_brdf_lut"));
    assert!(source.contains("IblParams"));
    assert!(source.contains("@group(3)"));
    assert!(source.contains("fresnel_schlick"));
}

#[test]
fn lighting_depth_test_keeps_to_drawn_surfaces() {
    let state = deferred::lighting_depth_stencil(acacia_gpu::api::TextureFormat::Depth32Float);
    assert_eq!(
        state.depth_compare,
        Some(acacia_gpu::api::CompareFunction::Greater)
    );
    assert_eq!(state.depth_write_enabled, Some(false));
}

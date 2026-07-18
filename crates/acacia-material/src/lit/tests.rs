use super::*;

#[test]
fn default_is_white_lit() {
    let mat = LitMaterial::default();
    assert_eq!(mat.base_color, [1.0, 1.0, 1.0, 1.0]);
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
fn shader_preprocesses_successfully() {
    let source = LitMaterial::shader_source();
    assert!(source.contains("LitMaterialUniforms"));
    assert!(source.contains("fn vs_main"));
    assert!(source.contains("fn fs_main"));
    assert!(source.contains("blinn_phong_directional"));
    assert!(source.contains("light_buffer"));
}

#[test]
fn forward_plus_shader_variant_preprocesses_successfully() {
    let mut defines = BTreeSet::new();
    defines.insert("FORWARD_PLUS".to_string());
    let source = LitMaterial::shader_source_with_defines(&defines);
    assert!(source.contains("ForwardPlusCluster"));
    assert!(source.contains("forward_plus_light_indices"));
    assert!(source.contains("forward_plus_cluster_index"));
}

#[test]
fn bindless_shader_variant_preprocesses_with_group6_bindings() {
    let mut defines = BTreeSet::new();
    defines.insert("GPU_DRIVEN_INSTANCING".to_string());
    defines.insert("BINDLESS".to_string());
    let source = LitMaterial::shader_source_with_defines(&defines);
    // Group-6 bindless array + sampler + params storage are declared.
    assert!(source.contains("@group(6) @binding(0) var bindless_textures"));
    assert!(source.contains("@group(6) @binding(1) var bindless_sampler"));
    assert!(source.contains("@group(6) @binding(2) var<storage, read> material_params"));
    // The BINDLESS fragment reads per-instance shininess from its params slot.
    assert!(source.contains("p.shininess"));
    // The GPU-driven vertex path carries the per-instance material index.
    assert!(source.contains("material_index"));
}

/// The lit shader variants used by the pipeline (baseline, FORWARD_PLUS,
/// LOD_CROSSFADE, and the slice-5 GPU_DRIVEN_INSTANCING + BINDLESS) must each
/// parse and validate as WGSL. This guards the bindless variant's group-6
/// bindings + the shared (shininess-parameterised) Blinn-Phong helpers
/// against a malformed module before any GPU pipeline build.
#[test]
fn lit_shader_variants_are_valid_wgsl() {
    use wgpu::naga;
    let variant = |defines: &[&str]| -> (String, String) {
        let set: BTreeSet<String> = defines.iter().map(|s| s.to_string()).collect();
        (
            defines.join("+"),
            LitMaterial::shader_source_with_defines(&set),
        )
    };
    let variants = [
        variant(&[]),
        variant(&["FORWARD_PLUS"]),
        variant(&["LOD_CROSSFADE"]),
        variant(&["GPU_DRIVEN_INSTANCING", "BINDLESS"]),
    ];
    for (label, src) in &variants {
        let module = naga::front::wgsl::parse_str(src)
            .unwrap_or_else(|e| panic!("lit variant [{label}] failed to parse: {e:?}\n{src}"));
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .unwrap_or_else(|e| panic!("lit variant [{label}] failed to validate: {e:?}"));
    }
}

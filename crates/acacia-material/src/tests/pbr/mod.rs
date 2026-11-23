use super::*;

#[test]
#[cfg(feature = "shader-authoring")]
fn all_lobes_fit_ten_texture_slots() {
    let source = PbrMaterial::gbuffer_shader_source();
    let textures = source
        .lines()
        .filter(|line| line.contains("@group(3)") && line.contains("texture_2d<f32>"))
        .count();
    assert!(textures <= 10, "all-lobe material binds {textures} textures");
}

#[test]
fn default_is_white_pbr() {
    let mat = PbrMaterial::default();
    assert_eq!(mat.base_color, acacia_core::Color::WHITE);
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
    assert_eq!(std::mem::size_of::<PbrMaterialUniforms>(), 208);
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

/// Every lighting variant binds image-based lighting in the lighting
/// group, at the bindings `LightingLayouts` reserves after the shadows.
#[test]
#[cfg(feature = "shader-authoring")]
fn lighting_shader_binds_ibl_in_the_lighting_group() {
    let source = PbrMaterial::lighting_shader_source_with_defines(&BTreeSet::new());
    assert!(source.contains("ibl_prefilter"));
    assert!(source.contains("lighting_lookup"));
    assert!(source.contains("IblParams"));
    assert!(source.contains("@group(1) @binding(10)"));
    assert!(!source.contains("@group(3)"));
    assert!(source.contains("fresnel_schlick"));
}

#[test]
fn lighting_depth_test_keeps_to_drawn_surfaces() {
    let state = deferred::lighting_depth_stencil(acacia_rhi::TextureFormat::Depth32Float);
    assert_eq!(state.depth_compare, Some(acacia_core::CompareFunction::Greater));
    assert_eq!(state.depth_write_enabled, Some(false));
}

#[test]
fn render_flags_invalidate_the_uniform_signature() {
    use crate::material::{MATERIAL_FLAG_CLEARCOAT, PbrTextureBindings, ResolvedTextureBinding};
    let binding = ResolvedTextureBinding {
        texture: GpuTextureId::from_parts(1, 1).unwrap(),
        sampler: GpuSamplerId::from_parts(1, 1).unwrap(),
        ready: false,
    };
    let textures = MaterialTextureBindings::Pbr(PbrTextureBindings {
        base: binding,
        normal: binding,
        metallic_roughness: binding,
        emissive: binding,
        clearcoat: binding,
        clearcoat_normal: binding,
        sheen_color: binding,
        specular: binding,
        transmission: binding,
        anisotropy: binding,
    });
    let mut mat = PbrMaterial::default();
    let original = mat.gpu_signature_for_textures(&textures, None);
    mat.lobe_flags = MATERIAL_FLAG_CLEARCOAT;
    assert_ne!(mat.gpu_signature_for_textures(&textures, None), original);
    mat.lobe_flags = 0;
    mat.double_sided = true;
    assert_ne!(mat.gpu_signature_for_textures(&textures, None), original);
    mat.double_sided = false;
    mat.shading_model = crate::ShadingModel::Hair;
    assert_ne!(mat.gpu_signature_for_textures(&textures, None), original);
    mat.shading_model = crate::ShadingModel::Standard;
    mat.iris_depth = 0.3;
    assert_ne!(mat.gpu_signature_for_textures(&textures, None), original);

    let original = mat.gpu_signature_for_textures(&textures, None);
    mat.subsurface_mask = 0.5;
    assert_ne!(mat.gpu_signature_for_textures(&textures, None), original);
    mat.subsurface_mask = 1.0;
    mat.subsurface_thickness = 0.25;
    assert_ne!(mat.gpu_signature_for_textures(&textures, None), original);
    mat.subsurface_thickness = 1.0;
    let profile = acacia_loader::Handle::<crate::DiffusionProfile>::new(acacia_core::AssetId::new());
    mat.diffusion_profile = Some(profile.clone());
    let mut profiles = crate::DiffusionProfileTable::new();
    assert_eq!(mat.gpu_signature_for_textures(&textures, Some(&profiles)), original);
    profiles.insert(profile.id(), crate::DiffusionProfile::default());
    assert_ne!(mat.gpu_signature_for_textures(&textures, Some(&profiles)), original);
    profiles.remove(profile.id());
    assert_eq!(mat.gpu_signature_for_textures(&textures, Some(&profiles)), original);
}

#[test]
fn grouped_parameters_keep_defaults_and_follow_the_renderer_path() {
    use crate::{Anisotropy, Clearcoat, ShadingPath, Sheen, Specular, Transmission};
    let mut mat = PbrMaterial::default();
    assert_eq!(mat.shading_path(), ShadingPath::Deferred);
    assert_eq!(mat.specular().factor, Specular::default().factor);
    assert_eq!(mat.specular().ior, 1.5);
    assert_eq!(mat.transmission().attenuation_color, [1.0; 3]);
    mat.set_clearcoat(Clearcoat {
        factor: 0.8,
        roughness: 0.2,
        ..Default::default()
    });
    assert_eq!(mat.clearcoat().factor, 0.8);
    assert_eq!(mat.clearcoat_roughness, 0.2);
    assert_eq!(mat.shading_path(), ShadingPath::Deferred);
    mat.set_sheen(Sheen {
        color: [0.2, 0.4, 0.6],
        roughness: 0.7,
        ..Default::default()
    });
    assert_eq!(mat.shading_path(), ShadingPath::ForwardOpaque);
    mat.set_specular(Specular {
        factor: 0.9,
        ior: 1.4,
        ..Default::default()
    });
    mat.set_anisotropy(Anisotropy {
        strength: -0.5,
        rotation: 0.3,
        ..Default::default()
    });
    mat.set_transmission(Transmission {
        factor: 0.6,
        thickness: 0.8,
        attenuation_distance: 2.0,
        ..Default::default()
    });
    assert_eq!(mat.lobe_flags, crate::material::MATERIAL_LOBE_FLAGS);
    assert_eq!(mat.shading_path(), ShadingPath::ForwardTransmissive);
    assert_eq!(mat.anisotropy().strength, -0.5);
    assert_eq!(mat.transmission().thickness, 0.8);
    mat.set_clearcoat(Clearcoat::default());
    mat.set_sheen(Sheen::default());
    mat.set_specular(Specular::default());
    mat.set_anisotropy(Anisotropy::default());
    mat.set_transmission(Transmission::default());
    assert_eq!(mat.lobe_flags, 0);
    assert_eq!(mat.shading_path(), ShadingPath::Deferred);
    mat.alpha_mode = AlphaMode::Blend;
    assert_eq!(mat.shading_path(), ShadingPath::Transparent);
}

#[test]
fn the_g_buffer_holds_one_slab_lobe_and_more_go_forward() {
    use crate::ShadingPath;
    use crate::material::{
        MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN, MATERIAL_FLAG_SPECULAR,
    };
    let path = |lobe_flags| {
        PbrMaterial {
            lobe_flags,
            ..Default::default()
        }
        .shading_path()
    };
    let slab = [MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN, MATERIAL_FLAG_ANISOTROPY];
    for lobe in slab {
        assert_eq!(path(lobe), ShadingPath::Deferred, "lobe {lobe:#x}");
        let tinted = lobe | MATERIAL_FLAG_SPECULAR;
        assert_eq!(path(tinted), ShadingPath::ForwardOpaque, "{tinted:#x}");
        for other in slab.into_iter().filter(|other| *other != lobe) {
            let both = lobe | other;
            assert_eq!(path(both), ShadingPath::ForwardOpaque, "{both:#x}");
        }
    }
    assert_eq!(path(MATERIAL_FLAG_SPECULAR), ShadingPath::ForwardOpaque);
}

#[test]
fn an_index_of_refraction_alone_keeps_the_deferred_path() {
    use crate::{ShadingPath, Specular};
    let mut mat = PbrMaterial::default();
    mat.set_specular(Specular {
        ior: 2.4,
        ..Default::default()
    });
    assert_eq!(mat.specular().ior, 2.4);
    assert_eq!(mat.lobe_flags, 0);
    assert_eq!(mat.shading_path(), ShadingPath::Deferred);
}

#[test]
fn secondary_only_packed_masks_keep_the_imported_lobe_activity() {
    use crate::material::{MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_TRANSMISSION};
    let texture = Some(Handle::new(acacia_core::AssetId::new()));
    let mut mat = PbrMaterial {
        clearcoat_texture: texture.clone(),
        transmission_texture: texture,
        ..Default::default()
    };
    let mut coat = mat.clearcoat();
    coat.roughness = 0.7;
    mat.set_clearcoat(coat);
    let mut volume = mat.transmission();
    volume.thickness = 0.8;
    mat.set_transmission(volume);
    assert_eq!(mat.lobe_flags, 0);
    let mut coat = mat.clearcoat();
    coat.factor = 0.5;
    mat.set_clearcoat(coat);
    let mut volume = mat.transmission();
    volume.factor = 0.4;
    mat.set_transmission(volume);
    assert_eq!(mat.lobe_flags, MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_TRANSMISSION);
}

#[test]
fn a_hair_surface_draws_deferred_with_its_strands_and_no_lobes() {
    use crate::material::{MATERIAL_FLAG_DOUBLE_SIDED, MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION};
    use crate::{Hair, ShadingModel, ShadingPath};
    let lobe_flags = MATERIAL_FLAG_SPECULAR | MATERIAL_FLAG_TRANSMISSION;
    let standard = PbrMaterial {
        lobe_flags,
        double_sided: true,
        ..Default::default()
    };
    assert_eq!(standard.shading_path(), ShadingPath::ForwardTransmissive);
    assert_eq!(standard.to_uniforms().shading_model, 0);
    let mut hair = PbrMaterial {
        shading_model: ShadingModel::Hair,
        ..standard
    };
    hair.set_hair(Hair {
        specular: 0.25,
        shift: -0.05,
        scatter: 0.75,
    });
    assert_eq!(hair.shading_path(), ShadingPath::Deferred);
    let u = hair.to_uniforms();
    assert_eq!(u.texture_flags[1], MATERIAL_FLAG_DOUBLE_SIDED);
    assert_eq!(u.shading_model, ShadingModel::Hair as u32);
    assert_eq!([u.hair_specular, u.hair_shift, u.hair_scatter], [0.25, -0.05, 0.75]);
}

#[test]
fn an_eye_surface_draws_deferred_with_its_cornea_and_no_lobes() {
    use crate::material::{MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION};
    use crate::{Eye, ShadingModel, ShadingPath};
    let mut eye = PbrMaterial {
        lobe_flags: MATERIAL_FLAG_SPECULAR | MATERIAL_FLAG_TRANSMISSION,
        shading_model: ShadingModel::Eye,
        ..Default::default()
    };
    let defaults = eye.eye();
    assert_eq!([defaults.cornea_ior, defaults.iris_depth], [1.376, 0.0]);
    eye.set_eye(Eye {
        cornea_ior: 1.4,
        iris_depth: 0.3,
    });
    assert_eq!(eye.shading_path(), ShadingPath::Deferred);
    let u = eye.to_uniforms();
    assert_eq!(u.texture_flags[1], 0);
    assert_eq!(u.shading_model, ShadingModel::Eye as u32);
    assert_eq!([u.cornea_ior, u.iris_depth], [1.4, 0.3]);
}

mod subsurface;

#[test]
fn depth_normal_variant_index_indexes_crossfade_and_double_sided() {
    use super::pipeline::family::selection::depth_normal_variant_index;

    assert_eq!(depth_normal_variant_index(false, false), 0);
    assert_eq!(depth_normal_variant_index(true, false), 1);
    assert_eq!(depth_normal_variant_index(false, true), 2);
    assert_eq!(depth_normal_variant_index(true, true), 3);
}

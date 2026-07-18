use super::*;

#[test]
fn default_unlit_material_is_bindless_compatible() {
    assert!(is_bindless_material_compatible(&UnlitMaterial::default()));
}

#[test]
fn uv_rotation_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        uv_rotation: std::f32::consts::FRAC_PI_2,
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

#[test]
fn authored_sampler_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        base_color_sampler: TextureSampler {
            wrap_v: crate::material::SamplerWrap::Clamp,
            ..Default::default()
        },
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

#[test]
fn double_sided_material_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        double_sided: true,
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

#[test]
fn runtime_texture_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        albedo_runtime_texture: Some(acacia_gpu::Handle::<acacia_gpu::RuntimeTexture>::PLACEHOLDER),
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

use super::*;

#[test]
fn pbr_lighting_is_shadowed_where_the_shadow_maps_fit() {
    // Forward PBR samples ten material textures: with the four shadow maps,
    // the two environment textures, ambient occlusion, LTC table and
    // contact mask that is nineteen.
    assert_eq!(
        LightingVariant::choose(true, 18, 10),
        LightingVariant::Unshadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 19, 10),
        LightingVariant::Shadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 16, 6),
        LightingVariant::Shadowed
    );
}

#[test]
fn pbr_lighting_is_unshadowed_without_shadow_map_support() {
    assert_eq!(
        LightingVariant::choose(false, 128, 0),
        LightingVariant::Unshadowed
    );
}

#[test]
fn each_variant_declares_its_bindings() {
    let bindings = |variant| {
        layout_entries(variant)
            .iter()
            .map(|entry| entry.binding)
            .collect::<Vec<_>>()
    };
    assert_eq!(bindings(LightingVariant::Lights), [0, 1, 2, 3, 15, 20]);
    assert_eq!(
        bindings(LightingVariant::Unshadowed),
        [0, 1, 2, 3, 10, 11, 12, 13, 14, 17, 18, 19, 23, 15, 20, 22]
    );
    assert_eq!(
        bindings(LightingVariant::Shadowed),
        (0..=14)
            .chain([17, 18, 19, 23, 15, 20, 21, 22])
            .collect::<Vec<_>>()
    );
}

#[test]
fn thin_profiles_use_one_uniform_without_an_image_or_storage_binding() {
    use acacia_gpu::api::{BindingType, BufferBindingType, ShaderStages};
    assert_eq!(
        std::mem::size_of::<[crate::GpuDiffusionProfile; crate::DIFFUSION_PROFILE_SLOTS]>(),
        768
    );
    for (variant, uniforms, images, samplers) in [
        (LightingVariant::Lights, 2, 0, 0),
        (LightingVariant::Unshadowed, 4, 5, 3),
        (LightingVariant::Shadowed, 5, 9, 5),
    ] {
        let entries = layout_entries(variant);
        let count = |predicate: fn(&BindingType) -> bool| {
            entries.iter().filter(|e| predicate(&e.ty)).count()
        };
        assert_eq!(
            count(|ty| matches!(
                ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                }
            )),
            uniforms
        );
        assert_eq!(
            count(|ty| matches!(
                ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { .. },
                    ..
                }
            )),
            4
        );
        assert_eq!(
            count(|ty| matches!(ty, BindingType::Texture { .. })),
            images
        );
        assert_eq!(count(|ty| matches!(ty, BindingType::Sampler(_))), samplers);
        let profile = entries.iter().find(|e| e.binding == 23);
        if variant == LightingVariant::Lights {
            assert!(profile.is_none());
        } else {
            let profile = profile.unwrap();
            assert_eq!(profile.visibility, ShaderStages::FRAGMENT);
            assert!(matches!(
                profile.ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    ..
                }
            ));
        }
    }
}

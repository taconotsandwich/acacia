use super::*;

#[test]
fn pbr_lighting_is_shadowed_where_the_shadow_maps_fit() {
    // Forward PBR samples ten material textures: with the four shadow maps,
    // the environment cube, shared BRDF/LTC lookup, ambient occlusion and
    // contact mask and cloud transmission that is nineteen.
    assert_eq!(
        LightingVariant::choose(true, 18, 10, false),
        LightingVariant::Unshadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 19, 10, false),
        LightingVariant::Shadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 16, 6, false),
        LightingVariant::Shadowed
    );
}

#[test]
fn pbr_lighting_is_unshadowed_without_shadow_map_support() {
    assert_eq!(
        LightingVariant::choose(false, 128, 0, false),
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
        [
            0, 1, 2, 3, 10, 11, 12, 13, 14, 16, 17, 18, 19, 23, 15, 20, 22, 25
        ]
    );
    assert_eq!(
        bindings(LightingVariant::Shadowed),
        (0..=14)
            .chain([16, 17, 18, 19, 23, 15, 20, 21, 22, 25])
            .collect::<Vec<_>>()
    );
}

#[test]
fn fragment_layout_image_counts_match_the_variant_budget() {
    for (variant, expected) in [
        (LightingVariant::Lights, 0),
        (LightingVariant::Unshadowed, 5),
        (LightingVariant::Shadowed, 9),
        (LightingVariant::UnshadowedReflections, 6),
        (LightingVariant::ShadowedReflections, 10),
    ] {
        let entries = layout_entries(variant);
        assert!(
            entries
                .iter()
                .all(|entry| entry.visibility == acacia_gpu::api::ShaderStages::FRAGMENT)
        );
        let images = entries
            .iter()
            .filter(|entry| matches!(entry.ty, acacia_gpu::api::BindingType::Texture { .. }))
            .count();
        assert_eq!(images, expected, "{variant:?}");
        use acacia_gpu::api::{BindingType, BufferBindingType};
        let storage = entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.ty,
                    BindingType::Buffer {
                        ty: BufferBindingType::Storage { .. },
                        ..
                    }
                )
            })
            .count();
        let uniform = entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.ty,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            storage,
            if variant == LightingVariant::Lights {
                3
            } else {
                4
            }
        );
        assert_eq!(
            uniform,
            if variant == LightingVariant::Lights {
                3
            } else if variant.shadowed() {
                8
            } else {
                7
            }
        );
        assert!(entries.iter().any(|entry| entry.binding == 1
            && matches!(
                entry.ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                }
            )));
        println!(
            "LI33 actual LightingLayouts {variant:?}: fragment images={images}, storage={storage}, uniform={uniform}"
        );
    }
}

#[test]
fn thin_profiles_use_one_uniform_without_an_image_or_storage_binding() {
    use acacia_gpu::api::{BindingType, BufferBindingType, ShaderStages};
    assert_eq!(
        std::mem::size_of::<[crate::GpuDiffusionProfile; crate::DIFFUSION_PROFILE_SLOTS]>(),
        768
    );
    for (variant, uniforms, images, samplers) in [
        (LightingVariant::Lights, 3, 0, 0),
        (LightingVariant::Unshadowed, 7, 5, 2),
        (LightingVariant::Shadowed, 8, 9, 4),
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
            if variant == LightingVariant::Lights {
                3
            } else {
                4
            }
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

#[test]
fn screen_reflections_preserve_existing_shadows_and_probe_fallback() {
    for (limit, others, eligible, expected) in [
        (16, 10, true, LightingVariant::UnshadowedReflections),
        (19, 10, true, LightingVariant::Shadowed),
        (20, 10, true, LightingVariant::ShadowedReflections),
        (15, 6, true, LightingVariant::Shadowed),
        (16, 6, true, LightingVariant::ShadowedReflections),
        (16, 11, false, LightingVariant::Unshadowed),
    ] {
        assert_eq!(
            LightingVariant::choose(true, limit, others, eligible),
            expected
        );
    }
}

#[test]
fn lighting_variants_count_the_canonical_lookup_once() {
    use acacia_gpu::api::{BindingType, SamplerBindingType, ShaderStages};
    for (variant, images, samplers) in [
        (LightingVariant::Lights, 0, 0),
        (LightingVariant::Unshadowed, 5, 2),
        (LightingVariant::Shadowed, 9, 4),
    ] {
        let entries = layout_entries(variant);
        assert_eq!(
            entries
                .iter()
                .filter(|entry| matches!(entry.ty, BindingType::Texture { .. }))
                .count(),
            images
        );
        assert_eq!(
            entries
                .iter()
                .filter(|entry| matches!(entry.ty, BindingType::Sampler(_)))
                .count(),
            samplers
        );
        assert!(
            entries
                .iter()
                .all(|entry| entry.visibility == ShaderStages::FRAGMENT)
        );
        if variant == LightingVariant::Lights {
            assert!(
                entries
                    .iter()
                    .all(|entry| entry.binding != 13 && entry.binding != 14)
            );
        }
        if variant.lit_by_environment() {
            assert!(matches!(
                entries.iter().find(|entry| entry.binding == 13).unwrap().ty,
                BindingType::Texture {
                    sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D3,
                    multisampled: false
                }
            ));
            assert!(matches!(
                entries.iter().find(|entry| entry.binding == 14).unwrap().ty,
                BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Uniform,
                    ..
                }
            ));

            let lookup = entries.iter().find(|entry| entry.binding == 18).unwrap();
            assert!(matches!(
                lookup.ty,
                BindingType::Texture {
                    sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2Array,
                    multisampled: false,
                }
            ));
            assert_eq!(
                entries.iter().find(|entry| entry.binding == 19).unwrap().ty,
                BindingType::Sampler(SamplerBindingType::Filtering)
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 7, false),
                LightingVariant::Shadowed
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 8, false),
                LightingVariant::Unshadowed
            );
        }
    }
}

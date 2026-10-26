use super::*;

#[test]
fn pbr_lighting_is_shadowed_where_the_shadow_maps_fit() {
    // Forward PBR samples ten material textures: with the four shadow maps,
    // the environment cube, shared BRDF/LTC lookup, ambient occlusion and
    // contact mask that is eighteen.
    assert_eq!(
        LightingVariant::choose(true, 17, 10),
        LightingVariant::Unshadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 18, 10),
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
        [0, 1, 2, 3, 10, 11, 12, 16, 17, 18, 19, 15, 20, 22]
    );
    assert_eq!(
        bindings(LightingVariant::Shadowed),
        (0..=12)
            .chain([16, 17, 18, 19, 15, 20, 21, 22])
            .collect::<Vec<_>>()
    );
}

#[test]
fn lighting_variants_count_the_canonical_lookup_once() {
    use acacia_gpu::api::{BindingType, SamplerBindingType, ShaderStages};
    for (variant, images, samplers) in [
        (LightingVariant::Lights, 0, 0),
        (LightingVariant::Unshadowed, 4, 2),
        (LightingVariant::Shadowed, 8, 4),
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
        assert!(entries
            .iter()
            .all(|entry| entry.visibility == ShaderStages::FRAGMENT));
        assert!(entries
            .iter()
            .all(|entry| entry.binding != 13 && entry.binding != 14));
        if variant.lit_by_environment() {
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
                LightingVariant::choose(true, 16, 8),
                LightingVariant::Shadowed
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 9),
                LightingVariant::Unshadowed
            );
        }
    }
}

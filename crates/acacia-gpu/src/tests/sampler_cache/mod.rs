use super::*;
use crate::test_helpers::try_init_gpu;
use acacia_core::FilterMode;

#[test]
fn sampler_dedup() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut cache = SamplerCache::new();
    let desc = SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..SamplerDescriptor::default().with_label("linear")
    };
    let h1 = cache.get_or_create(&gpu, &desc);
    let h2 = cache.get_or_create(&gpu, &desc);
    assert_eq!(h1, h2);
}

#[test]
fn different_desc_different_handle() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut cache = SamplerCache::new();
    let linear = SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..SamplerDescriptor::default().with_label("linear")
    };
    let nearest = SamplerDescriptor {
        mag_filter: FilterMode::Nearest,
        min_filter: FilterMode::Nearest,
        ..SamplerDescriptor::default().with_label("nearest")
    };
    let h1 = cache.get_or_create(&gpu, &linear);
    let h2 = cache.get_or_create(&gpu, &nearest);
    assert_ne!(h1, h2);
}

#[test]
fn a_label_alone_does_not_change_the_key() {
    let named = SamplerDescriptor::default().with_label("named");
    assert_eq!(SamplerKey::of(&named), SamplerKey::of(&SamplerDescriptor::default()));
}

#[test]
fn every_field_that_changes_a_sampler_changes_the_key() {
    use acacia_core::CompareFunction;
    use acacia_rhi::{AddressMode, SamplerBorderColor};

    let base = SamplerDescriptor::default();
    let variants = [
        SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            ..base.clone()
        },
        SamplerDescriptor {
            address_mode_v: AddressMode::Repeat,
            ..base.clone()
        },
        SamplerDescriptor {
            address_mode_w: AddressMode::Repeat,
            ..base.clone()
        },
        SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            ..base.clone()
        },
        SamplerDescriptor {
            min_filter: FilterMode::Linear,
            ..base.clone()
        },
        SamplerDescriptor {
            mipmap_filter: FilterMode::Linear,
            ..base.clone()
        },
        SamplerDescriptor {
            lod_min_clamp: base.lod_min_clamp + 1.0,
            ..base.clone()
        },
        SamplerDescriptor {
            lod_max_clamp: base.lod_max_clamp - 1.0,
            ..base.clone()
        },
        SamplerDescriptor {
            compare: Some(CompareFunction::Less),
            ..base.clone()
        },
        SamplerDescriptor {
            border_color: Some(SamplerBorderColor::OpaqueWhite),
            ..base.clone()
        },
        SamplerDescriptor {
            max_anisotropy: base.max_anisotropy + 1,
            ..base.clone()
        },
    ];
    let base_key = SamplerKey::of(&base);
    for (index, variant) in variants.iter().enumerate() {
        assert_ne!(SamplerKey::of(variant), base_key, "variant {index} kept the base key");
    }
}

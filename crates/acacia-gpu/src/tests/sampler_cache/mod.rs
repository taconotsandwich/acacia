use super::*;
use crate::test_helpers::try_init_gpu;
use acacia_core::FilterMode;

#[test]
fn sampler_dedup() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut cache = SamplerCache::new();
    let desc = SamplerDescriptor {
        label: Some("linear"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..Default::default()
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
        label: Some("linear"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..Default::default()
    };
    let nearest = SamplerDescriptor {
        label: Some("nearest"),
        mag_filter: FilterMode::Nearest,
        min_filter: FilterMode::Nearest,
        ..Default::default()
    };
    let h1 = cache.get_or_create(&gpu, &linear);
    let h2 = cache.get_or_create(&gpu, &nearest);
    assert_ne!(h1, h2);
}

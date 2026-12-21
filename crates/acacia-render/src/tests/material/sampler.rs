use acacia_core::{FilterMode, TextureWrapMode};

use super::*;

#[test]
fn omitted_sampler_filters_default_to_linear() {
    let sampler: TextureSampler = toml::from_str("").expect("empty table deserializes with defaults");
    assert_eq!(sampler.wrap_u, TextureWrapMode::Repeat);
    assert_eq!(sampler.wrap_v, TextureWrapMode::Repeat);
    assert_eq!(sampler.mag, FilterMode::Linear);
    assert_eq!(sampler.min, FilterMode::Linear);
    assert_eq!(sampler.mip, FilterMode::Linear);

    let desc = crate::engine::texture_sampler_descriptor(&sampler);
    assert_eq!(desc.mag_filter, FilterMode::Linear);
    assert_eq!(desc.min_filter, FilterMode::Linear);
    assert_eq!(desc.mipmap_filter, FilterMode::Linear);
}

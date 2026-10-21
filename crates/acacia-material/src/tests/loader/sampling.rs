use super::*;

#[test]
fn unlit_sampler_defaults_when_absent() {
    // V1 defines an omitted sampler as repeat wrapping with linear filtering.
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(mat.base_color_sampler, TextureSampler::default());
    assert_eq!(mat.base_color_sampler.wrap_u, SamplerWrap::Repeat);
    assert_eq!(mat.base_color_sampler.wrap_v, SamplerWrap::Repeat);
    assert_eq!(mat.base_color_sampler.mag, SamplerFilter::Linear);
    assert_eq!(mat.base_color_sampler.min, SamplerFilter::Linear);
    assert_eq!(mat.base_color_sampler.mip, SamplerFilter::Linear);
}

#[test]
fn unlit_sampler_parsed_from_inline_table() {
    let toml = br#"
base_color_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "linear", min = "linear", mip = "nearest" }
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.base_color_sampler.wrap_u, SamplerWrap::Repeat);
    assert_eq!(mat.base_color_sampler.wrap_v, SamplerWrap::Clamp);
    assert_eq!(mat.base_color_sampler.mag, SamplerFilter::Linear);
    assert_eq!(mat.base_color_sampler.min, SamplerFilter::Linear);
    assert_eq!(mat.base_color_sampler.mip, SamplerFilter::Nearest);
}

#[test]
fn pbr_samplers_default_when_absent() {
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(
        mat.samplers,
        [TextureSampler::default(); crate::material::PBR_TEXTURE_SLOT_COUNT]
    );
}

#[test]
fn pbr_shared_samplers_select_first_bound_map_in_each_group() {
    let toml = br#"
transmission_texture = "550e8400-e29b-41d4-a716-446655440040"
anisotropy_texture = "550e8400-e29b-41d4-a716-446655440042"
transmission_sampler = { wrap_u = "clamp", wrap_v = "mirror", mag = "nearest", min = "linear", mip = "nearest" }
anisotropy_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "linear", min = "linear", mip = "linear" }
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    let selected = mat.samplers[8];
    assert_eq!(selected.wrap_u, SamplerWrap::Clamp);
    assert_eq!(selected.wrap_v, SamplerWrap::Mirror);
    assert_eq!(selected.mag, SamplerFilter::Nearest);
    assert_eq!(selected.min, SamplerFilter::Linear);
    assert_eq!(selected.mip, SamplerFilter::Nearest);
    for slot in [2, 4, 8, 9] {
        assert_eq!(mat.samplers[slot], selected);
    }
}

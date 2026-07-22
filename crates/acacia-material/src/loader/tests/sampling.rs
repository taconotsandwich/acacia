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
fn pbr_samplers_parsed_per_slot() {
    let toml = br#"
base_color_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "linear", min = "linear", mip = "nearest" }
normal_sampler = { wrap_u = "mirror", wrap_v = "mirror", mag = "nearest", min = "nearest", mip = "linear" }
clearcoat_sampler = { wrap_u = "clamp", wrap_v = "mirror", mag = "nearest", min = "linear", mip = "nearest" }
clearcoat_roughness_sampler = { wrap_u = "mirror", wrap_v = "repeat", mag = "linear", min = "nearest", mip = "linear" }
clearcoat_normal_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "nearest", min = "nearest", mip = "nearest" }
sheen_color_sampler = { wrap_u = "clamp", wrap_v = "clamp", mag = "linear", min = "linear", mip = "nearest" }
sheen_roughness_sampler = { wrap_u = "mirror", wrap_v = "repeat", mag = "nearest", min = "linear", mip = "linear" }
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.samplers[0].wrap_v, SamplerWrap::Clamp);
    assert_eq!(mat.samplers[0].mip, SamplerFilter::Nearest);
    assert_eq!(mat.samplers[1].wrap_u, SamplerWrap::Mirror);
    assert_eq!(mat.samplers[1].mag, SamplerFilter::Nearest);
    assert_eq!(mat.samplers[1].mip, SamplerFilter::Linear);
    // Slots without an explicit sampler key keep the default.
    assert_eq!(mat.samplers[2], TextureSampler::default());
    assert_eq!(mat.samplers[5], TextureSampler::default());
    assert_eq!(mat.samplers[6].wrap_u, SamplerWrap::Clamp);
    assert_eq!(mat.samplers[6].wrap_v, SamplerWrap::Mirror);
    assert_eq!(mat.samplers[6].mag, SamplerFilter::Nearest);
    assert_eq!(mat.samplers[7].wrap_u, SamplerWrap::Mirror);
    assert_eq!(mat.samplers[7].min, SamplerFilter::Nearest);
    assert_eq!(mat.samplers[8].wrap_v, SamplerWrap::Clamp);
    assert_eq!(mat.samplers[8].mip, SamplerFilter::Nearest);
    assert_eq!(mat.samplers[9].wrap_u, SamplerWrap::Clamp);
    assert_eq!(mat.samplers[9].wrap_v, SamplerWrap::Clamp);
    assert_eq!(mat.samplers[10].wrap_u, SamplerWrap::Mirror);
    assert_eq!(mat.samplers[10].mag, SamplerFilter::Nearest);
}

#[test]
fn pbr_shared_extension_sampler_uses_first_bound_slot() {
    let toml = br#"
transmission_texture = "550e8400-e29b-41d4-a716-446655440040"
thickness_texture = "550e8400-e29b-41d4-a716-446655440041"
anisotropy_texture = "550e8400-e29b-41d4-a716-446655440042"
specular_sampler = { wrap_u = "repeat", wrap_v = "repeat", mag = "linear", min = "linear", mip = "linear" }
transmission_sampler = { wrap_u = "clamp", wrap_v = "mirror", mag = "nearest", min = "linear", mip = "nearest" }
thickness_sampler = { wrap_u = "mirror", wrap_v = "mirror", mag = "linear", min = "nearest", mip = "linear" }
anisotropy_sampler = { wrap_u = "repeat", wrap_v = "clamp", mag = "linear", min = "linear", mip = "linear" }
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();

    let selected = mat.samplers[12];
    assert_eq!(selected.wrap_u, SamplerWrap::Clamp);
    assert_eq!(selected.wrap_v, SamplerWrap::Mirror);
    assert_eq!(selected.mag, SamplerFilter::Nearest);
    assert_eq!(selected.min, SamplerFilter::Linear);
    assert_eq!(selected.mip, SamplerFilter::Nearest);
    assert_eq!(mat.samplers[11], selected);
    assert_eq!(mat.samplers[13], selected);
    assert_eq!(mat.samplers[14], selected);
}

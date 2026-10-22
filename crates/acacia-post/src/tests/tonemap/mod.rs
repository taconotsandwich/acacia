use super::*;
use encase::ShaderSize;

#[test]
fn tonemap_feature_requires_hdr_produces_ldr() {
    let feature = TonemapFeature::new();
    assert!(feature
        .requires()
        .contains(&PipelineSlot::Color("hdr".into())));
    assert!(feature
        .produces()
        .contains(&PipelineSlot::Color("ldr".into())));
}

#[test]
fn tonemap_params_gpu_layout() {
    assert_eq!(TonemapParamsGpu::SHADER_SIZE.get(), 16);
}

#[test]
fn tonemap_params_carry_only_the_contrast() {
    let params = tonemap_params(0.75);

    assert_eq!(params.contrast, 0.75);
    assert_eq!(&params.encode()[4..], &[0; 12]);
}

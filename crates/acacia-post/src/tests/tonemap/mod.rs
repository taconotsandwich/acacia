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
fn tonemap_params_use_current_camera_output_exposure() {
    let mut world = World::new();
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: acacia_render::camera::CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: acacia_render::camera::EnvironmentEffects::ALL,
        exposure_multiplier: 0.25,
        capture: false,
    });

    let params = tonemap_params(&world, 2.0, 0.75);

    assert_eq!(params.exposure, 0.5);
    assert_eq!(params.contrast, 0.75);
}

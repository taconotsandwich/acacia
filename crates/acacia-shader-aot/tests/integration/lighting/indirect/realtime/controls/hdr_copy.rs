use super::*;
use acacia_gpu::api;
use acacia_light3d::{
    EnvironmentLighting, IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT,
};

fn fill_rgba32(gpu: &GpuDevice, texture: &api::Texture, color: Vec3) {
    assert_eq!(texture.format(), TextureFormat::Rgba32Float);
    for mip in 0..PREFILTER_MIP_COUNT {
        let edge = PREFILTER_BASE_SIZE >> mip;
        let data = color
            .extend(1.0)
            .to_array()
            .repeat((edge * edge * 6) as usize);
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture,
                mip_level: mip,
                origin: api::Origin3d::default(),
                aspect: api::TextureAspect::All,
            },
            bytemuck::cast_slice(&data),
            api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(edge * 16),
                rows_per_image: Some(edge),
            },
            api::Extent3d {
                width: edge,
                height: edge,
                depth_or_array_layers: 6,
            },
        )
        .unwrap();
    }
}

fn rgba32_sky(gpu: &GpuDevice, color: Vec3) -> EnvironmentLighting {
    let mut environment = sky(gpu, Vec3::ZERO);
    let texture = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("reflection copy unfilterable HDR source"),
            size: api::Extent3d {
                width: PREFILTER_BASE_SIZE,
                height: PREFILTER_BASE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: PREFILTER_MIP_COUNT,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: TextureFormat::Rgba32Float,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    fill_rgba32(gpu, &texture, color);
    environment.cube = IblPrefilteredEnv {
        view: texture.create_view(&api::TextureViewDescriptor {
            dimension: Some(api::TextureViewDimension::Cube),
            ..Default::default()
        }),
        texture,
        sampler: environment.cube.sampler.clone(),
    };
    environment
}

fn paint_roughness(scene: &mut LitScene, roughness: f32) {
    scene.paint(PbrMaterial {
        metallic: 1.0,
        roughness,
        ..Default::default()
    });
}

fn check_rgba32_sky_copy(gpu: &GpuDevice) {
    let Some(caps) = gpu.texture_format_capabilities(TextureFormat::Rgba32Float) else {
        eprintln!("shared-copy Rgba32 control: source format unavailable");
        return;
    };
    if !caps
        .allowed_usages
        .contains(TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST)
    {
        eprintln!("shared-copy Rgba32 control: source texture/copy usages unavailable");
        return;
    }
    eprintln!(
        "shared-copy Rgba32 control: source filterable={}",
        caps.features.contains(TextureFormatFeatures::FILTERABLE)
    );
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = runtime_scene(gpu, &shaders, config);
        let baked = packed_probes(&mut scene, vec![solid(Vec3::X * 16.0)], false);
        let local = center(&mut scene);
        assert!(
            local.x > 2.0 && local.y < 0.01 && local.z < 0.01,
            "{config}: local probe proves live atlas consumer: {local:?}"
        );
        scene
            .world_mut()
            .get_component_mut::<GlobalTransform3D>(baked[0].entity)
            .unwrap()
            .position = Vec3::X * 100.0;
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "{config}: outside local influence selects black sky layer zero"
        );
        scene.world_mut().insert_resource(sky(gpu, Vec3::Z * 16.0));
        let mut expected = Vec::new();
        for roughness in [0.05, 0.5, 1.0] {
            paint_roughness(&mut scene, roughness);
            let blue = center(&mut scene);
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .unwrap();
            assert!(
                blue.z > 0.1 && blue.x < 0.01 && blue.y < 0.01,
                "{config}/{roughness}: same live atlas selects 16-bit sky0 positive: {blue:?}"
            );
            expected.push(blue.z);
        }
        scene
            .world_mut()
            .insert_resource(rgba32_sky(gpu, Vec3::Y * 16.0));
        for (roughness, expected) in [0.05, 0.5, 1.0].into_iter().zip(&expected) {
            paint_roughness(&mut scene, roughness);
            let green = center(&mut scene);
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .unwrap();
            assert!(
                green.is_finite()
                    && green.x < 0.01
                    && green.z < 0.01
                    && (green.y - expected).abs() < 0.03 + expected * 0.03,
                "{config}/{roughness}: shared Rgba32-to-fixed16 sky0 copy: {green:?}, expected green {expected}"
            );
        }
        let texture = scene
            .world_mut()
            .resource::<EnvironmentLighting>()
            .cube
            .texture
            .clone();
        fill_rgba32(gpu, &texture, Vec3::X * 16.0);
        paint_roughness(&mut scene, 0.05);
        let red = center(&mut scene);
        scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap();
        assert!(
            red.x > 0.1 && red.y < 0.01 && red.z < 0.01,
            "{config}: same Rgba32 cube in-place update reaches atlas sky0: {red:?}"
        );
    }
}

#[test]
fn reflection_copy_converts_rgba32_sky_into_atlas_layer_zero() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        crate::render3d_bindings::render3d::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_rgba32_sky_copy(&gpu);
    }
}

use acacia_gpu::{api, BufferUsages, GpuDevice};
use acacia_light3d::{
    EnvironmentLighting, IblBrdfLut, IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT,
};
use acacia_material::PbrMaterial;
use glam::Vec3;

use crate::lighting::direct::scene::{configs, shader_library, LitScene};

fn black_specular_environment(gpu: &GpuDevice) -> IblPrefilteredEnv {
    let texture = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("sky irradiance fixture black specular"),
            size: api::Extent3d {
                width: PREFILTER_BASE_SIZE,
                height: PREFILTER_BASE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: PREFILTER_MIP_COUNT,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba16Float,
            usage: api::TextureUsages::STORAGE_BINDING
                | api::TextureUsages::TEXTURE_BINDING
                | api::TextureUsages::COPY_SRC
                | api::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    for mip in 0..PREFILTER_MIP_COUNT {
        let edge = PREFILTER_BASE_SIZE >> mip;
        let pixel = [0.0, 0.0, 0.0, 1.0].map(|value| half::f16::from_f32(value).to_bits());
        let data = pixel.repeat((edge * edge * 6) as usize);
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: mip,
                origin: api::Origin3d { x: 0, y: 0, z: 0 },
                aspect: api::TextureAspect::All,
            },
            bytemuck::cast_slice(&data),
            api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(edge * 8),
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
    let view = texture.create_view(&api::TextureViewDescriptor {
        dimension: Some(api::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        mip_level_count: Some(PREFILTER_MIP_COUNT),
        ..Default::default()
    });
    let sampler = gpu
        .create_sampler(&api::SamplerDescriptor {
            address_mode_u: api::AddressMode::ClampToEdge,
            address_mode_v: api::AddressMode::ClampToEdge,
            address_mode_w: api::AddressMode::ClampToEdge,
            mag_filter: api::FilterMode::Linear,
            min_filter: api::FilterMode::Linear,
            mipmap_filter: api::MipmapFilterMode::Linear,
            ..Default::default()
        })
        .unwrap();
    IblPrefilteredEnv {
        texture,
        view,
        sampler,
    }
}

fn check_sky(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial::default());
        let dark = scene.render();
        assert!(
            dark.pixel(dark.width / 2, dark.height / 2).max_element() < 0.0001,
            "{config}: an unlit scene must have no ambient light"
        );
        scene
            .world_mut()
            .insert_resource(IblBrdfLut::new(gpu, &shaders).unwrap());
        let mut coefficients = [[0.0f32; 4]; 9];
        coefficients[0] = [2.0, 3.0, 4.0, 0.0];
        coefficients[3] = [0.5, -0.5, 1.0, 0.0];
        coefficients[6] = [0.25, 0.5, -0.5, 0.0];
        let environment = EnvironmentLighting {
            cube: black_specular_environment(gpu),
            sh: gpu
                .create_buffer_init(&api::BufferInitDescriptor {
                    label: Some("sky irradiance fixture"),
                    contents: bytemuck::cast_slice(&coefficients),
                    usage: BufferUsages::UNIFORM,
                })
                .unwrap(),
            version: 1,
        };
        scene.world_mut().insert_resource(environment);
        let frame = scene.render();
        // At the wall's +Z normal: c0 + c3 + 2*c6, already irradiance/pi.
        // The almost normal-incidence dielectric Fresnel is 0.04.
        let expected = Vec3::new(3.0, 3.5, 4.0) * 0.96 * frame.pre_exposure;
        let got = frame.pixel(frame.width / 2, frame.height / 2);
        assert!(
            (got - expected).abs().max_element() < 0.012,
            "{config}: folded sky SH got {got:?}, expected {expected:?}"
        );
        scene.world_mut().remove_resource::<EnvironmentLighting>();
        let removed = scene.render();
        assert!(
            removed
                .pixel(removed.width / 2, removed.height / 2)
                .max_element()
                < 0.0001,
            "{config}: removing the sky must remove its irradiance"
        );
    }
}

#[test]
fn sky_sh_lights_both_paths_and_absence_is_dark() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_sky(&gpu);
    }
    if let Some(gpu) = crate::render3d_bindings::render3d::portable_gpu() {
        check_sky(&gpu);
    }
}

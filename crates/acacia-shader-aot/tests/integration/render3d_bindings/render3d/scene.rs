use super::*;
use geometry::{Target, SIZE};

pub fn sampled_texture(gpu: &GpuDevice, rgba: [u8; 4]) -> api::Texture {
    let texture = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("scene_binding_input"),
            size: api::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba8Unorm,
            usage: api::TextureUsages::TEXTURE_BINDING | api::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Default::default(),
            aspect: api::TextureAspect::All,
        },
        &rgba.repeat((SIZE * SIZE) as usize),
        api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        api::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    texture
}

pub fn forward_plus_and_transmission_use_the_scene_group(fixture: &mut Fixture) {
    let gpu = &fixture.gpu;
    let (_, model) = acacia_material::draw::create_model_bind_group(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        fixture.init.model_bg_layout,
        &glam::Mat4::IDENTITY,
        fixture.init.instance_gpu_buffer.buffer,
    );
    let target = Target::new(gpu);
    let groups = [
        fixture
            .groups
            .get_group(fixture.init.camera_ub.bind_group)
            .unwrap(),
        fixture
            .groups
            .get_group(fixture.init.light_buffer.bind_group)
            .unwrap(),
        fixture.groups.get_group(model).unwrap(),
        fixture
            .groups
            .get_group(fixture.init.default_lit_material_bg)
            .unwrap(),
    ];
    gpu.submit(fixture.encode(
        &target,
        &fixture.init.lit_pipeline.opaque_pipeline,
        groups,
        0..1,
    ))
    .unwrap();
    let baseline = target.center(gpu);
    assert!(baseline[0] > 0);
    let storage = |label, words: &[u32]| {
        gpu.create_buffer_init(&api::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(words),
            usage: api::BufferUsages::STORAGE,
        })
        .unwrap()
    };
    let params = storage(
        "forward_plus_params",
        &[
            SIZE,
            1,
            1,
            1,
            1,
            0,
            SIZE,
            SIZE,
            0.1f32.to_bits(),
            100.0f32.to_bits(),
            0,
            0,
        ],
    );
    let clusters = storage("forward_plus_clusters", &[0, 0, 0, 0]);
    let indices = storage("forward_plus_indices", &[0]);
    let scene = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            label: Some("forward_plus_scene"),
            layout: &fixture.init.lit_pipeline.forward_plus_bg_layout,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: fixture
                        .buffers
                        .get(fixture.init.light_buffer.buffer)
                        .unwrap()
                        .as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: params.as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 2,
                    resource: clusters.as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 3,
                    resource: indices.as_entire_binding(),
                },
            ],
        })
        .unwrap();
    gpu.submit(fixture.encode(
        &target,
        &fixture.init.lit_pipeline.forward_plus_opaque_pipeline,
        [groups[0], &scene, groups[2], groups[3]],
        0..1,
    ))
    .unwrap();
    assert_eq!(
        target.center(gpu),
        baseline,
        "an empty cluster keeps the same ambient lighting"
    );

    let pyramid =
        acacia_material::SceneColorTarget::new(gpu, &fixture.shaders, SIZE, SIZE).unwrap();
    let glass = acacia_material::PbrMaterial {
        transmission: 1.0,
        lobe_flags: acacia_material::material::MATERIAL_FLAG_TRANSMISSION,
        ..Default::default()
    };
    let (_, material) = glass.create_bind_group(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        &fixture.textures,
        &fixture.samplers,
        fixture.init.pbr_material_bg_layout,
        fixture.init.white_fallback_texture,
        fixture.init.material_sampler,
    );
    let scene = pyramid
        .fragment_bind_group(
            gpu,
            &fixture.init.pbr_pipeline.scene_color_bg_layout,
            fixture
                .buffers
                .get(fixture.init.light_buffer.buffer)
                .unwrap(),
        )
        .unwrap();
    for color in [[255, 0, 0, 255], [0, 0, 255, 255]] {
        let source = sampled_texture(gpu, color);
        let source_view = source.create_view(&Default::default());
        let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("transmission_pyramid"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&api::ComputePassDescriptor::default());
            pyramid.record_build(gpu, &mut pass, &source_view).unwrap();
        }
        gpu.submit(encoder.finish()).unwrap();
        gpu.submit(
            fixture.encode(
                &target,
                fixture
                    .init
                    .pbr_pipeline
                    .forward_transmissive_pipeline(false, false),
                [
                    fixture
                        .groups
                        .get_group(fixture.init.camera_ub.bind_group)
                        .unwrap(),
                    &scene,
                    fixture.groups.get_group(model).unwrap(),
                    fixture.groups.get_group(material).unwrap(),
                ],
                0..1,
            ),
        )
        .unwrap();
        let pixel = target.center(gpu);
        let dominant = if color[0] > 0 { 0 } else { 2 };
        let other = 2 - dominant;
        assert!(
            pixel[dominant] > 200 && pixel[other] < 10,
            "transmission samples the current scene pyramid: {pixel:?}"
        );
    }
}

pub fn all_lobe_textures_match_scalar_reference(fixture: &mut Fixture) {
    use acacia_material::{material::*, PbrMaterial};
    let gpu = &fixture.gpu;
    let source = PbrMaterial::gbuffer_shader_source();
    assert!(
        source
            .lines()
            .filter(|line| line.contains("@group(3)") && line.contains("texture_2d<f32>"))
            .count()
            <= 10
    );
    assert!(
        source
            .lines()
            .filter(|line| line.contains("@group(3)") && line.contains(": sampler;"))
            .count()
            <= 4
    );
    let pixels = [
        [128, 192, 64, 153],
        [128, 128, 255, 255],
        [128, 128, 64, 255],
        [64, 128, 192, 255],
        [192, 128, 255, 255],
        [128, 128, 255, 255],
        [128, 64, 192, 128],
        [192, 128, 64, 192],
        [128, 192, 255, 255],
        [255, 128, 192, 255],
    ];
    let handles = pixels.map(|pixel| {
        let texture = sampled_texture(gpu, pixel);
        fixture.textures.import_external(
            &texture,
            api::TextureFormat::Rgba8Unorm,
            api::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            1,
        )
    });
    let material = PbrMaterial {
        base_color: [0.8, 0.7, 0.6, 1.0],
        metallic: 0.4,
        roughness: 0.5,
        emissive_color: [0.1, 0.05, 0.02],
        occlusion_strength: 0.0,
        clearcoat: 0.7,
        clearcoat_roughness: 0.4,
        sheen_color: [0.2, 0.4, 0.6],
        sheen_roughness: 0.5,
        specular: 0.8,
        specular_color: [0.9, 0.7, 0.5],
        ior: 1.33,
        transmission: 0.4,
        thickness: 1.5,
        attenuation_color: [0.8, 0.6, 0.4],
        attenuation_distance: 2.0,
        anisotropy_strength: 0.5,
        lobe_flags: MATERIAL_LOBE_FLAGS,
        ..Default::default()
    };
    let mut reference = material.clone();
    let sample = |slot: usize, channel: usize| f32::from(pixels[slot][channel]) / 255.0;
    for channel in 0..4 {
        reference.base_color[channel] *= sample(0, channel);
    }
    reference.roughness *= sample(2, 1);
    reference.metallic *= sample(2, 2);
    for channel in 0..3 {
        reference.emissive_color[channel] *= sample(3, channel);
        reference.sheen_color[channel] *= sample(6, channel);
        reference.specular_color[channel] *= sample(7, channel);
    }
    reference.clearcoat *= sample(4, 0);
    reference.clearcoat_roughness *= sample(4, 1);
    reference.sheen_roughness *= sample(6, 3);
    reference.specular *= sample(7, 3);
    reference.transmission *= sample(8, 0);
    reference.thickness *= sample(8, 1);
    reference.anisotropy_strength *= sample(9, 2);
    reference.anisotropy_rotation = (sample(9, 1) * 2.0 - 1.0).atan2(sample(9, 0) * 2.0 - 1.0);
    let ready =
        (1 << PBR_TEXTURE_SLOT_COUNT) - 1 - PBR_TEXTURE_NORMAL - PBR_TEXTURE_CLEARCOAT_NORMAL;
    let (_, packed_group) = PbrMaterial::create_bind_group_raw_full(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        &fixture.textures,
        &fixture.samplers,
        fixture.init.pbr_material_bg_layout,
        &material.to_uniforms_with_texture_flags(ready),
        handles[0],
        [fixture.init.material_sampler; PBR_TEXTURE_SLOT_COUNT],
        Some(handles[1]),
        Some(handles[3]),
        Some(handles[2]),
        Some(handles[4]),
        Some(handles[5]),
        Some(handles[6]),
        Some(handles[7]),
        Some(handles[8]),
        Some(handles[9]),
    );
    let (_, scalar_group) = PbrMaterial::create_bind_group_raw(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        &fixture.textures,
        &fixture.samplers,
        fixture.init.pbr_material_bg_layout,
        &reference.to_uniforms(),
        fixture.init.white_fallback_texture,
        fixture.init.material_sampler,
    );
    let mut uploads = acacia_gpu::FrameUploadBatch::new();
    fixture.init.light_buffer.upload_lights(
        &mut uploads,
        &fixture.buffers,
        &[acacia_material::GpuLight3D {
            position_range: [0.0; 4],
            direction_type: [-0.4, -0.2, -1.0, 0.0],
            color_intensity: [1.0, 1.0, 1.0, 1.0],
            spot_angles: [0.0; 4],
            shape: [0.0; 4],
            params: [0; 4],
        }
        .without_shadow()],
    );
    uploads.submit(gpu).unwrap();
    let (_, model) = acacia_material::draw::create_model_bind_group(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        fixture.init.model_bg_layout,
        &glam::Mat4::IDENTITY,
        fixture.init.instance_gpu_buffer.buffer,
    );
    let pyramid =
        acacia_material::SceneColorTarget::new(gpu, &fixture.shaders, SIZE, SIZE).unwrap();
    let background = sampled_texture(gpu, [80, 160, 240, 255]);
    let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor::default());
    {
        let view = background.create_view(&Default::default());
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pyramid.record_build(gpu, &mut pass, &view).unwrap();
    }
    gpu.submit(encoder.finish()).unwrap();
    let scene = pyramid
        .fragment_bind_group(
            gpu,
            &fixture.init.pbr_pipeline.scene_color_bg_layout,
            fixture
                .buffers
                .get(fixture.init.light_buffer.buffer)
                .unwrap(),
        )
        .unwrap();
    let target = Target::new(gpu);
    let render = |group| {
        gpu.submit(
            fixture.encode(
                &target,
                fixture
                    .init
                    .pbr_pipeline
                    .forward_transmissive_pipeline(false, false),
                [
                    fixture
                        .groups
                        .get_group(fixture.init.camera_ub.bind_group)
                        .unwrap(),
                    &scene,
                    fixture.groups.get_group(model).unwrap(),
                    fixture.groups.get_group(group).unwrap(),
                ],
                0..1,
            ),
        )
        .unwrap();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            &target.color,
            SIZE,
            SIZE,
        ))
    };
    let packed = render(packed_group);
    let scalar = render(scalar_group);
    assert!(packed.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 0));
    for (packed, scalar) in packed.iter().zip(&scalar) {
        assert!(
            packed.abs_diff(*scalar) <= 2,
            "packed texture capture differs from the scalar reference"
        );
    }
}

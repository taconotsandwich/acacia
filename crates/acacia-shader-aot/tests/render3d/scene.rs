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

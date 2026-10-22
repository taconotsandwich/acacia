use super::*;
use geometry::Target;

pub fn optional_lighting_groups_render(fixture: &Fixture) {
    let gpu = &fixture.gpu;
    let pipeline = &fixture.init.deferred_lighting_pipeline;
    let inputs = [[255; 4], [0, 0, 255, 255], [0, 128, 0, 255], [0, 0, 0, 255]]
        .map(|color| scene::sampled_texture(gpu, color).create_view(&Default::default()));
    let depth = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("deferred_fixture_depth"),
            size: api::Extent3d {
                width: geometry::SIZE,
                height: geometry::SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::R32Float,
            usage: api::TextureUsages::TEXTURE_BINDING | api::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &depth,
            mip_level: 0,
            origin: Default::default(),
            aspect: api::TextureAspect::All,
        },
        bytemuck::cast_slice(&vec![0.5_f32; (geometry::SIZE * geometry::SIZE) as usize]),
        api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(geometry::SIZE * 4),
            rows_per_image: Some(geometry::SIZE),
        },
        api::Extent3d {
            width: geometry::SIZE,
            height: geometry::SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    let depth = depth.create_view(&Default::default());
    let sampler = fixture.samplers.get(fixture.init.material_sampler).unwrap();
    let mut entries: Vec<_> = inputs
        .iter()
        .enumerate()
        .map(|(binding, view)| api::BindGroupEntry {
            binding: binding as u32,
            resource: api::BindingResource::TextureView(view),
        })
        .collect();
    entries.push(api::BindGroupEntry {
        binding: 4,
        resource: api::BindingResource::Sampler(sampler),
    });
    entries.push(api::BindGroupEntry {
        binding: 9,
        resource: api::BindingResource::TextureView(&depth),
    });
    let gbuffer = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            label: Some("deferred_fixture_gbuffer"),
            layout: &pipeline.gbuffer_bg_layout,
            entries: &entries,
        })
        .unwrap();
    let scene = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            label: Some("deferred_fixture_scene"),
            layout: &pipeline.scene_bg_layout,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: fixture
                        .buffers
                        .get(fixture.init.camera_ub.buffer)
                        .unwrap()
                        .as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: fixture
                        .buffers
                        .get(fixture.init.light_buffer.buffer)
                        .unwrap()
                        .as_entire_binding(),
                },
            ],
        })
        .unwrap();
    let cube = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("deferred_fixture_environment"),
            size: api::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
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
            texture: &cube,
            mip_level: 0,
            origin: Default::default(),
            aspect: api::TextureAspect::All,
        },
        &[255; 24],
        api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        api::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
    )
    .unwrap();
    let cube = cube.create_view(&api::TextureViewDescriptor {
        dimension: Some(api::TextureViewDimension::Cube),
        ..Default::default()
    });
    let lut = scene::sampled_texture(gpu, [255, 0, 0, 255]).create_view(&Default::default());
    let params = gpu
        .create_buffer_init(&api::BufferInitDescriptor {
            label: Some("deferred_fixture_ibl_params"),
            contents: bytemuck::cast_slice(&[0.0f32, 1.0, 0.0, 0.0]),
            usage: api::BufferUsages::UNIFORM,
        })
        .unwrap();
    let ibl = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            label: Some("deferred_fixture_ibl"),
            layout: &pipeline.ibl_bg_layout,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: api::BindingResource::TextureView(&cube),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: api::BindingResource::Sampler(sampler),
                },
                api::BindGroupEntry {
                    binding: 2,
                    resource: api::BindingResource::TextureView(&lut),
                },
                api::BindGroupEntry {
                    binding: 3,
                    resource: api::BindingResource::Sampler(sampler),
                },
                api::BindGroupEntry {
                    binding: 4,
                    resource: params.as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 5,
                    resource: api::BindingResource::TextureView(&cube),
                },
                api::BindGroupEntry {
                    binding: 6,
                    resource: api::BindingResource::Sampler(sampler),
                },
            ],
        })
        .unwrap();
    let shadow = pipeline.shadow_bg_layout.as_ref().map(|layout| {
        let depth = |dimension, layers| {
            gpu.create_texture(&api::TextureDescriptor {
                label: Some("deferred_fixture_shadow"),
                size: api::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: api::TextureDimension::D2,
                format: api::TextureFormat::Depth32Float,
                usage: api::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .unwrap()
            .create_view(&api::TextureViewDescriptor {
                dimension: Some(dimension),
                ..Default::default()
            })
        };
        let atlas = depth(api::TextureViewDimension::D2, 1);
        let array = depth(api::TextureViewDimension::D2Array, 1);
        let cubes = depth(api::TextureViewDimension::CubeArray, 6);
        let sampler = gpu
            .create_sampler(&api::SamplerDescriptor {
                compare: Some(api::CompareFunction::LessEqual),
                ..Default::default()
            })
            .unwrap();
        gpu.create_bind_group(&api::BindGroupDescriptor {
            label: Some("deferred_fixture_shadows"),
            layout,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: api::BindingResource::TextureView(&atlas),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: api::BindingResource::Sampler(&sampler),
                },
                api::BindGroupEntry {
                    binding: 2,
                    resource: fixture
                        .buffers
                        .get(fixture.init.shadow_depth_pipeline.shadow_uniform_buffer)
                        .unwrap()
                        .as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 3,
                    resource: api::BindingResource::TextureView(&array),
                },
                api::BindGroupEntry {
                    binding: 4,
                    resource: api::BindingResource::TextureView(&cubes),
                },
                api::BindGroupEntry {
                    binding: 5,
                    resource: api::BindingResource::TextureView(&array),
                },
            ],
        })
        .unwrap()
    });
    for has_ibl in [false, true] {
        for has_shadows in [false, true] {
            let selected = match (has_shadows, has_ibl) {
                (false, false) => Some(&pipeline.pipeline),
                (false, true) => Some(&pipeline.ibl_pipeline),
                (true, false) => pipeline.shadow_pipeline.as_ref(),
                (true, true) => pipeline.shadow_ibl_pipeline.as_ref(),
            };
            let Some(selected) = selected else { continue };
            let target = Target::new(gpu);
            let view = target.color.create_view(&Default::default());
            let attachments = [Some(api::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: api::Operations {
                    load: api::LoadOp::Clear(api::Color::BLACK),
                    store: api::StoreOp::Store,
                },
            })];
            let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
                label: Some("deferred_optional_groups"),
            });
            {
                let mut pass = encoder.begin_render_pass(&api::RenderPassDescriptor {
                    color_attachments: &attachments,
                    // A surface in front of the far plane, where lighting runs.
                    depth_stencil_attachment: Some(api::RenderPassDepthStencilAttachment {
                        view: &target.depth,
                        depth_ops: Some(api::Operations {
                            load: api::LoadOp::Clear(0.5),
                            store: api::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_pipeline(selected);
                pass.set_bind_group(0, &gbuffer, &[]);
                pass.set_bind_group(1, &scene, &[]);
                if has_shadows {
                    pass.set_bind_group(2, shadow.as_ref().unwrap(), &[]);
                } else if has_ibl {
                    pass.set_bind_group(2, &pipeline.empty_bg, &[]);
                }
                if has_ibl {
                    pass.set_bind_group(3, &ibl, &[]);
                }
                pass.draw(0..3, 0..1);
            }
            gpu.submit(encoder.finish()).unwrap();
            let pixel = target.center(gpu);
            assert!(
                pixel[0] > if has_ibl { 100 } else { 0 },
                "deferred scene renders with shadows={has_shadows}, ibl={has_ibl}: {pixel:?}"
            );
        }
    }
}

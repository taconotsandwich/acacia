use super::*;
use acacia_light3d::{BRDF_LUT_SIZE, IblPrefilteredEnv};
use acacia_material::{Environment, ShadowMaps};
use geometry::Target;

mod inputs;

/// Pack the fixture's physical surface through the renderer's canonical codec.
fn gbuffer_inputs(fixture: &Fixture, colors: [[u8; 4]; 4]) -> [api::TextureView; 4] {
    inputs::packed_inputs(fixture, colors)
}

/// A depth buffer over the target holding a surface at NDC depth 0.5, in
/// front of the far plane, where lighting runs.
fn surface_depth(gpu: &GpuDevice) -> api::TextureView {
    let depth = gpu
        .create_texture(
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: geometry::SIZE,
                    height: geometry::SIZE,
                    depth_or_array_layers: 1,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Depth32Float,
                acacia_rhi::TextureUsages::RENDER_ATTACHMENT | acacia_rhi::TextureUsages::TEXTURE_BINDING,
            )
            .with_label("deferred_fixture_depth"),
        )
        .unwrap()
        .create_view(&Default::default());
    let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
        label: Some("deferred_fixture_depth_clear"),
    });
    encoder.begin_render_pass(&api::RenderPassDescriptor {
        depth_stencil_attachment: Some(api::RenderPassDepthStencilAttachment {
            view: &depth,
            depth_ops: Some(acacia_rhi::AttachmentOps {
                load: acacia_rhi::LoadOp::Clear(0.5),
                store: acacia_rhi::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    });
    gpu.submit(encoder.finish()).unwrap();
    depth
}

/// A model target filled with one encoded model and extension slab.
fn model_target(gpu: &GpuDevice, pixel: [u8; 4]) -> api::TextureView {
    let size = acacia_rhi::Extent3d {
        width: geometry::SIZE,
        height: geometry::SIZE,
        depth_or_array_layers: 1,
    };
    let model = gpu
        .create_texture(
            &acacia_rhi::TextureDescriptor::new(
                size,
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba8Uint,
                acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
            )
            .with_label("deferred_fixture_model"),
        )
        .unwrap();
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &model,
            mip_level: 0,
            origin: Default::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &pixel.repeat((geometry::SIZE * geometry::SIZE) as usize),
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(geometry::SIZE * 4),
            rows_per_image: Some(geometry::SIZE),
        },
        size,
    )
    .unwrap();
    model.create_view(&Default::default())
}

fn gbuffer_group(fixture: &Fixture, inputs: &[api::TextureView; 4], depth: &api::TextureView) -> api::BindGroup {
    gbuffer_group_model(fixture, inputs, depth, [0; 4])
}

fn gbuffer_group_model(
    fixture: &Fixture,
    inputs: &[api::TextureView; 4],
    depth: &api::TextureView,
    model_pixel: [u8; 4],
) -> api::BindGroup {
    let sampler = fixture.samplers.get(fixture.init.material_sampler).unwrap();
    let model = model_target(&fixture.gpu, model_pixel);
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
        binding: 5,
        resource: api::BindingResource::TextureView(depth),
    });
    entries.push(api::BindGroupEntry {
        binding: 6,
        resource: api::BindingResource::TextureView(&model),
    });
    entries.push(api::BindGroupEntry {
        binding: 7,
        resource: fixture
            .init
            .deferred_lighting_pipeline
            .placeholder_instances
            .as_entire_binding(),
    });
    fixture
        .gpu
        .create_bind_group(&api::BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("deferred_fixture_gbuffer"),
            layout: &fixture.init.deferred_lighting_pipeline.gbuffer_bg_layout,
            entries: &entries,
        })
        .unwrap()
}

/// The camera group.
fn camera_group(fixture: &Fixture) -> &api::BindGroup {
    fixture.groups.get_group(fixture.init.camera_ub.bind_group).unwrap()
}

/// The centre pixel `pipeline` lights with `groups` bound from group 0.
fn draw(fixture: &Fixture, pipeline: &api::RenderPipeline, groups: &[&api::BindGroup]) -> [u8; 4] {
    let gpu = &fixture.gpu;
    let target = Target::new(gpu);
    let view = target.color.create_view(&Default::default());
    let attachments = [Some(api::RenderPassColorAttachment {
        view: &view,
        depth_slice: None,
        resolve_target: None,
        ops: acacia_rhi::AttachmentOps {
            load: acacia_rhi::LoadOp::Clear(acacia_rhi::Color::BLACK),
            store: acacia_rhi::StoreOp::Store,
        },
    })];
    let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
        label: Some("deferred_fixture_lighting"),
    });
    {
        // Single-sampled, the pass attaches no depth: it samples it.
        let mut pass = encoder.begin_render_pass(&api::RenderPassDescriptor {
            color_attachments: &attachments,
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        for (slot, group) in groups.iter().enumerate() {
            pass.set_bind_group(slot as u32, *group, &[]);
        }
        pass.draw(0..3, 0..1);
    }
    gpu.submit(encoder.finish()).unwrap();
    target.center(gpu)
}

/// The centre pixel the deferred pass lights over the G-buffer `colors`
/// with the lighting `sources`.
pub fn lit_pixel(fixture: &Fixture, colors: [[u8; 4]; 4], sources: &LightingSources<'_>) -> [u8; 4] {
    let inputs = gbuffer_inputs(fixture, colors);
    let depth = surface_depth(&fixture.gpu);
    let pipeline = &fixture.init.deferred_lighting_pipeline;
    draw(
        fixture,
        &pipeline.pipeline,
        &[
            camera_group(fixture),
            &fixture.lighting(pipeline.variant, sources),
            &gbuffer_group(fixture, &inputs, &depth),
        ],
    )
}

/// A white 1x1 cube of `label`.
fn white_cube(gpu: &GpuDevice, label: &'static str) -> (api::Texture, api::TextureView) {
    let cube = gpu
        .create_texture(
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 6,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba8Unorm,
                acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
            )
            .with_label(label),
        )
        .unwrap();
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &cube,
            mip_level: 0,
            origin: Default::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &[255; 24],
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        acacia_rhi::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
    )
    .unwrap();
    let view = cube.create_view(&acacia_rhi::TextureViewDescriptor {
        dimension: Some(acacia_rhi::TextureViewDimension::Cube),
        ..Default::default()
    });
    (cube, view)
}

/// A 1x1 depth texture of `layers` viewed as `dimension`.
fn shadow_map(gpu: &GpuDevice, dimension: acacia_rhi::TextureViewDimension, layers: u32) -> api::TextureView {
    gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: layers,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Depth32Float,
            acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("deferred_fixture_shadow"),
    )
    .unwrap()
    .create_view(&acacia_rhi::TextureViewDescriptor {
        dimension: Some(dimension),
        ..Default::default()
    })
}

/// The deferred pass lights the G-buffer with its shadow maps bound or left
/// to placeholders, and with or without the scene's environment, which
/// adds its white reflection.
pub fn optional_lighting_groups_render(fixture: &Fixture) {
    let gpu = &fixture.gpu;
    let pipeline = &fixture.init.deferred_lighting_pipeline;
    let inputs = gbuffer_inputs(fixture, [[255; 4], [0, 0, 255, 255], [0, 128, 0, 255], [0, 0, 0, 0]]);
    let depth = surface_depth(gpu);
    let gbuffer = gbuffer_group(fixture, &inputs, &depth);

    let sampler = || gpu.create_sampler(&Default::default()).unwrap();
    let (texture, view) = white_cube(gpu, "deferred_fixture_prefiltered");
    let prefiltered = IblPrefilteredEnv {
        texture,
        view,
        sampler: sampler(),
    };
    let mut coefficients = [[0.0f32; 4]; 9];
    coefficients[0] = [1.0; 4];
    let irradiance = gpu
        .create_buffer_init(&api::BufferInitDescriptor {
            label: Some("deferred fixture sky SH"),
            contents: bytemuck::cast_slice(&coefficients),
            usage: acacia_rhi::BufferUsages::UNIFORM,
        })
        .unwrap();
    let lookup = fixture.init.lighting_group.lookup();
    let brdf_size = acacia_rhi::Extent3d {
        width: BRDF_LUT_SIZE,
        height: BRDF_LUT_SIZE,
        depth_or_array_layers: 1,
    };
    let original =
        crate::readback::texture_bytes(gpu, &lookup.texture, 0, acacia_rhi::Origin3d::default(), brdf_size, 8);
    let write_brdf = |bytes: &[u8]| {
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture: &lookup.texture,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            bytes,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(BRDF_LUT_SIZE * 8),
                rows_per_image: Some(BRDF_LUT_SIZE),
            },
            brdf_size,
        )
        .unwrap();
    };
    let red: Vec<u8> = [1.0, 0.0, 0.0, 1.0]
        .into_iter()
        .flat_map(|channel| half::f16::from_f32(channel).to_le_bytes())
        .collect();
    write_brdf(&red.repeat((BRDF_LUT_SIZE * BRDF_LUT_SIZE) as usize));
    let cube_array = prefiltered.texture.create_view(&acacia_rhi::TextureViewDescriptor {
        dimension: Some(acacia_rhi::TextureViewDimension::CubeArray),
        ..Default::default()
    });
    let environment = Environment {
        prefiltered: Some((&cube_array, &prefiltered.sampler)),
        irradiance: Some(&irradiance),
        reflection_probes: None,
    };

    let atlas = shadow_map(gpu, acacia_rhi::TextureViewDimension::D2, 1);
    let array = shadow_map(gpu, acacia_rhi::TextureViewDimension::D2Array, 1);
    let cubes = shadow_map(gpu, acacia_rhi::TextureViewDimension::CubeArray, 6);
    let shadows = ShadowMaps {
        uniforms: Some(
            fixture
                .buffers
                .get(fixture.init.shadow_depth_pipeline.shadow_uniform_buffer)
                .unwrap(),
        ),
        atlas: Some(&atlas),
        cascades: Some(&array),
        point_cubes: Some(&cubes),
        spots: Some(&array),
    };

    let shadowed = matches!(
        pipeline.variant,
        LightingVariant::Shadowed | LightingVariant::ShadowedReflections
    );
    for bound_shadows in [false, true] {
        if bound_shadows && !shadowed {
            continue;
        }
        for environment in [None, Some(environment)] {
            let lighting = fixture.lighting(
                pipeline.variant,
                &LightingSources {
                    shadows: if bound_shadows { shadows } else { ShadowMaps::default() },
                    environment,
                    ..fixture.light_sources()
                },
            );
            let pixel = draw(
                fixture,
                &pipeline.pipeline,
                &[camera_group(fixture), &lighting, &gbuffer],
            );
            let lit = environment.is_some();
            assert!(
                if lit { pixel[0] > 100 } else { pixel[0] == 0 },
                "deferred scene renders with shadows={bound_shadows}, environment={lit}: {pixel:?}"
            );
        }
    }
    write_brdf(&original);
}

mod split;
pub use split::split_diffuse_preserves_specular_and_emission;

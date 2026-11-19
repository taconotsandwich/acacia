use super::*;

fn attachment_texture(gpu: &GpuDevice, samples: u32, depth: bool) -> api::TextureView {
    gpu.create_texture(&api::TextureDescriptor {
        label: Some("split_lighting_attachment"),
        size: api::Extent3d {
            width: geometry::SIZE,
            height: geometry::SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: api::TextureDimension::D2,
        format: if depth {
            api::TextureFormat::Depth32Float
        } else {
            api::TextureFormat::Rgba8Unorm
        },
        usage: api::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
    .unwrap()
    .create_view(&Default::default())
}

fn draw_variant(fixture: &Fixture, gbuffer: &api::BindGroup, split: bool) -> Vec<[u8; 4]> {
    let pipeline = &fixture.init.deferred_lighting_pipeline;
    let samples = pipeline.target.sample_count;
    let lighting = fixture.lighting(pipeline.variant, &fixture.light_sources());
    let targets: Vec<_> = (0..if split { 2 } else { 1 })
        .map(|_| Target::new(&fixture.gpu))
        .collect();
    let resolved: Vec<_> = targets
        .iter()
        .map(|t| t.color.create_view(&Default::default()))
        .collect();
    let multisampled: Vec<_> = resolved
        .iter()
        .map(|_| (samples > 1).then(|| attachment_texture(&fixture.gpu, samples, false)))
        .collect();
    let attachments: Vec<_> = resolved
        .iter()
        .zip(&multisampled)
        .map(|(view, msaa)| {
            Some(api::RenderPassColorAttachment {
                view: msaa.as_ref().unwrap_or(view),
                depth_slice: None,
                resolve_target: msaa.as_ref().map(|_| view),
                ops: api::Operations {
                    load: api::LoadOp::Clear(api::Color::TRANSPARENT),
                    store: api::StoreOp::Store,
                },
            })
        })
        .collect();
    let depth = (samples > 1).then(|| attachment_texture(&fixture.gpu, samples, true));
    let mut encoder = fixture.gpu.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&api::RenderPassDescriptor {
            color_attachments: &attachments,
            depth_stencil_attachment: depth.as_ref().map(|view| {
                api::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(api::Operations {
                        load: api::LoadOp::Clear(0.5),
                        store: api::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }
            }),
            ..Default::default()
        });
        pass.set_pipeline(if split {
            &pipeline.split_pipeline
        } else {
            &pipeline.pipeline
        });
        pass.set_bind_group(0, camera_group(fixture), &[]);
        pass.set_bind_group(1, &lighting, &[]);
        pass.set_bind_group(2, gbuffer, &[]);
        pass.draw(0..3, 0..1);
    }
    fixture.gpu.submit(encoder.finish()).unwrap();
    targets.iter().map(|t| t.center(&fixture.gpu)).collect()
}

pub fn split_diffuse_preserves_specular_and_emission(fixture: &mut Fixture) {
    for samples in [1, 4] {
        fixture.init.deferred_lighting_pipeline =
            acacia_material::DeferredLightingPipelineRes::new(
                &fixture.gpu,
                &fixture.shaders,
                &fixture.groups,
                fixture.init.deferred_lighting_pipeline.layouts,
                &RenderTargetSettings {
                    hdr_format: api::TextureFormat::Rgba8Unorm,
                    sample_count: samples,
                    ..Default::default()
                },
            )
            .unwrap();
        for area in [false, true] {
            let light = acacia_material::GpuLight3D {
                direction_type: if area {
                    [0.0, 0.0, -1.0, 3.0]
                } else {
                    [-0.4, 0.0, -1.0, 0.0]
                },
                color_intensity: [1.0, 0.8, 0.6, 0.5],
                position_range: [0.0, 0.0, 2.0, 10.0],
                spot_angles: [0.0; 4],
                shape: if area { [0.5, 0.0, 0.0, 0.5] } else { [0.0; 4] },
                params: [0; 4],
            }
            .without_shadow();
            let mut uploads = acacia_gpu::FrameUploadBatch::new();
            fixture
                .init
                .light_buffer
                .upload_lights(&mut uploads, &fixture.buffers, &[light]);
            uploads.submit(&fixture.gpu).unwrap();
            // Standard, Hair, Eye sclera/iris, coat, sheen and anisotropy.
            for model in [
                [0; 4],
                [1, 128, 64, 0],
                [2, 128, 128, 0],
                [2, 128, 128, 255],
                [4, 128, 128, 128],
                [8, 64, 32, 16],
                [12, 255, 128, 192],
                [16, 0, 0, 0],
                [18, 128, 128, 0],
                [18, 128, 128, 255],
            ] {
                for metallic in [0, 255] {
                    let colors = [
                        [128, 192, 64, 51],
                        [0, 0, 255, 255],
                        [metallic, 128, 0, 255],
                        [32, 16, 8, 128],
                    ];
                    let inputs = split_inputs(fixture, colors, model[0] >> 4 != 0);
                    let depth = surface_depth(&fixture.gpu);
                    let gbuffer = gbuffer_group_model(fixture, &inputs, &depth, model);
                    let full = draw_variant(fixture, &gbuffer, false)[0];
                    let split = draw_variant(fixture, &gbuffer, true);
                    let (specular, irradiance) = (split[0], split[1]);
                    if metallic == 0 && model[0] == 16 && !area {
                        assert!(
                            irradiance[0] > 16,
                            "diffuse irradiance was not separated: {irradiance:?}"
                        );
                    }
                    if model[0] >> 4 == 0 || metallic == 255 || model[3] == 255 {
                        assert_eq!(
                            specular, full,
                            "ineligible pixels retain ordinary radiance exactly"
                        );
                        assert_eq!(irradiance, [0; 4], "ineligible pixels do not diffuse");
                    }
                    if model[0] == 1 {
                        assert_eq!(
                            irradiance, [0; 4],
                            "Hair stays entirely in the sharp output"
                        );
                    }
                    for channel in 0..3 {
                        let reconstructed = f32::from(specular[channel])
                            + f32::from(irradiance[channel]) * f32::from(colors[0][channel])
                                / 255.0;
                        assert!(
                            (reconstructed.min(255.0) - f32::from(full[channel])).abs() <= 2.0,
                            "samples={samples}, area={area}, model={model:?}, metallic={metallic}: full={full:?}, sharp={specular:?}, diffuse={irradiance:?}"
                        );
                        assert!(
                            specular[channel] >= colors[3][channel],
                            "emission remains sharp"
                        );
                    }
                }
            }
        }
    }
    split_units(fixture);
}

fn expose(fixture: &mut Fixture, pre_exposure: f32) {
    let identity = glam::Mat4::IDENTITY.to_cols_array_2d();
    let mut uploads = acacia_gpu::FrameUploadBatch::new();
    fixture.init.camera_ub.queue_upload(
        &mut uploads,
        &fixture.buffers,
        &acacia_material::CameraUniforms {
            view: identity,
            proj: identity,
            view_proj: identity,
            inv_view_proj: identity,
            camera_position: [0.0, 0.0, 2.0],
            near: 0.1,
            far: 100.0,
            frame_index: 0,
            _pad_before_vec3: [0.0; 2],
            _padding: [0.0; 3],
            pre_exposure,
            unjittered_view_proj: identity,
            prev_view_proj: identity,
            jitter: [0.0; 2],
            prev_jitter: [0.0; 2],
        },
    );
    fixture
        .init
        .camera_ub
        .submit_uploads(&fixture.gpu, &fixture.buffers, &mut uploads)
        .unwrap();
}

fn split_units(fixture: &mut Fixture) {
    let render = |fixture: &Fixture, albedo| {
        let inputs = split_inputs(
            fixture,
            [albedo, [0, 0, 255, 255], [0, 128, 0, 255], [32, 16, 8, 0]],
            true,
        );
        let depth = surface_depth(&fixture.gpu);
        let gbuffer = gbuffer_group_model(fixture, &inputs, &depth, [16, 0, 0, 0]);
        draw_variant(fixture, &gbuffer, true)
    };
    let white = render(fixture, [255, 255, 255, 51]);
    let tinted = render(fixture, [64, 128, 192, 51]);
    assert_eq!(
        white, tinted,
        "irradiance precedes albedo; dielectric specular is untinted"
    );
    expose(fixture, 0.5);
    let half = render(fixture, [255, 255, 255, 51]);
    for channel in 0..3 {
        assert!(
            (f32::from(white[1][channel]) - 2.0 * f32::from(half[1][channel])).abs() <= 1.0,
            "diffuse takes pre-exposure once: full={white:?}, half={half:?}"
        );
        let emission = f32::from([32_u8, 16, 8][channel]);
        let full_reflection = f32::from(white[0][channel]) - emission;
        let half_reflection = f32::from(half[0][channel]) - emission;
        assert!(
            (full_reflection - 2.0 * half_reflection).abs() <= 2.0,
            "specular takes pre-exposure once; pre-exposed emission is preserved"
        );
    }
    expose(fixture, 1.0);
}

fn split_inputs(fixture: &Fixture, colors: [[u8; 4]; 4], profile: bool) -> [api::TextureView; 4] {
    let mut inputs = gbuffer_inputs(fixture, colors);
    if !profile {
        return inputs;
    }
    // The known full-mask/full-thickness endpoint, not an authoring codec.
    let pixel: [u16; 4] = std::array::from_fn(|channel| {
        if channel == 3 {
            0x8bff
        } else {
            half::f16::from_f32(f32::from(colors[3][channel]) / 255.0).to_bits()
        }
    });
    let texture = fixture
        .gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("split_lighting_profile_payload"),
            size: api::Extent3d {
                width: geometry::SIZE,
                height: geometry::SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba16Float,
            usage: api::TextureUsages::TEXTURE_BINDING | api::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    fixture
        .gpu
        .write_texture(
            api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: api::TextureAspect::All,
            },
            bytemuck::cast_slice(&pixel.repeat((geometry::SIZE * geometry::SIZE) as usize)),
            api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(geometry::SIZE * 8),
                rows_per_image: Some(geometry::SIZE),
            },
            texture.size(),
        )
        .unwrap();
    inputs[3] = texture.create_view(&Default::default());
    inputs
}

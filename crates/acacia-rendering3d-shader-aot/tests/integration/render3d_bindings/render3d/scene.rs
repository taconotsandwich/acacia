use super::*;
use acacia_core::AlphaMode;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_material::{PbrPass, PbrVariantKey};
use geometry::{SIZE, Target};

pub fn sampled_texture(gpu: &GpuDevice, rgba: [u8; 4]) -> api::Texture {
    let texture = gpu
        .create_texture(
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba8Unorm,
                acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
            )
            .with_label("scene_binding_input"),
        )
        .unwrap();
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Default::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &rgba.repeat((SIZE * SIZE) as usize),
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        acacia_rhi::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    texture
}

pub fn clustered_lit_and_transmission_use_the_scene_group(fixture: &mut Fixture) {
    let gpu = &fixture.gpu;
    let (_, model) = acacia_render3d::create_instance_records_binding(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        fixture.init.model_bg_layout,
        &[geometry::instance(0.0)],
    )
    .unwrap();
    let target = Target::new(gpu);
    {
        let sky = crate::uniform_sky::uniform_sky(gpu, 0.03);
        let environment = Some(acacia_material::Environment {
            prefiltered: None,
            irradiance: Some(&sky.sh),
            reflection_probes: None,
        });
        let lighting = fixture.lighting(
            LightingVariant::Lights,
            &LightingSources {
                environment,
                ..fixture.light_sources()
            },
        );
        let groups = [
            fixture.groups.get_group(fixture.init.camera_ub.bind_group).unwrap(),
            &lighting,
            fixture.groups.get_group(model).unwrap(),
            fixture.groups.get_group(fixture.init.default_lit_material_bg).unwrap(),
        ];
        let lit_pipeline = fixture
            .init
            .lit_pipeline
            .pipeline_for(AlphaMode::Opaque)
            .expect("opaque lit pipeline must build for scene-group binding pixels");
        gpu.submit(fixture.encode(&target, &lit_pipeline, groups, 0..1))
            .unwrap();
        let baseline = target.center(gpu);
        assert!(baseline[0] > 0);
        let clusters = clusters::Clusters::listing(gpu, &[]);
        let scene = fixture.lighting(
            LightingVariant::Lights,
            &LightingSources {
                environment,
                ..clusters.sources(fixture)
            },
        );
        gpu.submit(fixture.encode(&target, &lit_pipeline, [groups[0], &scene, groups[2], groups[3]], 0..1))
            .unwrap();
        assert_eq!(
            target.center(gpu),
            baseline,
            "an empty cluster keeps the same sky irradiance"
        );
    }

    let pyramid = acacia_material::SceneColorTarget::new(gpu, &fixture.shaders, SIZE, SIZE).unwrap();
    let glass = acacia_material::PbrMaterial::default().with_transmission(acacia_material::Transmission {
        factor: 1.0,
        ..Default::default()
    });
    let (_, material) = acacia_material::engine::pbr_create_bind_group(
        &glass,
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
            &fixture.init.camera_ub,
            &fixture.buffers,
            None,
        )
        .unwrap();
    let lighting = fixture.lighting(
        fixture.init.pbr_pipeline.transmissive_lighting,
        &fixture.light_sources(),
    );
    let transmissive_pipeline = fixture
        .init
        .pbr_pipeline
        .builtin()
        .lookup(PbrVariantKey {
            pass: PbrPass::ForwardTransmissive,
            crossfade: false,
            double_sided: false,
        })
        .expect("transmissive PBR pipeline must build for scene-group binding pixels");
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
        gpu.submit(fixture.encode(
            &target,
            &transmissive_pipeline,
            [
                &scene,
                &lighting,
                fixture.groups.get_group(model).unwrap(),
                fixture.groups.get_group(material).unwrap(),
            ],
            0..1,
        ))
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
    use acacia_material::{PbrMaterial, material::*};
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
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            1,
        )
    });
    let material = PbrMaterial::default()
        .with_base_color(acacia_core::Color::new(0.8, 0.7, 0.6, 1.0))
        .with_metallic(0.4)
        .with_roughness(0.5)
        .with_emissive_color([0.1, 0.05, 0.02])
        .with_occlusion_strength(0.0)
        .with_clearcoat(acacia_material::Clearcoat {
            factor: 0.7,
            roughness: 0.4,
            ..Default::default()
        })
        .with_sheen(acacia_material::Sheen {
            color: [0.2, 0.4, 0.6],
            roughness: 0.5,
            ..Default::default()
        })
        .with_specular(acacia_material::Specular {
            factor: 0.8,
            color: [0.9, 0.7, 0.5],
            ior: 1.33,
            ..Default::default()
        })
        .with_transmission(acacia_material::Transmission {
            factor: 0.4,
            thickness: 1.5,
            attenuation_color: [0.8, 0.6, 0.4],
            attenuation_distance: 2.0,
            ..Default::default()
        })
        .with_anisotropy(acacia_material::Anisotropy {
            strength: 0.5,
            ..Default::default()
        })
        .with_lobe_flags(MATERIAL_LOBE_FLAGS);
    let mut reference = material.clone();
    let sample = |slot: usize, channel: usize| f32::from(pixels[slot][channel]) / 255.0;
    let texel = glam::Vec4::from_array([0, 1, 2, 3].map(|channel| sample(0, channel)));
    let base_light = reference.base_color().to_linear().to_glam() * texel;
    reference.set_base_color(acacia_core::Color::from_linear(base_light.to_script()));
    reference.set_roughness(reference.roughness() * sample(2, 1));
    reference.set_metallic(reference.metallic() * sample(2, 2));
    let mut emissive_color = reference.emissive_color();
    let mut sheen = reference.sheen();
    let mut specular = reference.specular();
    for channel in [0, 1, 2] {
        emissive_color[channel] *= sample(3, channel);
        sheen.color[channel] *= sample(6, channel);
        specular.color[channel] *= sample(7, channel);
    }
    reference.set_emissive_color(emissive_color);
    let mut clearcoat = reference.clearcoat();
    clearcoat.factor *= sample(4, 0);
    clearcoat.roughness *= sample(4, 1);
    reference.set_clearcoat(clearcoat);
    sheen.roughness *= sample(6, 3);
    reference.set_sheen(sheen);
    specular.factor *= sample(7, 3);
    reference.set_specular(specular);
    let mut transmission = reference.transmission();
    transmission.factor *= sample(8, 0);
    transmission.thickness *= sample(8, 1);
    reference.set_transmission(transmission);
    let mut anisotropy = reference.anisotropy();
    anisotropy.strength *= sample(9, 2);
    anisotropy.rotation = (sample(9, 1) * 2.0 - 1.0).atan2(sample(9, 0) * 2.0 - 1.0);
    reference.set_anisotropy(anisotropy);
    reference.set_lobe_flags(MATERIAL_LOBE_FLAGS);
    let ready = (1 << PBR_TEXTURE_SLOT_COUNT) - 1 - PBR_TEXTURE_NORMAL - PBR_TEXTURE_CLEARCOAT_NORMAL;
    let (_, packed_group) = acacia_material::engine::pbr_create_bind_group_raw_full(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        &fixture.textures,
        &fixture.samplers,
        fixture.init.pbr_material_bg_layout,
        &acacia_material::engine::pbr_to_uniforms_with_texture_flags(&material, ready),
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
    let (_, scalar_group) = acacia_material::engine::pbr_create_bind_group_raw(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        &fixture.textures,
        &fixture.samplers,
        fixture.init.pbr_material_bg_layout,
        &acacia_material::engine::pbr_to_uniforms(&reference),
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
            extra: acacia_material::GpuLight3D::DEFAULT_EXTRA,
        }
        .without_shadow()],
    );
    uploads.submit(gpu).unwrap();
    let (_, model) = acacia_render3d::create_instance_records_binding(
        gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        fixture.init.model_bg_layout,
        &[geometry::instance(0.0)],
    )
    .unwrap();
    let pyramid = acacia_material::SceneColorTarget::new(gpu, &fixture.shaders, SIZE, SIZE).unwrap();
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
            &fixture.init.camera_ub,
            &fixture.buffers,
            None,
        )
        .unwrap();
    let lighting = fixture.lighting(
        fixture.init.pbr_pipeline.transmissive_lighting,
        &fixture.light_sources(),
    );
    let target = Target::new(gpu);
    let transmissive_pipeline = fixture
        .init
        .pbr_pipeline
        .builtin()
        .lookup(PbrVariantKey {
            pass: PbrPass::ForwardTransmissive,
            crossfade: false,
            double_sided: false,
        })
        .expect("transmissive PBR pipeline must build for texture/scalar reference pixels");
    let render = |group| {
        gpu.submit(fixture.encode(
            &target,
            &transmissive_pipeline,
            [
                &scene,
                &lighting,
                fixture.groups.get_group(model).unwrap(),
                fixture.groups.get_group(group).unwrap(),
            ],
            0..1,
        ))
        .unwrap();
        pollster::block_on(acacia_gpu::read_texture_rgba8(gpu, &target.color, SIZE, SIZE))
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

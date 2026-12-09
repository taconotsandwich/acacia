use super::*;
use acacia_core::Entity;
use acacia_gpu::FrameUploadBatch;
use acacia_material::draw::ModelBindGroupUpdateResources;
use acacia_material::{AlphaMode, InstanceGpuBuffer, ModelBindGroupStore};
use acacia_render3d::{InstanceBuffer, InstanceData};
use bytemuck::Zeroable;
use glam::Mat4;

pub const SIZE: u32 = 32;

pub struct Target {
    pub color: api::Texture,
    view: api::TextureView,
    pub depth: api::TextureView,
}

impl Target {
    pub fn new(gpu: &GpuDevice) -> Self {
        let descriptor = acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT | acacia_rhi::TextureUsages::COPY_SRC,
        )
        .with_label("compact_geometry_pixels");
        let color = gpu.create_texture(&descriptor).unwrap();
        let depth = gpu
            .create_texture(&acacia_rhi::TextureDescriptor {
                format: acacia_rhi::TextureFormat::Depth32Float,
                usage: acacia_rhi::TextureUsages::RENDER_ATTACHMENT,
                ..descriptor
            })
            .unwrap()
            .create_view(&Default::default());
        let view = color.create_view(&Default::default());
        Self { color, view, depth }
    }

    pub fn pixels(&self, gpu: &GpuDevice) -> Vec<[u8; 4]> {
        pollster::block_on(acacia_gpu::read_texture_rgba8(gpu, &self.color, SIZE, SIZE))
            .as_chunks::<4>()
            .0
            .to_vec()
    }

    pub fn center(&self, gpu: &GpuDevice) -> [u8; 4] {
        self.pixels(gpu)[(SIZE / 2 * SIZE + SIZE / 2) as usize]
    }
}

pub fn instance(crossfade: f32) -> InstanceData {
    InstanceData {
        model_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        previous_model_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        bounds_center: [0.0, 0.0, 0.5],
        bounds_radius: 0.25,
        crossfade_factor: crossfade,
        ..InstanceData::zeroed()
    }
}

impl Fixture {
    pub fn encode_draws(
        &self,
        target: &Target,
        pipeline: &api::RenderPipeline,
        draws: &[(
            &api::BindGroup,
            &api::BindGroup,
            &api::BindGroup,
            &api::BindGroup,
            std::ops::Range<u32>,
        )],
    ) -> api::CommandBuffer {
        let attachments = [Some(api::RenderPassColorAttachment {
            view: &target.view,
            depth_slice: None,
            resolve_target: None,
            ops: acacia_rhi::AttachmentOps {
                load: acacia_rhi::LoadOp::Clear(acacia_rhi::Color::BLACK),
                store: acacia_rhi::StoreOp::Store,
            },
        })];
        let mut encoder = self.gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("compact_geometry_draw"),
        });
        {
            let mut pass = encoder.begin_render_pass(&api::RenderPassDescriptor {
                color_attachments: &attachments,
                depth_stencil_attachment: Some(api::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(acacia_rhi::AttachmentOps {
                        load: acacia_rhi::LoadOp::Clear(1.0),
                        store: acacia_rhi::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, self.buffers.get(self.vertices).unwrap().slice(..));
            pass.set_index_buffer(
                self.buffers.get(self.indices).unwrap().slice(..),
                acacia_rhi::IndexFormat::Uint32,
            );
            for (g0, g1, g2, g3, instances) in draws {
                for (slot, group) in [g0, g1, g2, g3].into_iter().enumerate() {
                    pass.set_bind_group(slot as u32, *group, &[]);
                }
                pass.draw_indexed(0..3, 0, instances.clone());
            }
        }
        encoder.finish()
    }

    pub fn encode(
        &self,
        target: &Target,
        pipeline: &api::RenderPipeline,
        groups: [&api::BindGroup; 4],
        instances: std::ops::Range<u32>,
    ) -> api::CommandBuffer {
        self.encode_draws(
            target,
            pipeline,
            &[(groups[0], groups[1], groups[2], groups[3], instances)],
        )
    }

    fn model_group(
        &mut self,
        models: &mut ModelBindGroupStore,
        uploads: &mut FrameUploadBatch,
        instances: acacia_gpu::GpuBufferId,
        matrix: Mat4,
    ) -> acacia_gpu::GpuBindGroupId {
        models.get_or_update(
            Entity::new(0, 1),
            ModelBindGroupUpdateResources {
                gpu: &self.gpu,
                buffers: &mut self.buffers,
                uploads,
                bind_groups: &mut self.groups,
                instances,
            },
            self.init.model_bg_layout,
            &matrix,
        )
    }

    fn encode_lit(
        &self,
        target: &Target,
        model: acacia_gpu::GpuBindGroupId,
        index: u32,
        lighting: &api::BindGroup,
    ) -> api::CommandBuffer {
        let pipeline = self
            .init
            .lit_pipeline
            .pipeline_for_with_crossfade(AlphaMode::Opaque, true)
            .expect("lit crossfade pipeline must build for geometry binding pixels");
        self.encode(
            target,
            &pipeline,
            [
                self.groups.get_group(self.init.camera_ub.bind_group).unwrap(),
                lighting,
                self.groups.get_group(model).unwrap(),
                self.groups.get_group(self.init.default_lit_material_bg).unwrap(),
            ],
            index..index + 1,
        )
    }
}

pub fn growth_rebinds_draws_and_retains_encoded_resources(fixture: &mut Fixture) {
    let sky = crate::uniform_sky::uniform_sky(&fixture.gpu, 0.03);
    let lighting = fixture.lighting(
        LightingVariant::Lights,
        &LightingSources {
            environment: Some(acacia_material::Environment {
                prefiltered: None,
                irradiance: Some(&sky.sh),
                reflection_probes: None,
            }),
            ..fixture.light_sources()
        },
    );
    let mut models = ModelBindGroupStore::new();
    let mut uploads = FrameUploadBatch::new();
    let mut gpu_instances = InstanceGpuBuffer::with_capacity(&fixture.gpu, &mut fixture.buffers, 1);
    let mut cpu = InstanceBuffer::with_capacity(2);
    cpu.push(instance(0.0));
    gpu_instances
        .upload(&fixture.gpu, &mut fixture.buffers, &mut uploads, &cpu)
        .unwrap();
    let model = fixture.model_group(&mut models, &mut uploads, gpu_instances.buffer, Mat4::IDENTITY);
    models
        .rebind_instances(
            &fixture.gpu,
            &fixture.buffers,
            &mut fixture.groups,
            gpu_instances.buffer,
        )
        .unwrap();
    uploads.submit(&fixture.gpu).unwrap();
    let first = Target::new(&fixture.gpu);
    let before_growth = fixture.encode_lit(&first, model, 0, &lighting);

    let previous_buffer = gpu_instances.buffer;
    cpu.push(instance(1.0));
    gpu_instances
        .upload(&fixture.gpu, &mut fixture.buffers, &mut uploads, &cpu)
        .unwrap();
    assert_ne!(gpu_instances.buffer, previous_buffer);
    models
        .rebind_instances(
            &fixture.gpu,
            &fixture.buffers,
            &mut fixture.groups,
            gpu_instances.buffer,
        )
        .unwrap();
    assert_eq!(
        fixture.model_group(&mut models, &mut uploads, gpu_instances.buffer, Mat4::IDENTITY),
        model
    );
    uploads.submit(&fixture.gpu).unwrap();

    // Submit the earlier camera after replacing its buffer and cached bind group.
    fixture
        .gpu
        .submit(before_growth)
        .expect("old encoded bindings retain their allocation");
    assert!(
        first.center(&fixture.gpu)[0] > 0,
        "the earlier camera still draws its mesh"
    );
    let second = Target::new(&fixture.gpu);
    fixture
        .gpu
        .submit(fixture.encode_lit(&second, model, 1, &lighting))
        .unwrap();
    assert_eq!(
        second.center(&fixture.gpu),
        [0, 0, 0, 255],
        "the new allocation's second instance is fully crossfaded"
    );
    fixture
        .gpu
        .submit(fixture.encode_lit(&second, model, 0, &lighting))
        .unwrap();
    assert!(
        second.center(&fixture.gpu)[0] > 0,
        "the first instance remains visible after growth"
    );

    fixture.model_group(
        &mut models,
        &mut uploads,
        gpu_instances.buffer,
        Mat4::from_translation(glam::Vec3::X * 4.0),
    );
    uploads.submit(&fixture.gpu).unwrap();
    fixture
        .gpu
        .submit(fixture.encode_lit(&second, model, 0, &lighting))
        .unwrap();
    assert_eq!(
        second.center(&fixture.gpu),
        [0, 0, 0, 255],
        "cached model matrix updates still move the mesh"
    );
}

pub fn lod_crossfade_dithers_complementary_pixels(fixture: &mut Fixture) {
    let sky = crate::uniform_sky::uniform_sky(&fixture.gpu, 0.2);
    let lighting = fixture.lighting(
        LightingVariant::Lights,
        &LightingSources {
            environment: Some(acacia_material::Environment {
                prefiltered: None,
                irradiance: Some(&sky.sh),
                reflection_probes: None,
            }),
            ..fixture.light_sources()
        },
    );
    let mut models = ModelBindGroupStore::new();
    let mut uploads = FrameUploadBatch::new();
    let mut gpu_instances = InstanceGpuBuffer::with_capacity(&fixture.gpu, &mut fixture.buffers, 4);
    let mut cpu = InstanceBuffer::with_capacity(3);
    cpu.push(instance(0.0));
    cpu.push(instance(0.25));
    cpu.push(instance(-0.25));
    gpu_instances
        .upload(&fixture.gpu, &mut fixture.buffers, &mut uploads, &cpu)
        .unwrap();
    let model = fixture.model_group(&mut models, &mut uploads, gpu_instances.buffer, Mat4::IDENTITY);
    models
        .rebind_instances(
            &fixture.gpu,
            &fixture.buffers,
            &mut fixture.groups,
            gpu_instances.buffer,
        )
        .unwrap();
    uploads.submit(&fixture.gpu).unwrap();

    let mut make_lit_bg = |r: f32, g: f32| {
        acacia_material::LitMaterial {
            base_color: acacia_core::Color::new(r, g, 0.0, 1.0),
            ..Default::default()
        }
        .create_bind_group(
            &fixture.gpu,
            &mut fixture.buffers,
            &mut fixture.groups,
            &fixture.textures,
            &fixture.samplers,
            fixture.init.lit_pipeline.material_bg_layout,
            fixture.init.white_fallback_texture,
            fixture.init.material_sampler,
        )
        .1
    };
    let red_bg = make_lit_bg(1.0, 0.0);
    let green_bg = make_lit_bg(0.0, 1.0);

    let pipeline = fixture
        .init
        .lit_pipeline
        .pipeline_for_with_crossfade(AlphaMode::Opaque, true)
        .expect("lit crossfade pipeline builds");
    let camera_group = fixture.groups.get_group(fixture.init.camera_ub.bind_group).unwrap();
    let model_group = fixture.groups.get_group(model).unwrap();
    let red_group = fixture.groups.get_group(red_bg).unwrap();
    let green_group = fixture.groups.get_group(green_bg).unwrap();

    let full_target = Target::new(&fixture.gpu);
    fixture
        .gpu
        .submit(fixture.encode(
            &full_target,
            &pipeline,
            [camera_group, &lighting, model_group, red_group],
            0..1,
        ))
        .unwrap();
    let outgoing_target = Target::new(&fixture.gpu);
    fixture
        .gpu
        .submit(fixture.encode(
            &outgoing_target,
            &pipeline,
            [camera_group, &lighting, model_group, red_group],
            1..2,
        ))
        .unwrap();
    let incoming_target = Target::new(&fixture.gpu);
    fixture
        .gpu
        .submit(fixture.encode(
            &incoming_target,
            &pipeline,
            [camera_group, &lighting, model_group, green_group],
            2..3,
        ))
        .unwrap();
    let both_target = Target::new(&fixture.gpu);
    fixture
        .gpu
        .submit(fixture.encode_draws(
            &both_target,
            &pipeline,
            &[
                (camera_group, &lighting, model_group, red_group, 1..2),
                (camera_group, &lighting, model_group, green_group, 2..3),
            ],
        ))
        .unwrap();

    let full = full_target.pixels(&fixture.gpu);
    let outgoing = outgoing_target.pixels(&fixture.gpu);
    let incoming = incoming_target.pixels(&fixture.gpu);
    let both = both_target.pixels(&fixture.gpu);

    let mut covered = 0usize;
    let mut outgoing_kept = 0usize;
    let mut incoming_kept = 0usize;
    for i in 0..full.len() {
        let is_covered = full[i][0] > 0;
        if !is_covered {
            assert_eq!(both[i], [0, 0, 0, 255]);
            continue;
        }
        covered += 1;
        let out_red = outgoing[i][0] > 0 && outgoing[i][1] == 0;
        let in_green = incoming[i][1] > 0 && incoming[i][0] == 0;
        assert_ne!(
            out_red, in_green,
            "pixel {i}: outgoing ({:?}) and incoming ({:?}) must partition the triangle",
            outgoing[i], incoming[i]
        );
        if out_red {
            outgoing_kept += 1;
            assert_eq!(both[i], outgoing[i], "pixel {i}: combined draw matches outgoing");
        } else {
            incoming_kept += 1;
            assert_eq!(both[i], incoming[i], "pixel {i}: combined draw matches incoming");
        }
    }
    assert!(covered > 100, "triangle should cover >100 pixels, got {covered}");
    assert!(
        incoming_kept > 0 && outgoing_kept > incoming_kept,
        "factor 0.25 keeps ~75% outgoing ({outgoing_kept}) and ~25% incoming ({incoming_kept})"
    );
}

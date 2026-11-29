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
        let descriptor = api::TextureDescriptor {
            label: Some("compact_geometry_pixels"),
            size: api::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba8Unorm,
            usage: api::TextureUsages::RENDER_ATTACHMENT | api::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        let color = gpu.create_texture(&descriptor).unwrap();
        let depth = gpu
            .create_texture(&api::TextureDescriptor {
                format: api::TextureFormat::Depth32Float,
                usage: api::TextureUsages::RENDER_ATTACHMENT,
                ..descriptor
            })
            .unwrap()
            .create_view(&Default::default());
        let view = color.create_view(&Default::default());
        Self { color, view, depth }
    }

    pub fn center(&self, gpu: &GpuDevice) -> [u8; 4] {
        let pixels =
            pollster::block_on(acacia_gpu::read_texture_rgba8(gpu, &self.color, SIZE, SIZE));
        let offset = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        pixels[offset..offset + 4].try_into().unwrap()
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
    pub fn encode(
        &self,
        target: &Target,
        pipeline: &api::RenderPipeline,
        groups: [&api::BindGroup; 4],
        instances: std::ops::Range<u32>,
    ) -> api::CommandBuffer {
        let attachments = [Some(api::RenderPassColorAttachment {
            view: &target.view,
            depth_slice: None,
            resolve_target: None,
            ops: api::Operations {
                load: api::LoadOp::Clear(api::Color::BLACK),
                store: api::StoreOp::Store,
            },
        })];
        let mut encoder = self
            .gpu
            .create_command_encoder(&api::CommandEncoderDescriptor {
                label: Some("compact_geometry_draw"),
            });
        {
            let mut pass = encoder.begin_render_pass(&api::RenderPassDescriptor {
                color_attachments: &attachments,
                depth_stencil_attachment: Some(api::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(api::Operations {
                        load: api::LoadOp::Clear(1.0),
                        store: api::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            for (slot, group) in groups.into_iter().enumerate() {
                pass.set_bind_group(slot as u32, group, &[]);
            }
            pass.set_vertex_buffer(0, self.buffers.get(self.vertices).unwrap().slice(..));
            pass.set_index_buffer(
                self.buffers.get(self.indices).unwrap().slice(..),
                api::IndexFormat::Uint32,
            );
            pass.draw_indexed(0..3, 0, instances);
        }
        encoder.finish()
    }

    fn model_group(
        &mut self,
        models: &mut ModelBindGroupStore,
        uploads: &mut FrameUploadBatch,
        instances: acacia_gpu::BufferHandle,
        matrix: Mat4,
    ) -> acacia_gpu::BindGroupHandle {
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
        model: acacia_gpu::BindGroupHandle,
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
                self.groups
                    .get_group(self.init.camera_ub.bind_group)
                    .unwrap(),
                lighting,
                self.groups.get_group(model).unwrap(),
                self.groups
                    .get_group(self.init.default_lit_material_bg)
                    .unwrap(),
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
    let model = fixture.model_group(
        &mut models,
        &mut uploads,
        gpu_instances.buffer,
        Mat4::IDENTITY,
    );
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
        fixture.model_group(
            &mut models,
            &mut uploads,
            gpu_instances.buffer,
            Mat4::IDENTITY
        ),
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

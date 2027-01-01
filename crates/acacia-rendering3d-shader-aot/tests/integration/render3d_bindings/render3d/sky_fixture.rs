use core::f32::consts::FRAC_PI_2;

use super::fixture::Fixture;

use acacia_gpu::{GpuDevice, api};
use acacia_material::{CameraUniforms, SkyboxPipelineRes};
use acacia_render::RenderTargetSettings;
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_to_mat4;
use glam::{Mat4, Vec3};
pub(super) const SOURCE_SIZE: u32 = 32;
pub(super) const FACE_COLORS: [[u8; 4]; 6] = [
    [255, 0, 0, 255],
    [0, 255, 255, 255],
    [0, 255, 0, 255],
    [255, 0, 255, 255],
    [0, 0, 255, 255],
    [255, 255, 0, 255],
];

fn inverse_yaw(direction: Vec3, yaw: f32) -> Vec3 {
    Mat4::from_rotation_y(-yaw).transform_vector3(direction)
}

pub(super) fn cube_face(direction: Vec3) -> usize {
    let magnitude = direction.abs();
    if magnitude.x >= magnitude.y && magnitude.x >= magnitude.z {
        usize::from(direction.x < 0.0)
    } else if magnitude.y >= magnitude.z {
        2 + usize::from(direction.y < 0.0)
    } else {
        4 + usize::from(direction.z < 0.0)
    }
}

fn face_rgb(face: usize, intensity: f32) -> [f32; 3] {
    std::array::from_fn(|channel| f32::from(FACE_COLORS[face][channel]) / 255.0 * intensity)
}

fn assert_rgb(actual: [f32; 3], expected: [f32; 3], tolerance: f32, context: &str) {
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(actual, expected)| actual.is_finite() && (actual - expected).abs() <= tolerance),
        "{context}: {actual:?} differs from {expected:?} by more than {tolerance}",
    );
}

pub(super) fn colored_cube(gpu: &GpuDevice) -> api::Texture {
    let texture = gpu
        .create_texture(
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: SOURCE_SIZE,
                    height: SOURCE_SIZE,
                    depth_or_array_layers: 6,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba8Unorm,
                acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
            )
            .with_label("sky_rotation_source_faces"),
        )
        .unwrap();
    for (face, color) in FACE_COLORS.iter().enumerate() {
        let pixels = color.repeat((SOURCE_SIZE * SOURCE_SIZE) as usize);
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: acacia_rhi::Origin3d {
                    x: 0,
                    y: 0,
                    z: face as u32,
                },
                aspect: acacia_rhi::TextureAspect::All,
            },
            &pixels,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(SOURCE_SIZE * 4),
                rows_per_image: Some(SOURCE_SIZE),
            },
            acacia_rhi::Extent3d {
                width: SOURCE_SIZE,
                height: SOURCE_SIZE,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    }
    texture
}

pub(super) struct VisibleTarget {
    pub(super) color: api::Texture,
    pub(super) multisampled: Option<api::Texture>,
    pub(super) depth: api::Texture,
    pub(super) format: acacia_rhi::TextureFormat,
    pub(super) width: u32,
    pub(super) height: u32,
}

impl VisibleTarget {
    pub(super) fn new(gpu: &GpuDevice, settings: &RenderTargetSettings) -> Self {
        let (width, height) = settings.scaled_extent(64, 48, gpu.limits().max_texture_dimension_2d);
        let descriptor = acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            settings.hdr_format,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT | acacia_rhi::TextureUsages::COPY_SRC,
        )
        .with_label("sky_rotation_visible");
        let color = gpu.create_texture(&descriptor).unwrap();
        let multisampled = (settings.sample_count() > 1).then(|| {
            gpu.create_texture(&acacia_rhi::TextureDescriptor {
                sample_count: settings.sample_count(),
                usage: acacia_rhi::TextureUsages::RENDER_ATTACHMENT,
                ..descriptor.clone()
            })
            .unwrap()
        });
        let depth = gpu
            .create_texture(&acacia_rhi::TextureDescriptor {
                format: settings.depth_format,
                sample_count: settings.sample_count(),
                usage: acacia_rhi::TextureUsages::RENDER_ATTACHMENT,
                ..descriptor
            })
            .unwrap();
        Self {
            color,
            multisampled,
            depth,
            format: settings.hdr_format,
            width,
            height,
        }
    }

    fn draw(&self, gpu: &GpuDevice, sky: &SkyboxPipelineRes, camera: &api::BindGroup) -> [f32; 3] {
        self.render(gpu, sky, camera);
        self.center(gpu)
    }

    pub(super) fn render(&self, gpu: &GpuDevice, sky: &SkyboxPipelineRes, camera: &api::BindGroup) {
        let output = self.color.create_view(&Default::default());
        let color = self
            .multisampled
            .as_ref()
            .unwrap_or(&self.color)
            .create_view(&Default::default());
        let depth = self.depth.create_view(&Default::default());
        let attachments = [Some(api::RenderPassColorAttachment {
            view: &color,
            depth_slice: None,
            resolve_target: self.multisampled.as_ref().map(|_| &output),
            ops: acacia_rhi::AttachmentOps {
                load: acacia_rhi::LoadOp::Clear(acacia_rhi::Color::BLACK),
                store: acacia_rhi::StoreOp::Store,
            },
        })];
        let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("sky_rotation_visible_draw"),
        });
        {
            let mut pass = encoder.begin_render_pass(&api::RenderPassDescriptor {
                color_attachments: &attachments,
                depth_stencil_attachment: Some(api::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(acacia_rhi::AttachmentOps {
                        load: acacia_rhi::LoadOp::Clear(1.0),
                        store: acacia_rhi::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&sky.pipeline);
            pass.set_bind_group(0, camera, &[]);
            pass.set_bind_group(1, &sky.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.submit(encoder.finish()).unwrap();
    }

    /// The colour at the centre of the target, which is opaque.
    fn center(&self, gpu: &GpuDevice) -> [f32; 3] {
        let staging = gpu
            .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
                "sky_visible_center",
                u64::from(acacia_rhi::COPY_BYTES_PER_ROW_ALIGNMENT),
                acacia_rhi::BufferUsages::COPY_DST | acacia_rhi::BufferUsages::MAP_READ,
            ))
            .unwrap();
        let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("sky_visible_center"),
        });
        encoder.copy_texture_to_buffer(
            api::TexelCopyTextureInfo {
                texture: &self.color,
                mip_level: 0,
                origin: acacia_rhi::Origin3d {
                    x: self.width / 2,
                    y: self.height / 2,
                    z: 0,
                },
                aspect: acacia_rhi::TextureAspect::All,
            },
            api::TexelCopyBufferInfo {
                buffer: &staging,
                layout: acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(acacia_rhi::COPY_BYTES_PER_ROW_ALIGNMENT),
                    rows_per_image: Some(1),
                },
            },
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let submission = gpu.submit(encoder.finish()).unwrap();
        let bytes = pollster::block_on(gpu.read_buffer(&staging, 0..staging.size(), Some(submission))).unwrap();
        let rgba: [f32; 4] = match self.format {
            acacia_rhi::TextureFormat::Rgba16Float => {
                std::array::from_fn(|channel| half_to_float(&bytes[channel * 2..channel * 2 + 2]))
            }
            acacia_rhi::TextureFormat::Rgba8Unorm => std::array::from_fn(|channel| f32::from(bytes[channel]) / 255.0),
            format => panic!("the visible sky target does not read {format:?}"),
        };
        assert_eq!(rgba[3], 1.0);
        [rgba[0], rgba[1], rgba[2]]
    }
}

/// A camera at `eye` looking along `forward`, 90 degrees across vertically at
/// the target's 4:3.
pub(super) fn camera_group(
    fixture: &Fixture,
    eye: Vec3,
    forward: Vec3,
    pre_exposure: f32,
) -> (api::Buffer, api::BindGroup) {
    let view = look_to_mat4(eye, forward, Vec3::Y);
    let projection = perspective(std::f32::consts::FRAC_PI_2, 4.0 / 3.0, 0.1, 100.0);
    let view_projection = projection * view;
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: projection.to_cols_array_2d(),
        view_proj: view_projection.to_cols_array_2d(),
        inv_view_proj: view_projection.inverse().to_cols_array_2d(),
        camera_position: eye.to_array(),
        near: 0.1,
        far: 100.0,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure,
        unjittered_view_proj: view_projection.to_cols_array_2d(),
        prev_view_proj: view_projection.to_cols_array_2d(),
        jitter: [0.0; 2],
        prev_jitter: [0.0; 2],
    };
    let buffer = fixture
        .gpu
        .create_buffer_init(&api::BufferInitDescriptor {
            label: Some("sky_rotation_camera"),
            contents: bytemuck::bytes_of(&uniforms),
            usage: acacia_rhi::BufferUsages::UNIFORM,
        })
        .unwrap();
    let layout = fixture.groups.get_layout(fixture.init.camera_ub.layout).unwrap();
    let group = fixture
        .gpu
        .create_bind_group(&api::BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            label: Some("sky_rotation_camera"),
            layout,
            entries: &[api::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
        .unwrap();
    (buffer, group)
}

fn half_to_float(bytes: &[u8]) -> f32 {
    half::f16::from_bits(u16::from_le_bytes(bytes.try_into().unwrap())).to_f32()
}

/// The cubemap sky turns with its rotation and scales with its luminance
/// as its parameters change.
pub(super) fn cubemap_sky_turns_with_its_rotation(fixture: &Fixture) {
    let gpu = &fixture.gpu;
    let source = colored_cube(gpu);
    let cube = source.create_view(&acacia_rhi::TextureViewDescriptor {
        dimension: Some(acacia_rhi::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });
    let camera_layout = fixture.groups.get_layout(fixture.init.camera_ub.layout).unwrap();
    let (_camera_buffer, camera) = camera_group(fixture, Vec3::ZERO, Vec3::NEG_Z, 1.0);
    let forward = Vec3::NEG_Z;
    let initial_face = cube_face(forward);
    let rotated_face = cube_face(inverse_yaw(forward, FRAC_PI_2));
    assert_ne!(initial_face, rotated_face);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let settings = RenderTargetSettings {
                hdr_format: acacia_rhi::TextureFormat::Rgba8Unorm,
                sample_count: samples,
                render_scale: scale,
                ..Default::default()
            };
            let target = VisibleTarget::new(gpu, &settings);
            let initial =
                SkyboxPipelineRes::new(gpu, &fixture.shaders, camera_layout, &cube, 1.0, 0.0, &settings).unwrap();
            let context = format!("visible sky samples={samples}, scale={scale}");
            assert_rgb(
                target.draw(gpu, &initial, &camera),
                face_rgb(initial_face, 1.0),
                0.01,
                &context,
            );

            let rotated =
                SkyboxPipelineRes::new(gpu, &fixture.shaders, camera_layout, &cube, 1.0, FRAC_PI_2, &settings).unwrap();
            assert_rgb(
                target.draw(gpu, &rotated, &camera),
                face_rgb(rotated_face, 1.0),
                0.01,
                &context,
            );

            initial.update_parameters(gpu, 0.5, FRAC_PI_2).unwrap();
            assert_rgb(
                target.draw(gpu, &initial, &camera),
                face_rgb(rotated_face, 0.5),
                0.01,
                &context,
            );
            initial.update_parameters(gpu, 1.0, 0.0).unwrap();
            assert_rgb(
                target.draw(gpu, &initial, &camera),
                face_rgb(initial_face, 1.0),
                0.01,
                &context,
            );
        }
    }
}

/// The cubemap sky writes its luminance in cd/m² times the camera's
/// pre-exposure, as the light it gives does, and caps what a half-float
/// target cannot store at the largest value it can.
pub(super) fn sky_is_drawn_in_pre_exposed_luminance(fixture: &Fixture) {
    let gpu = &fixture.gpu;
    let source = colored_cube(gpu);
    let cube = source.create_view(&acacia_rhi::TextureViewDescriptor {
        dimension: Some(acacia_rhi::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });
    let camera_layout = fixture.groups.get_layout(fixture.init.camera_ub.layout).unwrap();
    let (_camera_buffer, camera) = camera_group(fixture, Vec3::ZERO, Vec3::NEG_Z, 0.25);
    let face = cube_face(Vec3::NEG_Z);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let settings = RenderTargetSettings {
                hdr_format: acacia_rhi::TextureFormat::Rgba16Float,
                sample_count: samples,
                render_scale: scale,
                ..Default::default()
            };
            let target = VisibleTarget::new(gpu, &settings);
            let sky =
                SkyboxPipelineRes::new(gpu, &fixture.shaders, camera_layout, &cube, 3000.0, 0.0, &settings).unwrap();
            let context = format!("pre-exposed sky samples={samples}, scale={scale}");
            assert_rgb(
                target.draw(gpu, &sky, &camera),
                face_rgb(face, 3000.0 * 0.25),
                0.5,
                &context,
            );
            sky.update_parameters(gpu, 1.0e6, 0.0).unwrap();
            assert_rgb(
                target.draw(gpu, &sky, &camera),
                face_rgb(face, 1.0).map(|channel| channel * 65504.0),
                0.0,
                &context,
            );
        }
    }
}

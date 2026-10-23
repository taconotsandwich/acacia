use super::Fixture;

use acacia_gpu::{api, GpuDevice};
use acacia_light3d::{IblDiffuseIrradiance, IblPrefilteredEnv};
use acacia_material::{CameraUniforms, SkyboxPipelineRes};
use acacia_render::RenderTargetSettings;
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_to_mat4;
use glam::{Mat4, Vec3};

pub mod physical;
pub mod rays;

const SOURCE_SIZE: u32 = 32;
const FACE_COLORS: [[u8; 4]; 6] = [
    [255, 0, 0, 255],
    [0, 255, 255, 255],
    [0, 255, 0, 255],
    [255, 0, 255, 255],
    [0, 0, 255, 255],
    [255, 255, 0, 255],
];
const FACE_DIRECTIONS: [Vec3; 6] = [
    Vec3::X,
    Vec3::NEG_X,
    Vec3::Y,
    Vec3::NEG_Y,
    Vec3::Z,
    Vec3::NEG_Z,
];

fn inverse_yaw(direction: Vec3, degrees: f32) -> Vec3 {
    Mat4::from_rotation_y(-degrees.to_radians()).transform_vector3(direction)
}

fn cube_face(direction: Vec3) -> usize {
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

fn colored_cube(gpu: &GpuDevice) -> api::Texture {
    let texture = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("sky_rotation_source_faces"),
            size: api::Extent3d {
                width: SOURCE_SIZE,
                height: SOURCE_SIZE,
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
    for (face, color) in FACE_COLORS.iter().enumerate() {
        let pixels = color.repeat((SOURCE_SIZE * SOURCE_SIZE) as usize);
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: api::Origin3d {
                    x: 0,
                    y: 0,
                    z: face as u32,
                },
                aspect: api::TextureAspect::All,
            },
            &pixels,
            api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SOURCE_SIZE * 4),
                rows_per_image: Some(SOURCE_SIZE),
            },
            api::Extent3d {
                width: SOURCE_SIZE,
                height: SOURCE_SIZE,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    }
    texture
}

struct VisibleTarget {
    color: api::Texture,
    multisampled: Option<api::Texture>,
    depth: api::Texture,
    format: api::TextureFormat,
    width: u32,
    height: u32,
}

impl VisibleTarget {
    fn new(gpu: &GpuDevice, settings: &RenderTargetSettings) -> Self {
        let (width, height) = settings.scaled_extent(64, 48);
        let descriptor = api::TextureDescriptor {
            label: Some("sky_rotation_visible"),
            size: api::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: settings.hdr_format,
            usage: api::TextureUsages::RENDER_ATTACHMENT | api::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        let color = gpu.create_texture(&descriptor).unwrap();
        let multisampled = (settings.sample_count() > 1).then(|| {
            gpu.create_texture(&api::TextureDescriptor {
                sample_count: settings.sample_count(),
                usage: api::TextureUsages::RENDER_ATTACHMENT,
                ..descriptor
            })
            .unwrap()
        });
        let depth = gpu
            .create_texture(&api::TextureDescriptor {
                format: settings.depth_format,
                sample_count: settings.sample_count(),
                usage: api::TextureUsages::RENDER_ATTACHMENT,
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

    fn render(&self, gpu: &GpuDevice, sky: &SkyboxPipelineRes, camera: &api::BindGroup) {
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
            ops: api::Operations {
                load: api::LoadOp::Clear(api::Color::BLACK),
                store: api::StoreOp::Store,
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
                    depth_ops: Some(api::Operations {
                        load: api::LoadOp::Clear(1.0),
                        store: api::StoreOp::Store,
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
            .create_buffer(&api::BufferDescriptor {
                label: Some("sky_visible_center"),
                size: u64::from(acacia_gpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                usage: api::BufferUsages::COPY_DST | api::BufferUsages::MAP_READ,
            })
            .unwrap();
        let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("sky_visible_center"),
        });
        encoder.copy_texture_to_buffer(
            api::TexelCopyTextureInfo {
                texture: &self.color,
                mip_level: 0,
                origin: api::Origin3d {
                    x: self.width / 2,
                    y: self.height / 2,
                    z: 0,
                },
                aspect: api::TextureAspect::All,
            },
            api::TexelCopyBufferInfo {
                buffer: &staging,
                layout: api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(acacia_gpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                    rows_per_image: Some(1),
                },
            },
            api::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let submission = gpu.submit(encoder.finish()).unwrap();
        let bytes =
            pollster::block_on(gpu.read_buffer(&staging, 0..staging.size(), Some(submission)))
                .unwrap();
        let rgba: [f32; 4] = match self.format {
            api::TextureFormat::Rgba16Float => {
                std::array::from_fn(|channel| half_to_float(&bytes[channel * 2..channel * 2 + 2]))
            }
            api::TextureFormat::Rgba8Unorm => {
                std::array::from_fn(|channel| f32::from(bytes[channel]) / 255.0)
            }
            format => panic!("the visible sky target does not read {format:?}"),
        };
        assert_eq!(rgba[3], 1.0);
        [rgba[0], rgba[1], rgba[2]]
    }
}

/// A camera at `eye` looking along `forward`, 90 degrees across vertically at
/// the target's 4:3.
fn camera_group(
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
    };
    let buffer = fixture
        .gpu
        .create_buffer_init(&api::BufferInitDescriptor {
            label: Some("sky_rotation_camera"),
            contents: bytemuck::bytes_of(&uniforms),
            usage: api::BufferUsages::UNIFORM,
        })
        .unwrap();
    let layout = fixture
        .groups
        .get_layout(fixture.init.camera_ub.layout)
        .unwrap();
    let group = fixture
        .gpu
        .create_bind_group(&api::BindGroupDescriptor {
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

fn cube_centers(gpu: &GpuDevice, texture: &api::Texture, face_size: u32) -> [[f32; 3]; 6] {
    const ROW_BYTES: u32 = acacia_gpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = gpu
        .create_buffer(&api::BufferDescriptor {
            label: Some("sky_rotation_cube_centers"),
            size: u64::from(ROW_BYTES * 2 * 6),
            usage: api::BufferUsages::COPY_DST | api::BufferUsages::MAP_READ,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
        label: Some("sky_rotation_cube_centers"),
    });
    encoder.copy_texture_to_buffer(
        api::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: api::Origin3d {
                x: face_size / 2 - 1,
                y: face_size / 2 - 1,
                z: 0,
            },
            aspect: api::TextureAspect::All,
        },
        api::TexelCopyBufferInfo {
            buffer: &staging,
            layout: api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ROW_BYTES),
                rows_per_image: Some(2),
            },
        },
        api::Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 6,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let bytes =
        pollster::block_on(gpu.read_buffer(&staging, 0..staging.size(), Some(submission))).unwrap();
    std::array::from_fn(|face| {
        std::array::from_fn(|channel| {
            let mut sum = 0.0;
            for y in 0..2 {
                for x in 0..2 {
                    let offset = (face * 2 + y) * ROW_BYTES as usize + x * 8 + channel * 2;
                    sum += half_to_float(&bytes[offset..offset + 2]);
                }
            }
            sum / 4.0
        })
    })
}

pub fn visible_and_ibl_rotation_agree(fixture: &Fixture) {
    let gpu = &fixture.gpu;
    let source = colored_cube(gpu);
    let cube = source.create_view(&api::TextureViewDescriptor {
        dimension: Some(api::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });
    let camera_layout = fixture
        .groups
        .get_layout(fixture.init.camera_ub.layout)
        .unwrap();
    let (_camera_buffer, camera) = camera_group(fixture, Vec3::ZERO, Vec3::NEG_Z, 1.0);
    let forward = Vec3::NEG_Z;
    let initial_face = cube_face(forward);
    let rotated_face = cube_face(inverse_yaw(forward, 90.0));
    assert_ne!(initial_face, rotated_face);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let settings = RenderTargetSettings {
                hdr_format: api::TextureFormat::Rgba8Unorm,
                sample_count: samples,
                render_scale: scale,
                ..Default::default()
            };
            let target = VisibleTarget::new(gpu, &settings);
            let initial = SkyboxPipelineRes::new(
                gpu,
                &fixture.shaders,
                camera_layout,
                &cube,
                1.0,
                0.0,
                &settings,
            )
            .unwrap();
            let context = format!("visible sky samples={samples}, scale={scale}");
            assert_rgb(
                target.draw(gpu, &initial, &camera),
                face_rgb(initial_face, 1.0),
                0.01,
                &context,
            );

            let rotated = SkyboxPipelineRes::new(
                gpu,
                &fixture.shaders,
                camera_layout,
                &cube,
                1.0,
                90.0,
                &settings,
            )
            .unwrap();
            assert_rgb(
                target.draw(gpu, &rotated, &camera),
                face_rgb(rotated_face, 1.0),
                0.01,
                &context,
            );

            initial.update_parameters(gpu, 0.5, 90.0).unwrap();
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

    let prefilter_zero = IblPrefilteredEnv::build_from(gpu, &fixture.shaders, &cube, 0.0).unwrap();
    let prefilter_rotated =
        IblPrefilteredEnv::build_from(gpu, &fixture.shaders, &cube, 90.0).unwrap();
    let specular_zero = cube_centers(
        gpu,
        &prefilter_zero.texture,
        acacia_light3d::ibl_prefilter::PREFILTER_BASE_SIZE,
    );
    let specular_rotated = cube_centers(
        gpu,
        &prefilter_rotated.texture,
        acacia_light3d::ibl_prefilter::PREFILTER_BASE_SIZE,
    );
    let irradiance_zero =
        IblDiffuseIrradiance::build_from(gpu, &fixture.shaders, &cube, 0.0).unwrap();
    let irradiance_rotated =
        IblDiffuseIrradiance::build_from(gpu, &fixture.shaders, &cube, 90.0).unwrap();
    let diffuse_zero = cube_centers(
        gpu,
        &irradiance_zero.texture,
        acacia_light3d::ibl_irradiance::IRRADIANCE_FACE_SIZE,
    );
    let diffuse_rotated = cube_centers(
        gpu,
        &irradiance_rotated.texture,
        acacia_light3d::ibl_irradiance::IRRADIANCE_FACE_SIZE,
    );
    for (face, direction) in FACE_DIRECTIONS.into_iter().enumerate() {
        let source_face = cube_face(inverse_yaw(direction, 90.0));
        let context = format!("IBL cube face {face} must sample source face {source_face}");
        assert_rgb(specular_zero[face], face_rgb(face, 1.0), 0.01, &context);
        assert_rgb(
            specular_rotated[face],
            face_rgb(source_face, 1.0),
            0.01,
            &context,
        );
        assert_rgb(
            diffuse_rotated[face],
            diffuse_zero[source_face],
            0.035,
            &context,
        );
    }
    assert!(
        diffuse_zero[initial_face][1] > diffuse_rotated[initial_face][1] + 0.15,
        "diffuse lighting must visibly turn from yellow toward red: {:?} versus {:?}",
        diffuse_zero[initial_face],
        diffuse_rotated[initial_face],
    );
}

/// The cubemap sky writes its luminance in cd/m² times the camera's
/// pre-exposure, as the light it gives does, and caps what a half-float
/// target cannot store at the largest value it can.
pub fn sky_is_drawn_in_pre_exposed_luminance(fixture: &Fixture) {
    let gpu = &fixture.gpu;
    let source = colored_cube(gpu);
    let cube = source.create_view(&api::TextureViewDescriptor {
        dimension: Some(api::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });
    let camera_layout = fixture
        .groups
        .get_layout(fixture.init.camera_ub.layout)
        .unwrap();
    let (_camera_buffer, camera) = camera_group(fixture, Vec3::ZERO, Vec3::NEG_Z, 0.25);
    let face = cube_face(Vec3::NEG_Z);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let settings = RenderTargetSettings {
                hdr_format: api::TextureFormat::Rgba16Float,
                sample_count: samples,
                render_scale: scale,
                ..Default::default()
            };
            let target = VisibleTarget::new(gpu, &settings);
            let sky = SkyboxPipelineRes::new(
                gpu,
                &fixture.shaders,
                camera_layout,
                &cube,
                3000.0,
                0.0,
                &settings,
            )
            .unwrap();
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

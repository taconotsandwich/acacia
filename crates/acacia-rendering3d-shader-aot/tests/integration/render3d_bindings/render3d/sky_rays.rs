//! The cubemap sky shows each pixel's own direction: every pixel whose ray
//! meets a face clear of its edges shows that face, for a camera turned off
//! every axis and kilometres from the origin.

use acacia_gpu::{GpuDevice, api};
use acacia_material::SkyboxPipelineRes;
use acacia_render::RenderTargetSettings;
use glam::{DVec2, DVec3, Vec3};

use super::fixture::Fixture;
use super::sky_fixture::{
    FACE_COLORS, SOURCE_SIZE, VisibleTarget, camera_group, colored_cube, cube_face,
};

/// Pixels whose ray meets a face within one texel of its edge, in the face's
/// coordinates from -1 to 1, are left out: the sampler blends the
/// neighbouring face there.
const EDGE: f64 = 2.0 / SOURCE_SIZE as f64;
const EYE: Vec3 = Vec3::new(1500.0, 20000.0, -3000.0);
/// 30 degrees from -Z towards +X and 25 degrees up: the edges of the -Z, +X
/// and +Y faces cross the frame.
const AZIMUTH: f64 = 30.0;
const ELEVATION: f64 = 25.0;

pub fn cubemap_sky_follows_each_pixel_ray(fixture: &Fixture) {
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
    let (azimuth, elevation) = (AZIMUTH.to_radians(), ELEVATION.to_radians());
    let forward = DVec3::new(
        elevation.cos() * azimuth.sin(),
        elevation.sin(),
        -elevation.cos() * azimuth.cos(),
    );
    let (_camera_buffer, camera) = camera_group(fixture, EYE, forward.as_vec3(), 1.0);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let settings = RenderTargetSettings {
                hdr_format: api::TextureFormat::Rgba8Unorm,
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
                1.0,
                0.0,
                &settings,
            )
            .unwrap();
            target.render(gpu, &sky, &camera);
            let frame = target.frame(gpu);
            let context = format!("cubemap sky rays samples={samples}, scale={scale}");
            let mut faces = [0usize; 6];
            for y in 0..target.height {
                for x in 0..target.width {
                    let ndc = DVec2::new(
                        (f64::from(x) + 0.5) / f64::from(target.width) * 2.0 - 1.0,
                        1.0 - (f64::from(y) + 0.5) / f64::from(target.height) * 2.0,
                    );
                    let direction = ray(forward, ndc, target.width, target.height);
                    if near_an_edge(direction) {
                        continue;
                    }
                    let face = cube_face(direction.as_vec3());
                    let pixel = frame[(y * target.width + x) as usize];
                    assert!(
                        pixel
                            .iter()
                            .zip(FACE_COLORS[face])
                            .all(|(&actual, expected)| actual.abs_diff(expected) <= 1),
                        "{context}: pixel ({x}, {y}) shows {pixel:?}, not face {face}'s {:?}",
                        FACE_COLORS[face],
                    );
                    faces[face] += 1;
                }
            }
            let checked: usize = faces.iter().sum();
            assert!(
                faces.iter().filter(|&&count| count > 0).count() >= 3
                    && 2 * checked >= (target.width * target.height) as usize,
                "{context}: the frame checks too few faces or pixels: {faces:?}",
            );
        }
    }
}

/// The world direction through `ndc` of a camera looking along `forward`,
/// 90 degrees across vertically at the target's aspect.
fn ray(forward: DVec3, ndc: DVec2, width: u32, height: u32) -> DVec3 {
    let right = forward.cross(DVec3::Y).normalize();
    let up = right.cross(forward);
    let aspect = f64::from(width) / f64::from(height);
    forward + ndc.x * aspect * right + ndc.y * up
}

/// Whether `direction` meets its face within `EDGE` of the face's edge: its
/// second largest component, over its largest, is the face coordinate nearest
/// an edge.
fn near_an_edge(direction: DVec3) -> bool {
    let mut magnitude = direction.abs().to_array();
    magnitude.sort_by(f64::total_cmp);
    magnitude[1] > (1.0 - EDGE) * magnitude[2]
}

impl VisibleTarget {
    /// Every pixel of the target, row by row.
    fn frame(&self, gpu: &GpuDevice) -> Vec<[u8; 4]> {
        let row_bytes = (self.width * 4).next_multiple_of(acacia_gpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = gpu
            .create_buffer(&api::BufferDescriptor {
                label: Some("sky_rays_frame"),
                size: u64::from(row_bytes * self.height),
                usage: api::BufferUsages::COPY_DST | api::BufferUsages::MAP_READ,
            })
            .unwrap();
        let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("sky_rays_frame"),
        });
        encoder.copy_texture_to_buffer(
            api::TexelCopyTextureInfo {
                texture: &self.color,
                mip_level: 0,
                origin: api::Origin3d::default(),
                aspect: api::TextureAspect::All,
            },
            api::TexelCopyBufferInfo {
                buffer: &staging,
                layout: api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: Some(self.height),
                },
            },
            api::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        let submission = gpu.submit(encoder.finish()).unwrap();
        let bytes =
            pollster::block_on(gpu.read_buffer(&staging, 0..staging.size(), Some(submission)))
                .unwrap();
        bytes
            .chunks(row_bytes as usize)
            .flat_map(|row| {
                row[..(self.width * 4) as usize]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
            })
            .collect()
    }
}

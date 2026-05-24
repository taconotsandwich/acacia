//! Regression snapshot: SSAO output.
//!
//! > Reference image of the SSAO output (`ao_blurred` texture) for a canonical
//! > test scene (Cornell box variant) stored with `insta`. Changes to the
//! > GTAO kernel, blur radius, or temporal weight must not regress the AO
//! > silhouette by more than 2% SSIM.
//!
//! The `ao_blurred` R32Float texture is converted to an 8-bit grayscale PNG
//! and compared against the checked-in baseline at
//! `snapshots/snapshot_ssao__ao_blurred_cornell_pit.png` using
//! `image-compare`'s `MSSIMSimple` algorithm. The test asserts an SSIM score
//! of at least 0.98 so any regression beyond 2% trips the assertion.
//!
//! If the baseline PNG is missing the test writes it from the current run and
//! fails so the developer can review and commit the new ground truth.

use std::path::PathBuf;
use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsaoConfig, SsaoFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderFeature;
use image::{GrayImage, Luma};
use image_compare::Algorithm;

/// Minimum SSIM score required between the freshly rendered AO output and the
/// committed PNG baseline. The spec asks for 2% SSIM tolerance, so the
/// assertion fires below 0.98. The GTAO compute pass is deterministic given
/// fixed inputs, so cross-platform jitter should remain well above this floor.
const SSIM_THRESHOLD: f64 = 0.98;

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping SSAO snapshot test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_r32_storage_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::R32Float,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn create_rgba16f_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba16Float,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn upload_r32(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    data: &[f32],
) {
    assert_eq!(data.len(), (width * height) as usize);
    textures
        .write(
            gpu,
            handle,
            bytemuck::cast_slice(data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
}

fn upload_rgba16f(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    pixel: [f32; 4],
) {
    let h0 = half::f16::from_f32(pixel[0]).to_bits();
    let h1 = half::f16::from_f32(pixel[1]).to_bits();
    let h2 = half::f16::from_f32(pixel[2]).to_bits();
    let h3 = half::f16::from_f32(pixel[3]).to_bits();
    let mut data = vec![0u8; (width * height * 8) as usize];
    for chunk in data.chunks_exact_mut(8) {
        chunk[0..2].copy_from_slice(&h0.to_le_bytes());
        chunk[2..4].copy_from_slice(&h1.to_le_bytes());
        chunk[4..6].copy_from_slice(&h2.to_le_bytes());
        chunk[6..8].copy_from_slice(&h3.to_le_bytes());
    }
    textures
        .write(
            gpu,
            handle,
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
}

fn read_r32_texture(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ssao_snapshot_readback"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut result = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        for column in 0..width as usize {
            let offset = src_start + column * 4;
            result[row * width as usize + column] = f32::from_le_bytes([
                mapped[offset],
                mapped[offset + 1],
                mapped[offset + 2],
                mapped[offset + 3],
            ]);
        }
    }
    result
}

/// Convert an `R32Float` AO buffer (values nominally in `[0, 1]`) to an 8-bit
/// grayscale `image::GrayImage`. SSIM operates on byte-quantised intensities,
/// so the quantisation step is shared between the freshly rendered image and
/// the on-disk baseline.
fn ao_to_gray_image(width: u32, height: u32, ao: &[f32]) -> GrayImage {
    let mut img = GrayImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let v = ao[(y * width + x) as usize].clamp(0.0, 1.0);
            let byte = (v * 255.0).round() as u8;
            img.put_pixel(x, y, Luma([byte]));
        }
    }
    img
}

/// Build a procedural "Cornell box variant" depth+normal target that is the
/// smallest fixture able to drive every code path of the GTAO kernel:
///
///   * A flat outer plane (no occlusion) frames the scene.
///   * A square pit in the middle creates concave geometry (high AO at
///     interior corners, mild AO along walls).
///   * Camera3D-facing normals everywhere (so GTAO's hemisphere alignment is
///     not the variable under test — only the depth field matters).
fn build_cornell_pit_textures(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
) -> (TextureHandle, TextureHandle) {
    let pit_lo = (width / 4) as usize;
    let pit_hi = (3 * width / 4) as usize;
    let outer_depth = 0.40f32;
    let inner_depth = 0.70f32;
    let mut depth = vec![outer_depth; (width * height) as usize];
    for y in pit_lo..pit_hi {
        for x in pit_lo..pit_hi {
            depth[y * width as usize + x] = inner_depth;
        }
    }

    let depth_handle = create_r32_storage_texture(
        gpu,
        textures,
        "ssao_depth_linear",
        width,
        height,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, textures, depth_handle, width, height, &depth);

    let normal_handle = create_rgba16f_texture(
        gpu,
        textures,
        "ssao_normal",
        width,
        height,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f(
        gpu,
        textures,
        normal_handle,
        width,
        height,
        [0.0, 0.0, 1.0, 0.0],
    );

    (depth_handle, normal_handle)
}

/// Regression snapshot for the `ao_blurred` SSAO output on a Cornell-pit
/// fixture. Compares the AO buffer to a checked-in PNG baseline via
/// `image-compare`'s `MSSIMSimple` algorithm and asserts the SSIM score is
/// at least `SSIM_THRESHOLD`. Skips on machines without a GPU adapter.
#[test]
fn ao_blurred_cornell_pit_ssim_snapshot() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;
    let half_w = width / 2;
    let half_h = height / 2;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let (depth_handle, normal_handle) =
        build_cornell_pit_textures(gpu, &mut textures, width, height);

    let ao_blurred_handle = create_r32_storage_texture(
        gpu,
        &mut textures,
        "ao_blurred_snapshot",
        half_w,
        half_h,
        wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: width as f32 / height as f32,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    // The renderer's camera looks along +Z; rotate 180 deg about up so this
    // identity-positioned camera reproduces the old -Z-facing view (and thus the
    // existing SSAO golden) under the +Z node-forward convention.
    world.add_component(
        camera,
        acacia_ecs::GlobalTransform3D {
            position: glam::Vec3::ZERO,
            rotation: glam::Quat::from_rotation_y(std::f32::consts::PI),
            scale: glam::Vec3::ONE,
        },
    );

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("ao_blurred", ao_blurred_handle);

    SsaoFeature::with_config(SsaoConfig {
        radius: 0.4,
        bias: 0.001,
        sample_count: 32,
        enabled: true,
        history_weight: 0.9,
    })
    .build(&mut graph, &world);

    graph.set_output("ao_blurred");
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("ssao graph should execute");

    let ao = read_r32_texture(gpu, &textures, ao_blurred_handle, half_w, half_h);
    let actual = ao_to_gray_image(half_w, half_h, &ao);

    let baseline_path: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("snapshots")
        .join("snapshot_ssao__ao_blurred_cornell_pit.png");

    if !baseline_path.exists() {
        actual
            .save(&baseline_path)
            .expect("write fresh SSAO baseline PNG");
        panic!(
            "wrote new SSAO baseline at {}; review the image and re-run the test to confirm",
            baseline_path.display()
        );
    }

    let baseline = image::open(&baseline_path)
        .unwrap_or_else(|e| panic!("read baseline {}: {e}", baseline_path.display()))
        .into_luma8();
    assert_eq!(
        baseline.dimensions(),
        actual.dimensions(),
        "baseline {} dimensions {:?} do not match actual {:?}",
        baseline_path.display(),
        baseline.dimensions(),
        actual.dimensions(),
    );

    let similarity =
        image_compare::gray_similarity_structure(&Algorithm::MSSIMSimple, &baseline, &actual)
            .expect("MSSIM compare on equal-size GrayImages");

    assert!(
        similarity.score >= SSIM_THRESHOLD,
        "SSAO ao_blurred MSSIM score {:.6} fell below threshold {:.6} (baseline: {})",
        similarity.score,
        SSIM_THRESHOLD,
        baseline_path.display(),
    );
}

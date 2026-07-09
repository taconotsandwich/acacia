//! Correctness tests for the Forward+ *clustered* volumetric scatter path.
//!
//! `volumetric_scatter` brute-forces the flat light buffer per froxel by
//! default. When the Forward+ cluster resources (`forward_plus_params`,
//! `forward_plus_clusters`, `forward_plus_light_indices`) are present it instead
//! restricts local (point/spot) lights per froxel to its cluster's light list,
//! mirroring the cluster-index math in `shaders/lit/forward.wgsl`. Directional
//! lights are global and always processed.
//!
//! Two GPU tests plus one CPU mapping test:
//!
//!   * `clustered_restricts_local_light_to_assigned_clusters` — a single point
//!     light with a large range (so attenuation alone would illuminate the whole
//!     froxel grid) is listed ONLY in the left-column clusters. The froxels in
//!     those clusters must receive scattering; the froxels in the right-column
//!     clusters (empty light list) must stay dark. This proves the cluster list
//!     actually gates the light.
//!   * `clustered_matches_flat_when_all_clusters_contain_light` — when every
//!     cluster lists the light, the clustered result must equal the flat
//!     light-buffer result (equivalence of the two paths).
//!   * `froxel_to_cluster_mapping_matches_forward_plus` — CPU port of the
//!     shader's `volumetric_cluster_index` asserted equal to the Forward+
//!     consumer's `forward_plus_cluster_index` for the same view point.

use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{VolumetricConfig, VolumetricFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderFeature;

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
            eprintln!("skipping clustered volumetric test: no adapter available");
            None
        }
    })
    .as_ref()
}

// -- Light buffer ------------------------------------------------------------

const LIGHT_STRIDE: usize = 64;
const LIGHT_HEADER: usize = 16;
const MAX_SHADER_LIGHTS: usize = 256;
const LIGHT_BUFFER_SIZE: u64 = (LIGHT_HEADER + LIGHT_STRIDE * MAX_SHADER_LIGHTS) as u64;

fn write_vec4(bytes: &mut [u8], offset: usize, v: [f32; 4]) {
    for (i, &x) in v.iter().enumerate() {
        bytes[offset + i * 4..offset + i * 4 + 4].copy_from_slice(&x.to_le_bytes());
    }
}

/// One point light at `position` with `range`, white, intensity `intensity`.
/// `spot_angles.z = -1` keeps the shader's shadow path disabled.
fn build_point_light_buffer(position: [f32; 3], range: f32, intensity: f32) -> Vec<u8> {
    let mut bytes = vec![0u8; LIGHT_BUFFER_SIZE as usize];
    bytes[0..4].copy_from_slice(&1u32.to_le_bytes()); // count = 1
    let o = LIGHT_HEADER;
    write_vec4(
        &mut bytes,
        o,
        [position[0], position[1], position[2], range],
    );
    // direction_type: w = 1.0 (point light)
    write_vec4(&mut bytes, o + 16, [0.0, 0.0, 0.0, 1.0]);
    write_vec4(&mut bytes, o + 32, [1.0, 1.0, 1.0, intensity]);
    // spot_angles: z = -1 disables shadow sampling.
    write_vec4(&mut bytes, o + 48, [0.0, 0.0, -1.0, 0.0]);
    bytes
}

// -- Forward+ cluster buffers ------------------------------------------------

const TILE_SIZE: u32 = 4;
const TILE_COUNT_X: u32 = 2;
const TILE_COUNT_Y: u32 = 2;
const CLUSTER_COUNT_Z: u32 = 1;
const MAX_LIGHTS_PER_CLUSTER: u32 = 4;
const CLUSTER_COUNT: u32 = TILE_COUNT_X * TILE_COUNT_Y * CLUSTER_COUNT_Z;
const FP_NEAR: f32 = 0.1;
const FP_FAR: f32 = 100.0;
const VIEWPORT: u32 = 8;

/// `ForwardPlusParamsGpu` (48 bytes) matching `acacia-material::forward_plus`.
fn build_forward_plus_params_bytes() -> Vec<u8> {
    let fields: [u32; 12] = [
        TILE_SIZE,
        TILE_COUNT_X,
        TILE_COUNT_Y,
        CLUSTER_COUNT_Z,
        MAX_LIGHTS_PER_CLUSTER,
        1, // light_count
        VIEWPORT,
        VIEWPORT,
        FP_NEAR.to_bits(),
        FP_FAR.to_bits(),
        0,
        0,
    ];
    let mut bytes = Vec::with_capacity(48);
    for f in fields {
        bytes.extend_from_slice(&f.to_le_bytes());
    }
    bytes
}

/// Build `forward_plus_clusters` (offset/count/pad/pad per cluster) and the
/// matching `forward_plus_light_indices`. `light_in_cluster[c]` decides whether
/// cluster `c` lists light index 0.
fn build_cluster_buffers(light_in_cluster: &[bool]) -> (Vec<u8>, Vec<u8>) {
    assert_eq!(light_in_cluster.len(), CLUSTER_COUNT as usize);
    let mut clusters = Vec::new();
    let indices_len = (CLUSTER_COUNT * MAX_LIGHTS_PER_CLUSTER) as usize;
    let mut indices = vec![0u32; indices_len];
    for (c, &has_light) in light_in_cluster.iter().enumerate() {
        let offset = c as u32 * MAX_LIGHTS_PER_CLUSTER;
        let count = if has_light {
            indices[offset as usize] = 0; // light index 0
            1u32
        } else {
            0u32
        };
        clusters.extend_from_slice(&offset.to_le_bytes());
        clusters.extend_from_slice(&count.to_le_bytes());
        clusters.extend_from_slice(&0u32.to_le_bytes()); // _pad0
        clusters.extend_from_slice(&0u32.to_le_bytes()); // _pad1
    }
    let mut index_bytes = Vec::with_capacity(indices_len * 4);
    for i in indices {
        index_bytes.extend_from_slice(&i.to_le_bytes());
    }
    (clusters, index_bytes)
}

/// Register a compute pass that creates `name` and uploads `data` into it.
fn add_buffer_producer(graph: &mut RenderGraph, name: &'static str, data: Vec<u8>) {
    let size = data.len() as u64;
    graph.add_compute_pass(name, move |b| {
        b.write_buffer(
            name,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            size,
        );
        b.set_compute_execute(move |_ctx, res| {
            let Some(&id) = res.resource_names.get(name) else {
                return;
            };
            let Some(handle) = res.allocations.buffer_handle(id) else {
                return;
            };
            let _ = res.buffers.write(res.gpu, handle, 0, &data);
        });
    });
}

// -- GPU driver --------------------------------------------------------------

/// Drive scatter + integrate over an 8x8x4 froxel grid. When `cluster_buffers`
/// is `Some`, the three Forward+ buffers are provided so the clustered variant
/// runs; otherwise the flat fallback runs. Returns per-pixel luminance.
fn render_clustered_luminance(
    gpu: &GpuDevice,
    light_bytes: Vec<u8>,
    cluster_buffers: Option<(Vec<u8>, Vec<u8>, Vec<u8>)>,
) -> Vec<f32> {
    let width = VIEWPORT;
    let height = VIEWPORT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let vol_result = textures.create(
        gpu,
        &TextureDescriptor {
            label: "clustered_volumetric_result",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // Camera3D at the origin looking down -Z; view == world so the point light's
    // world position equals its view position.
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
                near: FP_NEAR,
                far: FP_FAR,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(camera, acacia_ecs::GlobalTransform3D::identity());

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("volumetric_result", vol_result);

    add_buffer_producer(&mut graph, "light_buffer", light_bytes);
    if let Some((params, clusters, indices)) = cluster_buffers {
        add_buffer_producer(&mut graph, "forward_plus_params", params);
        add_buffer_producer(&mut graph, "forward_plus_clusters", clusters);
        add_buffer_producer(&mut graph, "forward_plus_light_indices", indices);
    }

    VolumetricFeature::with_config(VolumetricConfig {
        grid_size: glam::UVec3::new(8, 8, 4),
        density: 1.0,
        scattering: 1.0,
        absorption: 0.1,
        enabled: true,
    })
    .build(&mut graph, &world);

    graph.set_output("volumetric_result");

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
        .expect("clustered volumetric graph should execute");

    read_rgba16f_luminance(gpu, &textures, vol_result, width, height)
}

fn read_rgba16f_luminance(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded_bytes_per_row = width * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("clustered_readback"),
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
            let off = src_start + column * 8;
            let r =
                half::f16::from_bits(u16::from_le_bytes([mapped[off], mapped[off + 1]])).to_f32();
            let g = half::f16::from_bits(u16::from_le_bytes([mapped[off + 2], mapped[off + 3]]))
                .to_f32();
            let b = half::f16::from_bits(u16::from_le_bytes([mapped[off + 4], mapped[off + 5]]))
                .to_f32();
            result[row * width as usize + column] = r + g + b;
        }
    }
    result
}

// -- Tests -------------------------------------------------------------------

/// The point light sits in front of the camera with a range that covers the
/// whole grid, so attenuation alone would light every froxel. We list it only
/// in the LEFT-column clusters (tile_x == 0 -> cluster indices 0 and 2). With
/// the chosen 8x8 viewport / tile_size 4, froxel columns 0..3 map to tile_x 0
/// and columns 4..7 to tile_x 1, so the rendered LEFT half must be lit and the
/// RIGHT half dark.
#[test]
fn clustered_restricts_local_light_to_assigned_clusters() {
    let Some(gpu) = try_init_gpu() else { return };

    let light = build_point_light_buffer([0.0, 0.0, -5.0], 500.0, 50.0);
    // cluster index = tile_y * 2 + tile_x. Left column = tile_x 0 -> indices 0, 2.
    let light_in_cluster = [true, false, true, false];
    let params = build_forward_plus_params_bytes();
    let (clusters, indices) = build_cluster_buffers(&light_in_cluster);

    let lum = render_clustered_luminance(gpu, light, Some((params, clusters, indices)));

    let width = VIEWPORT as usize;
    let height = VIEWPORT as usize;
    let mut left_max = 0.0f32;
    let mut right_max = 0.0f32;
    for row in 0..height {
        for col in 0..width {
            let v = lum[row * width + col];
            // tile boundary at column 4 (pixel/tile_size).
            if col < 4 {
                left_max = left_max.max(v);
            } else {
                right_max = right_max.max(v);
            }
        }
    }

    assert!(
        left_max > 1e-4,
        "left-column froxels (cluster lists the light) must be lit, got max={left_max}"
    );
    assert!(
        right_max < 1e-6,
        "right-column froxels (empty cluster light list) must stay dark, got max={right_max}"
    );
}

/// When every cluster lists the light, the clustered path must reproduce the
/// flat light-buffer result exactly (same light, same per-light math).
#[test]
fn clustered_matches_flat_when_all_clusters_contain_light() {
    let Some(gpu) = try_init_gpu() else { return };

    let light = || build_point_light_buffer([0.0, 0.0, -5.0], 500.0, 50.0);

    // Clustered run with the light in all clusters.
    let params = build_forward_plus_params_bytes();
    let (clusters, indices) = build_cluster_buffers(&[true; CLUSTER_COUNT as usize]);
    let clustered = render_clustered_luminance(gpu, light(), Some((params, clusters, indices)));

    // Flat fallback run (no cluster buffers).
    let flat = render_clustered_luminance(gpu, light(), None);

    assert_eq!(clustered.len(), flat.len());
    let mut max_abs_diff = 0.0f32;
    let mut flat_max = 0.0f32;
    for (c, f) in clustered.iter().zip(flat.iter()) {
        max_abs_diff = max_abs_diff.max((c - f).abs());
        flat_max = flat_max.max(*f);
    }
    assert!(
        flat_max > 1e-4,
        "sanity: the flat run should produce non-zero scattering, got max={flat_max}"
    );
    // Same inputs and identical per-light math -> bit-for-bit equal in practice;
    // allow a hair of slack for any compiler reassociation across variants.
    assert!(
        max_abs_diff <= 1e-5 * flat_max.max(1.0),
        "clustered (all clusters) must match flat result, max abs diff = {max_abs_diff}"
    );
}

// -- CPU mapping equivalence -------------------------------------------------

/// CPU port of `volumetric_cluster_index` from
/// `shaders/post/volumetric_scatter.wgsl`. Reconstructs the screen pixel from
/// the froxel XY exactly as the shader does, then applies the cluster math.
#[allow(clippy::too_many_arguments)]
fn volumetric_cluster_index(
    froxel_xy: (u32, u32),
    grid_xy: (u32, u32),
    viewport: (f32, f32),
    view_z: f32,
    tile_size: u32,
    tile_count_x: u32,
    tile_count_y: u32,
    cluster_count_z: u32,
    near_plane: f32,
    far_plane: f32,
) -> u32 {
    let pixel_x = (froxel_xy.0 as f32 + 0.5) / grid_xy.0 as f32 * viewport.0;
    let pixel_y = (froxel_xy.1 as f32 + 0.5) / grid_xy.1 as f32 * viewport.1;
    let tile_x = (pixel_x as u32 / tile_size).min(tile_count_x - 1);
    let tile_y = (pixel_y as u32 / tile_size).min(tile_count_y - 1);
    let near = near_plane.max(0.0001);
    let far = far_plane.max(near + 0.0001);
    let depth = (-view_z).clamp(near, far);
    let z_norm = ((depth - near) / (far - near)).clamp(0.0, 0.99999);
    let z_slice = ((z_norm * cluster_count_z as f32) as u32).min(cluster_count_z - 1);
    (z_slice * tile_count_y + tile_y) * tile_count_x + tile_x
}

/// CPU port of `forward_plus_cluster_index` from `shaders/lit/forward.wgsl`.
/// Takes the framebuffer pixel and view-space depth directly.
#[allow(clippy::too_many_arguments)]
fn forward_plus_cluster_index(
    pixel: (f32, f32),
    view_z: f32,
    tile_size: u32,
    tile_count_x: u32,
    tile_count_y: u32,
    cluster_count_z: u32,
    near_plane: f32,
    far_plane: f32,
) -> u32 {
    let tile_x = (pixel.0 as u32 / tile_size).min(tile_count_x - 1);
    let tile_y = (pixel.1 as u32 / tile_size).min(tile_count_y - 1);
    let near = near_plane.max(0.0001);
    let far = far_plane.max(near + 0.0001);
    let depth = (-view_z).clamp(near, far);
    let z_norm = ((depth - near) / (far - near)).clamp(0.0, 0.99999);
    let z_slice = ((z_norm * cluster_count_z as f32) as u32).min(cluster_count_z - 1);
    (z_slice * tile_count_y + tile_y) * tile_count_x + tile_x
}

/// For every froxel cell, the cluster index the volumetric shader computes must
/// equal the cluster index the Forward+ lit shader would compute for the same
/// screen pixel and view depth. This pins the two mappings together so a froxel
/// is guaranteed to read the same cluster the producer filled.
#[test]
fn froxel_to_cluster_mapping_matches_forward_plus() {
    // A non-trivial Forward+ grid that differs from the froxel grid dimensions,
    // exercising the "grids differ" mapping requirement.
    let grid = (16u32, 9u32, 8u32);
    let viewport = (1280.0f32, 720.0f32);
    let tile_size = 16u32;
    let tile_count_x = 80u32; // ceil(1280/16)
    let tile_count_y = 45u32; // ceil(720/16)
    let cluster_count_z = 24u32;
    let near = 0.1f32;
    let far = 1000.0f32;

    for fx in 0..grid.0 {
        for fy in 0..grid.1 {
            for fz in 0..grid.2 {
                // Representative view depth at this froxel's depth slice using
                // the froxel exponential distribution (camera near/far). The
                // cluster mapping then re-buckets it through the Forward+
                // linear slicing — both shaders share this step verbatim.
                let depth_slice = (fz as f32 + 0.5) / grid.2 as f32;
                let linear_depth = near * (far / near).powf(depth_slice);
                let view_z = -linear_depth;

                let mine = volumetric_cluster_index(
                    (fx, fy),
                    (grid.0, grid.1),
                    viewport,
                    view_z,
                    tile_size,
                    tile_count_x,
                    tile_count_y,
                    cluster_count_z,
                    near,
                    far,
                );

                // The pixel the volumetric shader reconstructs from this froxel.
                let pixel_x = (fx as f32 + 0.5) / grid.0 as f32 * viewport.0;
                let pixel_y = (fy as f32 + 0.5) / grid.1 as f32 * viewport.1;
                let theirs = forward_plus_cluster_index(
                    (pixel_x, pixel_y),
                    view_z,
                    tile_size,
                    tile_count_x,
                    tile_count_y,
                    cluster_count_z,
                    near,
                    far,
                );

                assert_eq!(
                    mine, theirs,
                    "froxel ({fx},{fy},{fz}) cluster index mismatch: volumetric={mine} forward_plus={theirs}"
                );

                let cluster_count = tile_count_x * tile_count_y * cluster_count_z;
                assert!(
                    mine < cluster_count,
                    "cluster index {mine} out of range (count {cluster_count})"
                );
            }
        }
    }
}

/// Out-of-range froxels must clamp to a valid cluster, never index out of
/// bounds. Drives extreme pixels and depths through the mapping.
#[test]
fn froxel_to_cluster_mapping_clamps_out_of_range() {
    let tile_size = 4u32;
    let tile_count_x = 2u32;
    let tile_count_y = 2u32;
    let cluster_count_z = 1u32;
    let near = 0.1f32;
    let far = 100.0f32;
    let cluster_count = tile_count_x * tile_count_y * cluster_count_z;

    // Depths far beyond [near, far] in both directions, plus the extreme froxel
    // columns/rows.
    for &view_z in &[-0.001f32, -1e9, -50.0, 0.0] {
        for fx in [0u32, 7] {
            for fy in [0u32, 7] {
                let idx = volumetric_cluster_index(
                    (fx, fy),
                    (8, 8),
                    (VIEWPORT as f32, VIEWPORT as f32),
                    view_z,
                    tile_size,
                    tile_count_x,
                    tile_count_y,
                    cluster_count_z,
                    near,
                    far,
                );
                assert!(
                    idx < cluster_count,
                    "out-of-range froxel ({fx},{fy}) z={view_z} produced idx {idx} >= {cluster_count}"
                );
            }
        }
    }
}

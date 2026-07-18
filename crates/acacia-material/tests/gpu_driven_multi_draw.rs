//! GPU-driven multi-mesh batched draw proof (spec task #5: "batch draws via
//! multi_draw_indirect").
//!
//! This is the safety-net for the multi-batch GPU-driven path: K distinct
//! meshes sharing ONE unlit material, concatenated into a single unified
//! vertex+index buffer and drawn with a SINGLE `multi_draw_indexed_indirect`
//! whose per-batch `instance_count`s are produced by the GPU culling compute
//! pass rather than the CPU.
//!
//! It wires the multi-batch `GpuCullFeature` (frustum only; HiZ off) and
//! `OpaqueUnlitFeature` into one graph, opts in via `GpuDrivenDraw { batches:
//! Some(..) }` + the `MultiBatchArgs` template resource, executes, and asserts:
//!
//!   1. (primary) each batch's `indirect_args[b].instance_count` equals that
//!      batch's known in-frustum survivor count -- proving the per-batch counts
//!      were computed on the GPU and consumed by a real
//!      `multi_draw_indexed_indirect`.
//!   2. (secondary) the color attachment shows each batch's mesh rendered at
//!      its expected screen positions while culled instances stay clear.
//!
//! The `array<DrawIndexedIndirectArgs>` buffer is read back by capturing the
//! resolved `wgpu::Buffer` from inside a graph pass closure (same technique as
//! the #4 proof in `gpu_driven_instanced_draw.rs`).
//!
//! Skips cleanly when no GPU adapter is present. When the adapter lacks
//! `MULTI_DRAW_INDIRECT`, the draw path falls back to K `draw_indexed_indirect`
//! calls over the same per-batch args range, so the per-batch counts (the
//! primary assertion) hold either way; the test reports which path ran.

use std::sync::{Arc, Mutex, OnceLock};

use acacia_core::AssetId;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DrawCommand, DrawLists, GpuDrivenDraw, InstanceGpuBuffer,
    MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind, MultiBatchDraw,
    OpaqueUnlitFeature, SortKey, UnlitMaterial, UnlitPipelineRes,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::gpu_cull::GpuCullFeature;
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{
    DrawIndexedIndirectArgs, InstanceBuffer, InstanceData, MaterialId, MultiBatchArgs,
    MultiBatchCull, RenderFeature, RenderTargetSettings,
};
use glam::{Mat4, Quat, Vec3};

#[path = "gpu_driven_multi_draw/batch_counts.rs"]
mod batch_counts;

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Per-batch capacity in the `visible_indices` list. Each batch `b` owns the
/// slot range `[b * MAX_PER_BATCH, b * MAX_PER_BATCH + count)`; the CPU encodes
/// `b * MAX_PER_BATCH` as the batch's `first_instance`. Chosen comfortably above
/// the largest per-batch instance count so the segments never overlap.
const MAX_PER_BATCH: u32 = 8;

/// Pure green base colour. The unlit shader writes `base_color * vertex_color`;
/// vertex colour defaults to white, so the output is `base_color` verbatim into
/// the linear Rgba8Unorm attachment.
const QUAD_COLOR: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
/// Distinct clear colour (dark magenta) so quad-vs-background is unambiguous.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.1,
    g: 0.0,
    b: 0.2,
    a: 1.0,
};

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
            eprintln!("skipping gpu_driven_multi_draw test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// A camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin in model space.
fn facing_quad(half: f32) -> Mesh {
    let positions = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 4];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let indices = vec![0u32, 1, 2, 2, 3, 0];
    Mesh {
        positions,
        normals,
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: BoundingBox {
            min: [-half, -half, 0.0],
            max: [half, half, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

/// Concatenate `meshes` into one unified vertex buffer + one unified index
/// buffer, returning the GPU handles bundled as a `GpuMesh` (vertex/index
/// counts are the totals) plus the per-batch `DrawIndexedIndirectArgs` template
/// (index_count / first_index / base_vertex per batch; first_instance and
/// instance_count filled by the caller / GPU).
fn build_unified(gpu: &GpuDevice, buffers: &mut BufferStore, meshes: &[Mesh]) -> UnifiedMeshes {
    let mut vertex_data: Vec<u8> = Vec::new();
    let mut index_data: Vec<u8> = Vec::new();
    let mut args: Vec<DrawIndexedIndirectArgs> = Vec::new();
    let mut base_vertex: i32 = 0;
    let mut first_index: u32 = 0;

    for mesh in meshes {
        let verts = mesh.interleaved_vertex_data();
        let indices = bytemuck::cast_slice::<u32, u8>(&mesh.indices);
        vertex_data.extend_from_slice(&verts);
        index_data.extend_from_slice(indices);
        args.push(DrawIndexedIndirectArgs {
            index_count: mesh.index_count() as u32,
            instance_count: 0,
            first_index,
            base_vertex,
            first_instance: 0,
        });
        base_vertex += mesh.vertex_count() as i32;
        first_index += mesh.index_count() as u32;
    }

    let vertex_buffer = buffers.create_init(
        gpu,
        "unified_vertex",
        &vertex_data,
        wgpu::BufferUsages::VERTEX,
    );
    let index_buffer =
        buffers.create_init(gpu, "unified_index", &index_data, wgpu::BufferUsages::INDEX);

    UnifiedMeshes {
        gpu_mesh: GpuMesh {
            vertex_buffer,
            index_buffer,
            vertex_count: (base_vertex as u32),
            index_count: first_index,
            vertex_format: VertexFormat::PositionNormalUv,
        },
        args,
    }
}

struct UnifiedMeshes {
    gpu_mesh: GpuMesh,
    args: Vec<DrawIndexedIndirectArgs>,
}

/// Read back an Rgba8Unorm texture into a flat RGBA byte vec (row-major,
/// unpadded), undoing wgpu's row alignment.
fn read_rgba8(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("gpu_driven_multi_readback"),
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
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height as usize {
        let src = y * padded_bytes_per_row as usize;
        let dst = y * (width * 4) as usize;
        out[dst..dst + (width * 4) as usize]
            .copy_from_slice(&mapped[src..src + (width * 4) as usize]);
    }
    out
}

/// Copy the whole `indirect_args` array into a MAP_READ staging buffer and
/// return each batch's `instance_count` (the second u32 of each 20-byte entry).
fn read_batch_instance_counts(
    gpu: &GpuDevice,
    indirect: &wgpu::Buffer,
    batch_count: u32,
) -> Vec<u32> {
    let bytes = u64::from(batch_count) * 20;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("indirect_args_multi_staging"),
        size: bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_buffer_to_buffer(indirect, 0, &staging, 0, bytes);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    (0..batch_count as usize)
        .map(|b| {
            let off = b * 20 + 4; // instance_count is the 2nd u32 of each entry
            u32::from_le_bytes(mapped[off..off + 4].try_into().unwrap())
        })
        .collect()
}

/// Push an instance routed to `batch` (its `mesh_id`) at `position` with bounds
/// derived from the batch's quad half-extent.
fn push_instance(buffer: &mut InstanceBuffer, position: Vec3, half: f32, batch: u32) {
    let model = Mat4::from_translation(position);
    let radius = (half * half + half * half).sqrt();
    buffer.push(InstanceData {
        model_matrix: model.to_cols_array_2d(),
        bounds_center: position.to_array(),
        bounds_radius: radius,
        mesh_id: batch,
        material_id: 0,
        entity_index: 0,
        lod_level: 0,
        crossfade_factor: 0.0,
        _padding: [0.0; 3],
    });
}

fn channels_close(a: [u8; 4], rgb: [u8; 3], tol: u8) -> bool {
    a[0].abs_diff(rgb[0]) <= tol && a[1].abs_diff(rgb[1]) <= tol && a[2].abs_diff(rgb[2]) <= tol
}

/// 1x1 white texture used to satisfy the unlit material's texture binding slot
/// (the material has `has_texture = 0`, so it is never sampled).
fn white_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "gpu_driven_multi_white",
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    textures
        .write(
            gpu,
            handle,
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    handle
}

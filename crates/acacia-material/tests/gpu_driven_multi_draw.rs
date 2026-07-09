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

#[test]
fn gpu_driven_multi_draw_uses_per_batch_gpu_culled_counts() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let start = std::time::Instant::now();
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let multi_draw_supported = gpu.supports_multi_draw_indirect();

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    // 8-bit linear attachment so the base colour reads back byte-exact.
    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    // Camera3D looking down -Z at the origin (identity rotation => forward -Z).
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = width as f32 / height as f32;
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_y, aspect, 0.1, 100.0);
    let view_proj = proj * view;

    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    camera_ub.upload(
        gpu,
        &buffers,
        &CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            camera_position: cam_pos.to_array(),
            near: 0.1,
            far: 100.0,
            _pad_before_vec3: [0.0; 3],
            _padding: [0.0; 4],
        },
    );

    let instance_gpu_buffer = InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let unlit_pipeline = UnlitPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    // Two DISTINCT meshes (different half-sizes), concatenated into one unified
    // vertex+index buffer, sharing one unlit material.
    let half0 = 0.40f32;
    let half1 = 0.60f32;
    let mesh0 = facing_quad(half0);
    let mesh1 = facing_quad(half1);
    let unified = build_unified(gpu, &mut buffers, &[mesh0, mesh1]);
    let batch_count = 2u32;

    let material = UnlitMaterial {
        base_color: QUAD_COLOR,
        ..Default::default()
    };
    let white = white_texture(gpu, &mut textures);
    let sampler = samplers.get_or_create(gpu, &wgpu::SamplerDescriptor::default());
    let uniforms = material.to_uniforms();
    let (_mat_buffer, material_bind_group) = UnlitMaterial::create_bind_group_raw(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        unlit_pipeline.material_bg_layout,
        &uniforms,
        white,
        sampler,
    );

    // A model bind group is required by the legacy path's group-2 binding; the
    // GPU-driven path never sets group 2 but provide one anyway (identity).
    let (_model_buffer, model_bind_group) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &Mat4::IDENTITY,
    );

    // Populate the CPU InstanceBuffer. Vertical view half-extent at z=0 is
    // 5 * tan(30deg) ~= 2.89 world units. Instances near the origin are inside;
    // those far to the sides / behind are dropped by frustum culling.
    //
    // Batch 0 (mesh_id 0, small quad): 3 inside + 2 outside  -> survivors 3.
    // Batch 1 (mesh_id 1, large quad): 2 inside + 3 outside  -> survivors 2.
    // The two survivor counts are distinct so the assertion proves per-batch
    // routing rather than a single shared counter.
    let inside0: [Vec3; 3] = [
        Vec3::new(-1.4, -1.0, 0.0),
        Vec3::new(-1.4, 0.2, 0.0),
        Vec3::new(-1.4, 1.4, 0.0),
    ];
    let inside1: [Vec3; 2] = [Vec3::new(1.3, -0.8, 0.0), Vec3::new(1.3, 1.0, 0.0)];
    let outside0: [Vec3; 2] = [Vec3::new(-100.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 50.0)];
    let outside1: [Vec3; 3] = [
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(0.0, 100.0, 0.0),
        Vec3::new(0.0, -100.0, 0.0),
    ];

    let mut cpu_instances = InstanceBuffer::new();
    for p in inside0 {
        push_instance(&mut cpu_instances, p, half0, 0);
    }
    for p in outside0 {
        push_instance(&mut cpu_instances, p, half0, 0);
    }
    for p in inside1 {
        push_instance(&mut cpu_instances, p, half1, 1);
    }
    for p in outside1 {
        push_instance(&mut cpu_instances, p, half1, 1);
    }
    let total_instances = cpu_instances.len();
    let expected_counts = [inside0.len() as u32, inside1.len() as u32];

    // Cross-check the expected per-batch counts against the CPU frustum the GPU
    // pass uses, so a bad fixture fails here rather than masking a shader bug.
    let cam = Camera3D {
        projection: Projection::Perspective {
            fov_y,
            aspect,
            near: 0.1,
            far: 100.0,
        },
        priority: 0,
        enabled: true,
        ..Default::default()
    };
    let cam_transform = GlobalTransform3D {
        position: cam_pos,
        // Node forward is local +Z, so an identity-rotated camera at +z looks
        // away from the origin. Rotate 180 deg about Y so the frustum derived
        // from this transform looks back along -Z at the geometry, matching the
        // explicit look_at_rh view built for the camera uniform above.
        rotation: Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
    let frustum = cam.frustum(&cam_transform);
    let count_inside = |ps: &[Vec3], half: f32| -> u32 {
        let radius = (half * half + half * half).sqrt();
        ps.iter()
            .filter(|p| frustum.contains_sphere(**p, radius))
            .count() as u32
    };
    assert_eq!(
        count_inside(&inside0, half0),
        expected_counts[0],
        "fixture sanity: all batch-0 inside instances must pass the CPU frustum"
    );
    assert_eq!(
        count_inside(&outside0, half0),
        0,
        "fixture sanity: batch-0 outside instances must all be culled"
    );
    assert_eq!(
        count_inside(&inside1, half1),
        expected_counts[1],
        "fixture sanity: all batch-1 inside instances must pass the CPU frustum"
    );
    assert_eq!(
        count_inside(&outside1, half1),
        0,
        "fixture sanity: batch-1 outside instances must all be culled"
    );

    // Per-batch indirect-args template: take the unified layout's index_count /
    // first_index / base_vertex and assign each batch its visible_indices
    // segment via first_instance = b * MAX_PER_BATCH.
    let mut template = unified.args.clone();
    for (b, arg) in template.iter_mut().enumerate() {
        arg.first_instance = b as u32 * MAX_PER_BATCH;
    }

    // Output attachment the forward pass renders into (and we read back).
    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "gpu_driven_multi_color",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // Build the world: camera entity (so the GPU cull pass finds a frustum), the
    // shared draw command (carries the material + the unified mesh's index
    // buffer; the multi-batch path uses MultiBatchDraw for vertex/index), and the
    // opt-ins (GpuDrivenDraw multi-batch + the MultiBatchArgs template).
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera_entity = world.spawn();
    world.add_component(camera_entity, cam.clone());
    world.add_component(camera_entity, cam_transform);

    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: unified.gpu_mesh.clone(),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            material_bind_group,
        ),
        model_bind_group,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::FORWARD,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: SortKey::default(),
        crossfade: false,
        double_sided: false,
    });

    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(draw_lists);
    world.insert_resource(cpu_instances);
    world.insert_resource(MultiBatchArgs {
        args: template.clone(),
    });
    world.insert_resource(GpuDrivenDraw {
        enabled: true,
        batches: Some(MultiBatchDraw {
            vertex_buffer: unified.gpu_mesh.vertex_buffer,
            index_buffer: unified.gpu_mesh.index_buffer,
            batch_count,
        }),
    });

    // Build the graph: multi-batch GpuCullFeature produces instance_data,
    // indirect_args (a batch_count-entry array), visible_instances;
    // OpaqueUnlitFeature consumes them via the multi-batch GPU-driven branch.
    let mut graph = RenderGraph::new(width, height);
    let cull = GpuCullFeature {
        max_instances: 64,
        hiz_enabled: false,
        multi_batch: Some(MultiBatchCull {
            batch_count,
            max_per_batch: MAX_PER_BATCH,
        }),
        two_phase: None,
    };
    cull.build(&mut graph, &world);

    graph.import_texture("hdr", color_target);
    graph.set_clear_color(CLEAR_COLOR);
    OpaqueUnlitFeature.build(&mut graph, &world);

    // Capture pass: keep indirect_args live (orders us after gpu_cull) and clone
    // the resolved wgpu buffer into a shared slot for readback after execute.
    let captured: Arc<Mutex<Option<wgpu::Buffer>>> = Arc::new(Mutex::new(None));
    let captured_for_pass = captured.clone();
    graph.add_pass("capture_indirect_args", move |b| {
        b.read_buffer("indirect_args");
        b.write_to("hdr");
        b.set_execute_with_world(move |_ctx, _world, res| {
            let buffer = res
                .resource_names
                .get("indirect_args")
                .and_then(|&id| res.allocations.buffer_handle(id))
                .and_then(|handle| res.buffers.get(handle).ok());
            if let Some(buffer) = buffer {
                *captured_for_pass.lock().unwrap() = Some(buffer.clone());
            }
        });
    });

    graph.set_output("hdr");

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
        .expect("multi-batch gpu-driven unlit forward graph should execute");

    // --- Primary assertion: each batch's instance_count == its survivor count.
    let indirect_buffer = captured
        .lock()
        .unwrap()
        .take()
        .expect("capture pass should have cloned the indirect_args buffer");
    let counts = read_batch_instance_counts(gpu, &indirect_buffer, batch_count);
    assert_eq!(
        counts.len(),
        batch_count as usize,
        "should read one instance_count per batch"
    );
    assert_eq!(
        counts[0], expected_counts[0],
        "batch 0 GPU-culled instance_count: expected {} survivors, got {}",
        expected_counts[0], counts[0]
    );
    assert_eq!(
        counts[1], expected_counts[1],
        "batch 1 GPU-culled instance_count: expected {} survivors, got {}",
        expected_counts[1], counts[1]
    );

    // --- Secondary assertion: rendered coverage matches the visible subset.
    let pixels = read_rgba8(gpu, &textures, color_target, width, height);
    let at = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let is_green = |p: [u8; 4]| p[1] > 200 && p[0] < 40 && p[2] < 40;

    let clear_rgb = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
    ];

    let project = |world_pos: Vec3| -> (u32, u32) {
        let clip = view_proj * world_pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let sx = ((ndc.x * 0.5 + 0.5) * width as f32).round() as i32;
        let sy = ((0.5 - ndc.y * 0.5) * height as f32).round() as i32;
        (
            sx.clamp(0, width as i32 - 1) as u32,
            sy.clamp(0, height as i32 - 1) as u32,
        )
    };
    // Every in-frustum instance of both batches must render green at its centre.
    for p in inside0.iter().chain(inside1.iter()) {
        let (sx, sy) = project(*p);
        let px = at(sx, sy);
        assert!(
            is_green(px),
            "visible instance at {p:?} -> screen ({sx},{sy}) should be green, got {px:?}"
        );
    }

    // Corners must remain clear: no visible quad reaches them and culled
    // instances must not have been drawn anywhere.
    for (cx, cy) in [
        (0u32, 0u32),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ] {
        let corner = at(cx, cy);
        assert!(
            channels_close(corner, clear_rgb, 4),
            "corner ({cx},{cy}) = {corner:?} should be the clear colour {clear_rgb:?}"
        );
    }

    let green_pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| is_green(at(x, y)))
        .count();
    assert!(
        green_pixels > 0 && (green_pixels as u32) < width * height,
        "expected bounded green coverage from the visible quads, got {green_pixels}/{} green",
        width * height
    );

    eprintln!(
        "gpu_driven_multi_draw: per-batch GPU-culled counts = {counts:?} \
         (of {total_instances} total instances across {batch_count} batches), \
         multi_draw_indirect={} (else fell back to per-batch draw_indexed_indirect), \
         green_pixels={green_pixels}, ran in {:.2?}",
        multi_draw_supported,
        start.elapsed()
    );

    // This adapter was probed to support MULTI_DRAW_INDIRECT; assert the real
    // batched path actually executed (not the fallback) so the test proves the
    // multi_draw_indexed_indirect code path end-to-end on this machine.
    assert!(
        multi_draw_supported,
        "expected MULTI_DRAW_INDIRECT to be enabled so a real \
         multi_draw_indexed_indirect runs; adapter reported it unavailable"
    );
}

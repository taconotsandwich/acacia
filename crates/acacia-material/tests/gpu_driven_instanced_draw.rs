//! GPU-driven instanced draw proof (spec task #4: "make mesh draws GPU-driven
//! for the homogeneous case").
//!
//! This is the safety-net for the homogeneous GPU-driven path: N instances of
//! ONE mesh + ONE unlit material, drawn with a SINGLE `draw_indexed_indirect`
//! whose `instance_count` is produced by the GPU culling compute pass rather
//! than the CPU. It wires BOTH `GpuCullFeature` (frustum only; HiZ off) and
//! `OpaqueUnlitFeature` into one graph, opts in via the `GpuDrivenDraw`
//! resource, executes, and asserts:
//!
//!   1. (primary) `indirect_args.instance_count` equals the number of
//!      in-frustum instances -- proving the draw consumed the GPU-computed
//!      count and the previously-dead `visible_instances` buffer.
//!   2. (secondary) the color attachment shows the visible instances covering
//!      their expected screen regions while culled instances' would-be regions
//!      stay at the clear colour.
//!
//! The `indirect_args` buffer is read back by capturing the resolved
//! `wgpu::Buffer` from inside a graph pass closure (the render graph releases
//! its handle after execute via `release_handle`, which keeps the underlying
//! wgpu buffer alive through refcounting while our clone holds it). After the
//! graph submits, the test copies that buffer into a MAP_READ staging buffer.
//!
//! Skips cleanly when no GPU adapter is present, matching the other GPU tests
//! in this crate.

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
    MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind, OpaqueUnlitFeature, SortKey,
    UnlitMaterial, UnlitPipelineRes,
};
use acacia_mesh::{plane_mesh, BoundingBox, Mesh, VertexFormat};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::gpu_cull::GpuCullFeature;
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{
    InstanceBuffer, InstanceData, MaterialId, RenderFeature, RenderTargetSettings,
};
use glam::{Mat4, Quat, Vec3};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Vivid base colour for the quads (pure green). The unlit shader writes
/// `base_color * vertex_color`; vertex colour defaults to white, so the output
/// is `base_color` verbatim into the linear Rgba8Unorm attachment.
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
            eprintln!("skipping gpu_driven_instanced_draw test: no adapter available");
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
    let indices = vec![0, 1, 2, 2, 3, 0];
    let _ = plane_mesh(); // keep the dependency honest: same vertex format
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

/// Upload a `Mesh` directly into a `GpuMesh`, mirroring
/// `MeshGpuStore::get_or_upload` without the asset-handle machinery.
fn upload_mesh(gpu: &GpuDevice, buffers: &mut BufferStore, mesh: &Mesh) -> GpuMesh {
    let vertex_data = mesh.interleaved_vertex_data();
    let index_data = bytemuck::cast_slice::<u32, u8>(&mesh.indices);
    let vertex_buffer =
        buffers.create_init(gpu, "quad_vertex", &vertex_data, wgpu::BufferUsages::VERTEX);
    let index_buffer =
        buffers.create_init(gpu, "quad_index", index_data, wgpu::BufferUsages::INDEX);
    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: mesh.vertex_count() as u32,
        index_count: mesh.index_count() as u32,
        vertex_format: mesh.vertex_format,
    }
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
        label: Some("gpu_driven_readback"),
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

/// Copy the first 8 bytes of `indirect_args` (index_count, instance_count)
/// into a MAP_READ staging buffer and return the `instance_count` field.
fn read_instance_count(gpu: &GpuDevice, indirect: &wgpu::Buffer) -> u32 {
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("indirect_args_staging"),
        size: 20,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_buffer_to_buffer(indirect, 0, &staging, 0, 20);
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
    // `instance_count` is the second u32 in `DrawIndexedIndirectArgs`.
    let bytes: [u8; 4] = mapped[4..8].try_into().unwrap();
    u32::from_le_bytes(bytes)
}

/// Push an instance of the shared mesh at `position` with the supplied bounds.
fn push_instance(buffer: &mut InstanceBuffer, position: Vec3, half: f32) {
    let model = Mat4::from_translation(position);
    // Bounding sphere of the centred quad of half-extent `half`: centre at the
    // translated origin, radius = the quad's diagonal half-extent.
    let radius = (half * half + half * half).sqrt();
    buffer.push(InstanceData {
        model_matrix: model.to_cols_array_2d(),
        bounds_center: position.to_array(),
        bounds_radius: radius,
        mesh_id: 0,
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
            label: "gpu_driven_white",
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
fn gpu_driven_draw_uses_gpu_culled_instance_count() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let start = std::time::Instant::now();
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    // Render straight into an 8-bit linear attachment so the base colour reads
    // back byte-exact (no tonemap / sRGB in the path).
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

    // One shared mesh + one shared unlit green material.
    let half = 0.5f32;
    let mesh = facing_quad(half);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);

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

    // A model bind group is required by the legacy path's group-2 binding, but
    // the GPU-driven path never sets group 2. Provide one anyway (identity) so
    // the draw command is well-formed.
    let (_model_buffer, model_bind_group) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &Mat4::IDENTITY,
    );

    // Populate the CPU InstanceBuffer. The camera sits at z=5 looking down -Z
    // with fov_y = 60deg, aspect 1: the vertical view half-extent at z=0 is
    // 5 * tan(30deg) ~= 2.89 world units. Four small quads near the origin are
    // safely inside; five more are placed far to the sides / behind so frustum
    // culling drops them. Expected survivors = 4.
    let mut cpu_instances = InstanceBuffer::new();
    let inside: [Vec3; 4] = [
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(-1.0, 1.0, 0.0),
    ];
    for p in inside {
        push_instance(&mut cpu_instances, p, half);
    }
    // Far off the left/right/top/bottom of the frustum, and one behind the
    // camera -- all five outside the view frustum.
    let outside: [Vec3; 5] = [
        Vec3::new(-100.0, 0.0, 0.0),
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(0.0, 100.0, 0.0),
        Vec3::new(0.0, -100.0, 0.0),
        Vec3::new(0.0, 0.0, 50.0), // behind the camera (camera is at z=5 facing -Z)
    ];
    for p in outside {
        push_instance(&mut cpu_instances, p, half);
    }
    let total_instances = cpu_instances.len();
    let expected_visible = inside.len() as u32;

    // Cross-check the expected count against the CPU frustum the GPU pass uses.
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
    let cpu_visible = inside
        .iter()
        .chain(outside.iter())
        .filter(|p| {
            let radius = (half * half + half * half).sqrt();
            frustum.contains_sphere(**p, radius)
        })
        .count() as u32;
    assert_eq!(
        cpu_visible, expected_visible,
        "fixture sanity: CPU frustum should admit exactly the 4 inside instances"
    );

    // Output attachment the forward pass renders into (and we read back).
    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "gpu_driven_color",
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

    // Build the world: camera entity (so the GPU cull pass can find a frustum),
    // the shared draw command, and the GpuDrivenDraw opt-in.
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
        gpu_mesh,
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
    world.insert_resource(GpuDrivenDraw {
        enabled: true,
        batches: None,
    });

    // Build the graph: GpuCullFeature (frustum only) produces instance_data,
    // indirect_args, visible_instances; OpaqueUnlitFeature consumes them via
    // the GPU-driven branch. A tiny capture pass reads indirect_args and clones
    // its wgpu buffer so we can read back instance_count after execute.
    let mut graph = RenderGraph::new(width, height);
    let cull = GpuCullFeature {
        max_instances: 64,
        hiz_enabled: false,
        multi_batch: None,
        two_phase: None,
    };
    cull.build(&mut graph, &world);

    graph.import_texture("hdr", color_target);
    graph.set_clear_color(CLEAR_COLOR);
    OpaqueUnlitFeature.build(&mut graph, &world);

    // Capture pass: declare a read on indirect_args (keeps it live, orders us
    // after gpu_cull) and clone the resolved wgpu buffer into a shared slot.
    let captured: Arc<Mutex<Option<wgpu::Buffer>>> = Arc::new(Mutex::new(None));
    let captured_for_pass = captured.clone();
    graph.add_pass("capture_indirect_args", move |b| {
        b.read_buffer("indirect_args");
        // Write into hdr so this pass is kept alive by the graph output without
        // clearing it (hdr already has a writer, so this is LoadOp::Load).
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
        .expect("gpu-driven unlit forward graph should execute");

    // --- Primary assertion: indirect_args.instance_count == in-frustum count.
    let indirect_buffer = captured
        .lock()
        .unwrap()
        .take()
        .expect("capture pass should have cloned the indirect_args buffer");
    let gpu_instance_count = read_instance_count(gpu, &indirect_buffer);
    assert_eq!(
        gpu_instance_count, expected_visible,
        "GPU-driven draw must use the GPU-culled instance count: \
         expected {expected_visible} survivors of {total_instances}, got {gpu_instance_count}"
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

    // Project each inside instance centre to screen space and assert green.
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
    for p in inside {
        let (sx, sy) = project(p);
        let px = at(sx, sy);
        assert!(
            is_green(px),
            "visible instance at {p:?} -> screen ({sx},{sy}) should be green, got {px:?}"
        );
    }

    // Corners must remain clear: none of the visible quads reaches them, and
    // the culled instances must not have been drawn anywhere.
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

    // Count green pixels: must be > 0 (something drew) and < the whole frame
    // (not a full-screen fill), consistent with exactly the visible subset.
    let green_pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| is_green(at(x, y)))
        .count();
    assert!(
        green_pixels > 0 && (green_pixels as u32) < width * height,
        "expected bounded green coverage from the {expected_visible} visible quads, \
         got {green_pixels}/{} green pixels",
        width * height
    );

    eprintln!(
        "gpu_driven_instanced_draw: GPU-culled instance_count={gpu_instance_count} \
         (of {total_instances}), green_pixels={green_pixels}, ran in {:.2?}",
        start.elapsed()
    );
}

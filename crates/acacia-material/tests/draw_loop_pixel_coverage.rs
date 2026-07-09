//! Draw-loop pixel coverage guard.
//!
//! Every other GPU test in this crate (`full_stack_smoke`,
//! `advanced_integration_*`, `snapshot_*`) imports pre-filled attachments and
//! inserts an EMPTY `DrawLists`, so none of them exercise the real per-entity
//! draw submission in `draw.rs` + the pass loops in `features.rs` /
//! `pbr_features.rs`. This test builds a MINIMAL REAL SCENE with a NON-EMPTY
//! `DrawLists` (one quad + one unlit material), drives the production
//! `OpaqueUnlitFeature::build` pass on the GPU, reads the color attachment
//! back, and asserts the quad covers the centre with its base colour while the
//! corners keep the clear colour.
//!
//! It exists to FAIL if a future GPU-driven-draw refactor breaks the
//! instancing / draw-count / geometry of the live draw loop. If the draw is
//! dropped (0 instances / skipped), the centre reverts to the clear colour and
//! the centre assertion fails.
//!
//! The unlit forward path is the simplest draw loop that still binds the real
//! camera (group 0) / model (group 2) / material (group 3) / instance (group 4)
//! bind groups and issues a real `draw_indexed`; it needs no lighting, shadow,
//! or IBL resources.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DrawCommand, DrawLists, InstanceGpuBuffer, MaterialPassBindGroups,
    MaterialPassMask, MaterialPipelineKind, OpaqueUnlitFeature, SortKey, UnlitMaterial,
    UnlitPipelineRes,
};
use acacia_mesh::{plane_mesh, Mesh, VertexFormat};
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec3};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Vivid base colour for the quad (pure green). The unlit shader writes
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
            eprintln!("skipping draw_loop_pixel_coverage test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// A camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin. `plane_mesh` is XZ/Y-up so it would face
/// away from a +Z camera; this builds the orientation the test needs directly.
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
        bounds: acacia_mesh::BoundingBox {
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
        label: Some("draw_loop_readback"),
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

/// Drive the real `unlit_forward` draw loop with a one-quad `DrawLists` and
/// assert the rendered pixels: green where the quad projects to the centre,
/// clear colour at the corners.
#[test]
fn unlit_draw_loop_covers_center_with_base_color() {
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

    // Render the forward pass straight into an 8-bit linear attachment so the
    // base colour reads back byte-exact (no tonemap / sRGB in the path).
    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    // Camera3D looking down -Z at the origin.
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let proj = Mat4::perspective_rh(fov_y, width as f32 / height as f32, 0.1, 100.0);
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

    // Build the single real draw command: a camera-facing quad with an unlit
    // green material. Half-size 1.0 covers the centre but leaves the corners
    // uncovered at this fov/distance (vertical view half-extent at z=0 is
    // 5 * tan(pi/6) ~= 2.89 units).
    let mesh = facing_quad(1.0);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);

    let material = UnlitMaterial {
        base_color: QUAD_COLOR,
        ..Default::default()
    };
    // The unlit material layout always binds a texture + sampler even though
    // this material sets `has_texture = 0` and never samples them.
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

    let model_matrix = Mat4::IDENTITY;
    let (_model_buffer, model_bind_group) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &model_matrix,
    );

    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: None,
        model_matrix,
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

    // Output attachment the forward pass renders into (and we read back).
    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "draw_loop_color",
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

    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(draw_lists);

    // The forward pass writes its colour into "hdr"; import the readback target
    // under that name so `OpaqueUnlitFeature`'s `write_color("hdr", ...)` reuses
    // it. Depth is created by the pass itself (no prior depth resource).
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("hdr", color_target);
    graph.set_clear_color(CLEAR_COLOR);

    OpaqueUnlitFeature.build(&mut graph, &world);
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
        .expect("unlit forward graph should execute");

    let pixels = read_rgba8(gpu, &textures, color_target, width, height);
    let at = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    let clear_rgb = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
    ];

    // Centre must be the quad's green; the draw loop ran a real draw_indexed.
    let center = at(width / 2, height / 2);
    assert!(
        center[1] > 200 && center[0] < 40 && center[2] < 40,
        "centre pixel {center:?} is not the quad's green base colour; \
         the draw loop did not cover it (clear colour is {clear_rgb:?})"
    );

    // Corners must be untouched clear colour (quad does not reach them).
    for (cx, cy) in [
        (0u32, 0u32),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ] {
        let corner = at(cx, cy);
        assert!(
            channels_close(corner, clear_rgb, 4),
            "corner pixel ({cx},{cy}) = {corner:?} should be the clear colour {clear_rgb:?}; \
             the quad should not reach the corners"
        );
    }

    // A column scan must show a contiguous green band bounded by clear colour:
    // proves real geometry coverage, not a full-screen fill.
    let mut green_rows = 0u32;
    for y in 0..height {
        let p = at(width / 2, y);
        if p[1] > 200 && p[0] < 40 && p[2] < 40 {
            green_rows += 1;
        }
    }
    assert!(
        green_rows > 0 && green_rows < height,
        "expected a bounded green band down the centre column, got {green_rows}/{height} green rows"
    );

    let elapsed = start.elapsed();
    eprintln!(
        "draw_loop_pixel_coverage: ran real unlit draw loop in {:.2?} \
         (centre={center:?}, green_rows={green_rows}/{height})",
        elapsed
    );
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
            label: "draw_loop_white",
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

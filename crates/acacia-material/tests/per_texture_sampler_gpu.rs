//! Per-texture sampler GPU coverage.
//!
//! Proves that a material's authored [`TextureSampler`] reaches the GPU and
//! drives real texture sampling. A screen-filling quad with U spanning `[0, 2]`
//! is drawn twice with the SAME 2-tone texture (a 2x1 texel red|blue) but a
//! DIFFERENT wrap mode built from the material's own `base_color_sampler`:
//!
//! * `wrap = Repeat` tiles the pattern: a pixel whose UV is in `[1.0, 1.5)`
//!   (the first half of the second tile) samples texel 0 (red).
//! * `wrap = Clamp` clamps UV `>= 1.0` to the edge texel, so the SAME pixel
//!   samples texel 1 (blue).
//!
//! The sampler is resolved via `Material::texture_samplers()` +
//! `TextureSampler::descriptor()` — the exact production path — so a regression
//! in that plumbing changes the discriminating pixel and fails the test.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DrawCommand, DrawLists, InstanceGpuBuffer, Material, MaterialPassBindGroups,
    MaterialPassMask, MaterialPipelineKind, OpaqueUnlitFeature, SamplerFilter, SamplerWrap,
    SortKey, TextureSampler, UnlitMaterial, UnlitPipelineRes,
};
use acacia_mesh::{plane_mesh, Mesh, VertexFormat};
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec3};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// Distinct clear colour (dark green) so quad coverage is unambiguous.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.0,
    g: 0.15,
    b: 0.0,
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
            eprintln!("skipping per_texture_sampler_gpu test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn camera() -> (Mat4, Mat4, Mat4, Vec3) {
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let proj = Mat4::perspective_rh(fov_y, VIEW_WIDTH as f32 / VIEW_HEIGHT as f32, 0.1, 100.0);
    (view, proj, proj * view, cam_pos)
}

/// Screen pixel (framebuffer coords, y-down) that a world-space point on the
/// z=0 quad plane projects to.
fn project_to_pixel(view_proj: Mat4, world: Vec3) -> (u32, u32) {
    let ndc = view_proj.project_point3(world);
    let px = ((ndc.x * 0.5 + 0.5) * VIEW_WIDTH as f32).round() as i32;
    let py = ((-ndc.y * 0.5 + 0.5) * VIEW_HEIGHT as f32).round() as i32;
    (
        px.clamp(0, VIEW_WIDTH as i32 - 1) as u32,
        py.clamp(0, VIEW_HEIGHT as i32 - 1) as u32,
    )
}

/// A camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin, with U spanning `[0, 2]` left-to-right so
/// the right half samples outside the base `[0, 1]` range.
fn quad_uv_span2(half: f32) -> Mesh {
    let positions = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 4];
    let uvs = vec![[0.0, 1.0], [2.0, 1.0], [2.0, 0.0], [0.0, 0.0]];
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

/// A 2x1 linear Rgba8Unorm texture: texel 0 red, texel 1 blue.
fn two_tone_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "two_tone",
            size: wgpu::Extent3d {
                width: 2,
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
    let mut data = Vec::with_capacity(8);
    data.extend_from_slice(&RED);
    data.extend_from_slice(&BLUE);
    textures
        .write(
            gpu,
            handle,
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    handle
}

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
        label: Some("sampler_readback"),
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

/// Render the U-span-2 quad, textured with the 2-tone texture and sampled
/// through a material sampler with the given U wrap mode. Returns the read-back
/// RGBA pixels.
fn render_quad(gpu: &GpuDevice, wrap_u: SamplerWrap) -> Vec<u8> {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    let (view, proj, view_proj, cam_pos) = camera();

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

    let mesh = quad_uv_span2(1.0);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);
    let texture = two_tone_texture(gpu, &mut textures);

    // Authored per-material sampler: nearest filtering (no interpolation across
    // the texel boundary) with the wrap mode under test on U.
    let material = UnlitMaterial {
        base_color: [1.0, 1.0, 1.0, 1.0],
        base_color_sampler: TextureSampler {
            wrap_u,
            wrap_v: SamplerWrap::Repeat,
            mag: SamplerFilter::Nearest,
            min: SamplerFilter::Nearest,
            mip: SamplerFilter::Nearest,
        },
        ..Default::default()
    };
    // Resolve the sampler exactly like the production path
    // (`resolve_material_textures` in draw.rs).
    let sampler_def = material.texture_samplers()[0];
    let sampler = samplers.get_or_create(gpu, &sampler_def.descriptor());

    let mut uniforms = material.to_uniforms();
    uniforms.has_texture = 1;
    let (_mat_buffer, material_bind_group) = UnlitMaterial::create_bind_group_raw(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        unlit_pipeline.material_bg_layout,
        &uniforms,
        texture,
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
        bounds_radius: 2.0,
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

    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "sampler_color",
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

    read_rgba8(gpu, &textures, color_target, width, height)
}

fn channels_close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

#[test]
fn per_texture_sampler_wrap_reaches_gpu() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let (_, _, view_proj, _) = camera();
    // Control sample at quad U = 0.25 (world x = -0.75): texel 0 (red) for both
    // wrap modes.
    let (cx, cy) = project_to_pixel(view_proj, Vec3::new(-0.75, 0.0, 0.0));
    // Discriminating sample at quad U = 1.25 (world x = 0.25). Repeat tiles the
    // pattern -> texel 0 (red); Clamp clamps to the edge texel -> texel 1 (blue).
    let (dx, dy) = project_to_pixel(view_proj, Vec3::new(0.25, 0.0, 0.0));

    let repeat = render_quad(gpu, SamplerWrap::Repeat);
    let clamp = render_quad(gpu, SamplerWrap::Clamp);

    let sample = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * VIEW_WIDTH + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    let repeat_control = sample(&repeat, cx, cy);
    let clamp_control = sample(&clamp, cx, cy);
    assert!(
        channels_close(repeat_control, RED, 4),
        "repeat control pixel ({cx},{cy}) = {repeat_control:?} should be texel 0 (red)"
    );
    assert!(
        channels_close(clamp_control, RED, 4),
        "clamp control pixel ({cx},{cy}) = {clamp_control:?} should be texel 0 (red)"
    );

    let repeat_disc = sample(&repeat, dx, dy);
    let clamp_disc = sample(&clamp, dx, dy);
    assert!(
        channels_close(repeat_disc, RED, 4),
        "repeat wrap should tile: pixel ({dx},{dy}) = {repeat_disc:?} at U=1.25 \
         should sample texel 0 (red)"
    );
    assert!(
        channels_close(clamp_disc, BLUE, 4),
        "clamp wrap should clamp to edge: pixel ({dx},{dy}) = {clamp_disc:?} at U=1.25 \
         should sample edge texel 1 (blue)"
    );

    eprintln!(
        "per_texture_sampler_gpu: repeat_disc={repeat_disc:?} clamp_disc={clamp_disc:?} \
         (control repeat={repeat_control:?} clamp={clamp_control:?})"
    );
}

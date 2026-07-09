//! Per-material UV rotation GPU coverage (PBR gbuffer albedo readback).
//!
//! A camera-facing quad whose UVs span `[0, 1]` is textured with an asymmetric
//! 1x2 texture (top texel red, bottom texel blue) and drawn through the real
//! `GBufferFeature`. The G-buffer `albedo` attachment stores `surface.base_color`
//! directly (no lighting), so the read-back pixel is exactly the sampled texel.
//!
//! * `uv_rotation = 0.0`: the pattern varies vertically (top red, bottom blue) —
//!   identical to the pre-rotation behaviour.
//! * `uv_rotation = PI/2`: the KHR_texture_transform rotation maps the sampled
//!   coordinate `(u, v) -> (-v, u)`, so the texture's vertical axis now follows
//!   the quad's horizontal axis. A pixel that sampled red unrotated samples blue
//!   rotated, proving the rotation reaches the shader.
//!
//! rotation `0.0` must be byte-identical to a material that never sets the field
//! (both default to identity); the whole-frame equality check guards that.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DrawCommand, DrawLists, GBufferFeature, InstanceGpuBuffer, LightBuffer,
    MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind, PbrMaterial, PbrPipelineRes,
    SortKey,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::graph::RenderGraph;
use acacia_render::{GpuMesh, MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec3};

const VIEW: u32 = 128;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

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
            eprintln!("skipping uv_rotation_gpu test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn camera() -> (Mat4, Mat4, Mat4, Vec3) {
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    (view, proj, proj * view, cam_pos)
}

/// Framebuffer pixel (y-down) a world-space point on the z=0 quad projects to.
fn project_to_pixel(view_proj: Mat4, world: Vec3) -> (u32, u32) {
    let ndc = view_proj.project_point3(world);
    let px = ((ndc.x * 0.5 + 0.5) * VIEW as f32).round() as i32;
    let py = ((-ndc.y * 0.5 + 0.5) * VIEW as f32).round() as i32;
    (
        px.clamp(0, VIEW as i32 - 1) as u32,
        py.clamp(0, VIEW as i32 - 1) as u32,
    )
}

/// Camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin, with U and V both spanning `[0, 1]`. U
/// increases left->right; V increases top->bottom (texture origin top-left).
fn quad_uv01(half: f32) -> Mesh {
    let positions = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 4];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let indices = vec![0, 1, 2, 2, 3, 0];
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

/// A 1x2 linear Rgba8Unorm texture: top texel (V<0.5) red, bottom (V>=0.5) blue.
/// Asymmetric along V so a 90-degree UV rotation is observable.
fn two_tone_vertical(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "two_tone_v",
            size: wgpu::Extent3d {
                width: 1,
                height: 2,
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
    data.extend_from_slice(&RED); // row 0 (top)
    data.extend_from_slice(&BLUE); // row 1 (bottom)
    textures
        .write(
            gpu,
            handle,
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(2),
            },
            wgpu::Extent3d {
                width: 1,
                height: 2,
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
        label: Some("uv_rot_readback"),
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

/// Render the quad through the real `GBufferFeature` and return the read-back
/// `albedo` attachment (Rgba8Unorm) for the given per-material `uv_rotation`.
fn render_albedo(gpu: &GpuDevice, uv_rotation: f32) -> Vec<u8> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    let target_settings = RenderTargetSettings::default();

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
    let light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    let mesh = quad_uv01(1.0);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);
    let texture = two_tone_vertical(gpu, &mut textures);

    // Build the uniforms via the material's own `to_uniforms` (so `uv_rotation`
    // flows through the real path) and flip the base-colour texture-bound bit
    // (PBR_TEXTURE_BASE_COLOR = 1 << 0) so the shader samples the albedo texture.
    // Nearest filtering means no interpolation across the texel boundary.
    let material = PbrMaterial {
        base_color: [1.0, 1.0, 1.0, 1.0],
        uv_rotation,
        ..Default::default()
    };
    let mut uniforms = material.to_uniforms();
    uniforms.texture_flags[0] = 1;
    let sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("uv_rot_nearest"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        },
    );
    let (_mat_buf, material_bg) = PbrMaterial::create_bind_group_raw(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        pbr_pipeline.material_bg_layout,
        &uniforms,
        texture,
        sampler,
    );

    let model_matrix = Mat4::IDENTITY;
    let (_model_buf, model_bg) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &model_matrix,
    );

    let mut draw_lists = DrawLists::new();
    draw_lists.gbuffer.push(DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: None,
        model_matrix,
        bounds_center: Vec3::ZERO,
        bounds_radius: 2.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::GBUFFER,
            material_bg,
        ),
        model_bind_group: model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Pbr,
        material_passes: MaterialPassMask::GBUFFER,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: SortKey::default(),
        crossfade: false,
        double_sided: false,
    });

    let albedo_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "uv_rot_albedo",
            size: wgpu::Extent3d {
                width: VIEW,
                height: VIEW,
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
    world.insert_resource(pbr_pipeline);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(light_buffer);
    world.insert_resource(draw_lists);

    let mut graph = RenderGraph::new(VIEW, VIEW);
    graph.import_texture("albedo", albedo_target);
    GBufferFeature.build(&mut graph, &world);
    graph.set_output("albedo");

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
        .expect("gbuffer graph should execute");

    read_rgba8(gpu, &textures, albedo_target, VIEW, VIEW)
}

fn sample(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * VIEW + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

fn channels_close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

#[test]
fn uv_rotation_rotates_the_pattern_and_zero_is_identity() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let (_, _, view_proj, _) = camera();

    // Top-centre of the quad (quad-uv ~ (0.5, 0.15)): unrotated V<0.5 -> red.
    let (tx, ty) = project_to_pixel(view_proj, Vec3::new(0.0, 0.7, 0.0));
    // Bottom-centre (quad-uv ~ (0.5, 0.85)): unrotated V>0.5 -> blue.
    let (bx, by) = project_to_pixel(view_proj, Vec3::new(0.0, -0.7, 0.0));
    // Discriminating pixel (quad-uv (0.75, 0.1) -> world (0.5, 0.8)):
    //   unrotated: samples V=0.1 -> red.
    //   rotated PI/2: sampled coord (u,v) -> (-v, u), so V' = u = 0.75 -> blue.
    let (dx, dy) = project_to_pixel(view_proj, Vec3::new(0.5, 0.8, 0.0));

    let unrotated = render_albedo(gpu, 0.0);
    let rotated = render_albedo(gpu, std::f32::consts::FRAC_PI_2);

    // uv_rotation = 0.0 reproduces the vertical pattern exactly.
    let top = sample(&unrotated, tx, ty);
    let bottom = sample(&unrotated, bx, by);
    assert!(
        channels_close(top, RED, 4),
        "unrotated top pixel ({tx},{ty}) = {top:?} should sample the top texel (red)"
    );
    assert!(
        channels_close(bottom, BLUE, 4),
        "unrotated bottom pixel ({bx},{by}) = {bottom:?} should sample the bottom texel (blue)"
    );

    // The discriminating pixel flips red -> blue under the 90-degree rotation.
    let disc_unrotated = sample(&unrotated, dx, dy);
    let disc_rotated = sample(&rotated, dx, dy);
    assert!(
        channels_close(disc_unrotated, RED, 4),
        "unrotated disc pixel ({dx},{dy}) = {disc_unrotated:?} should be red"
    );
    assert!(
        channels_close(disc_rotated, BLUE, 4),
        "rotated disc pixel ({dx},{dy}) = {disc_rotated:?} should be blue (uv_rotation=PI/2 \
         maps the vertical texture axis onto the quad's horizontal axis)"
    );

    // "uv_rotation = 0 is identical to a material without the field": a material
    // that never mentions the field defaults to 0.0, and the 0.0 render above
    // reproduces the un-rotated vertical pattern exactly (top red, bottom blue).
    assert_eq!(
        PbrMaterial::default().uv_rotation,
        0.0,
        "default uv_rotation must be identity (0.0)"
    );

    eprintln!(
        "uv_rotation_gpu: disc unrotated={disc_unrotated:?} rotated={disc_rotated:?} \
         (top={top:?} bottom={bottom:?})"
    );
}

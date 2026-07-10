//! Forward transmissive path guards (commit B7: KHR_materials_transmission +
//! _volume + _ior + _specular).
//!
//! Three layers of proof for the new `FORWARD_TRANSMISSIVE` route:
//!
//!   1. Graph ordering (no GPU): the full opaque chain compiles as
//!      gbuffer -> deferred_lighting -> forward_opaque_pbr -> scene_color_copy
//!      -> forward_transmissive -> transparent, purely from declared edges
//!      (the `scene_color_ready` buffer token forces copy-before-transmissive,
//!      and the shared `hdr` writer chain orders everything else).
//!
//!   2. GPU behaviour (Metal readback):
//!      * transmission-through: an emissive deferred sphere BEHIND a clear
//!        glass sphere shines through it (the glass samples the scene-color
//!        snapshot, which must already contain the deferred lighting result);
//!      * Beer-Lambert volume absorption: a red-pass attenuation tint with a
//!        short `attenuation_distance` crushes green/blue through the glass,
//!        while `attenuation_distance` 0 (the serialized +infinity default)
//!        absorbs nothing;
//!      * depth-test: an opaque deferred sphere IN FRONT occludes the glass
//!        behind it (the transmissive pipeline tests against G-buffer depth);
//!      * depth-write: with the transparent pass in the graph, an alpha-blend
//!        draw BEHIND the glass is discarded by the glass's own depth --
//!        transmissive surfaces are opaque geometry for depth purposes;
//!      * rough transmission: high transmission roughness reads a coarse
//!        pyramid mip, blurring a sharp edge seen through the glass;
//!      * byte-identity: a glass-free deferred scene renders EXACTLY the same
//!        bytes with or without the two new passes in the graph.
//!
//! Skips cleanly when no GPU adapter is present.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DeferredLightingFeature, DeferredLightingPipelineRes, DrawCommand, DrawLists,
    ForwardOpaquePbrFeature, ForwardTransmissiveFeature, GBufferFeature, GpuLight,
    InstanceGpuBuffer, LightBuffer, MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind,
    PbrMaterial, PbrPipelineRes, SceneColorCopyFeature, SceneColorTarget, SortKey,
    TransparentFeature, UnlitPipelineRes, MATERIAL_FLAG_TRANSMISSION,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{GpuMesh, MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Quat, Vec3};

const VIEW: u32 = 128;

// ---------------------------------------------------------------------------
// 1. Graph ordering (no GPU)
// ---------------------------------------------------------------------------

/// The snapshot pass must compile after every opaque `hdr` writer and before
/// the transmissive pass; the transmissive pass must compile before the
/// transparent pass. No explicit ordering hints exist; the order emerges from
/// the `hdr` writer chain plus the `scene_color_ready` token edge alone.
#[test]
fn transmissive_passes_compile_after_opaque_before_transparent() {
    let world = World::new();
    let mut graph = RenderGraph::new(VIEW, VIEW);
    // Register in plugin order and compile.
    GBufferFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    ForwardOpaquePbrFeature.build(&mut graph, &world);
    SceneColorCopyFeature.build(&mut graph, &world);
    ForwardTransmissiveFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "gbuffer",
            "deferred_lighting",
            "forward_opaque_pbr",
            "scene_color_copy",
            "forward_transmissive",
            "transparent",
        ]
    );
}

// ---------------------------------------------------------------------------
// 2. GPU behaviour
// ---------------------------------------------------------------------------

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
            eprintln!("skipping forward_transmissive test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// A CCW-wound (front faces toward the outside) UV sphere.
fn uv_sphere(radius: f32, segments: u32, rings: u32) -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let theta = v * std::f32::consts::PI;
        for s in 0..=segments {
            let u = s as f32 / segments as f32;
            let phi = u * std::f32::consts::TAU;
            let dir = Vec3::new(
                theta.sin() * phi.cos(),
                theta.cos(),
                theta.sin() * phi.sin(),
            );
            positions.push((dir * radius).to_array());
            normals.push(dir.to_array());
            uvs.push([u, v]);
        }
    }
    let mut indices = Vec::new();
    for r in 0..rings {
        for s in 0..segments {
            let a = r * (segments + 1) + s;
            let b = a + segments + 1;
            indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    Mesh {
        positions,
        normals,
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: BoundingBox {
            min: [-radius; 3],
            max: [radius; 3],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

fn upload_mesh(gpu: &GpuDevice, buffers: &mut BufferStore, mesh: &Mesh) -> GpuMesh {
    let vertex_data = mesh.interleaved_vertex_data();
    let index_data = bytemuck::cast_slice::<u32, u8>(&mesh.indices);
    let vertex_buffer = buffers.create_init(
        gpu,
        "sphere_vertex",
        &vertex_data,
        wgpu::BufferUsages::VERTEX,
    );
    let index_buffer =
        buffers.create_init(gpu, "sphere_index", index_data, wgpu::BufferUsages::INDEX);
    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: mesh.vertex_count() as u32,
        index_count: mesh.index_count() as u32,
        vertex_format: mesh.vertex_format,
    }
}

fn white_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "glass_white",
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
        label: Some("glass_readback"),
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

/// Which draw list a scene sphere is routed through.
#[derive(Clone, Copy, PartialEq)]
enum Route {
    Deferred,
    Transmissive,
    Transparent,
}

struct SphereSpec {
    material: PbrMaterial,
    position: Vec3,
    scale: f32,
    route: Route,
}

/// Which optional features are built into the graph.
#[derive(Clone, Copy)]
struct GraphConfig {
    /// SceneColorCopyFeature + ForwardTransmissiveFeature.
    transmissive_passes: bool,
    /// TransparentFeature (needs UnlitPipelineRes in the world).
    transparent_pass: bool,
}

/// Render `spheres` through the real gbuffer + deferred_lighting
/// [+ scene_color_copy + forward_transmissive] [+ transparent] graph and read
/// back the `hdr` target (Rgba8Unorm).
fn render_scene(gpu: &GpuDevice, spheres: &[SphereSpec], config: GraphConfig) -> Vec<u8> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    // Rgba8Unorm hdr keeps the readback simple; the snapshot pyramid stays
    // Rgba16Float regardless (cs_copy textureLoads any float-sampleable hdr).
    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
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
    let mut light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    // One directional light angled toward the camera-facing hemisphere.
    // spot_angles.z = -1.0 disables shadow sampling in deferred_lighting; the
    // forward paths have no shadow bindings, so all paths shade shadow-free.
    let dir = Vec3::new(0.3, -0.4, -1.0).normalize();
    light_buffer.upload_lights(
        gpu,
        &buffers,
        &[GpuLight {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [dir.x, dir.y, dir.z, 0.0],
            color_intensity: [1.0, 0.95, 0.9, 2.5],
            spot_angles: [0.0, 0.0, -1.0, 0.0],
        }],
    );

    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );
    let deferred_pipeline = DeferredLightingPipelineRes::new(
        gpu,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        &bind_groups,
        &target_settings,
    );
    // Constructed directly (the production path lazily allocates it in
    // prepare_scene_color_target once a transmissive draw appears).
    let scene_color_target =
        SceneColorTarget::new(gpu, &pbr_pipeline.scene_color_bg_layout, VIEW, VIEW);
    let unlit_pipeline = config.transparent_pass.then(|| {
        UnlitPipelineRes::new(
            gpu,
            &mut bind_groups,
            camera_ub.layout,
            model_bg_layout,
            instance_gpu_buffer.bind_group_layout,
            &target_settings,
        )
    });

    let mesh = uv_sphere(0.7, 48, 24);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);
    let white = white_texture(gpu, &mut textures);
    let sampler = samplers.get_or_create(gpu, &wgpu::SamplerDescriptor::default());

    let mut draw_lists = DrawLists::new();
    for (index, spec) in spheres.iter().enumerate() {
        let (_mat_buf, material_bg) = spec.material.create_bind_group(
            gpu,
            &mut buffers,
            &mut bind_groups,
            &textures,
            &samplers,
            pbr_pipeline.material_bg_layout,
            white,
            sampler,
        );
        let model_matrix = Mat4::from_scale_rotation_translation(
            Vec3::splat(spec.scale),
            Quat::IDENTITY,
            spec.position,
        );
        let (_model_buf, model_bg) = create_model_bind_group(
            gpu,
            &mut buffers,
            &mut bind_groups,
            model_bg_layout,
            &model_matrix,
        );
        let (passes, alpha_mode) = match spec.route {
            Route::Deferred => (MaterialPassMask::GBUFFER, AlphaMode::Opaque),
            Route::Transmissive => (MaterialPassMask::FORWARD_TRANSMISSIVE, AlphaMode::Opaque),
            Route::Transparent => (MaterialPassMask::TRANSPARENT, AlphaMode::Blend),
        };
        let command = DrawCommand {
            entity_index: index as u32,
            material_id: MaterialId(AssetId::NIL),
            gpu_mesh: gpu_mesh.clone(),
            vertex_buffer_override: None,
            model_matrix,
            bounds_center: spec.position,
            bounds_radius: spec.scale,
            material_bind_groups: MaterialPassBindGroups::for_passes(passes, material_bg),
            model_bind_group: model_bg,
            alpha_mode,
            pipeline_kind: MaterialPipelineKind::Pbr,
            material_passes: passes,
            casts_shadows: false,
            indirect_args_offset: None,
            sort_key: SortKey::default(),
            crossfade: false,
            double_sided: false,
        };
        match spec.route {
            Route::Deferred => draw_lists.gbuffer.push(command),
            Route::Transmissive => draw_lists.transmissive.push(command),
            Route::Transparent => draw_lists.transparent.push(command),
        }
    }

    let hdr_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "glass_hdr",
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
    world.insert_resource(deferred_pipeline);
    world.insert_resource(scene_color_target);
    if let Some(unlit_pipeline) = unlit_pipeline {
        world.insert_resource(unlit_pipeline);
    }
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(light_buffer);
    world.insert_resource(draw_lists);

    let mut graph = RenderGraph::new(VIEW, VIEW);
    graph.import_texture("hdr", hdr_target);
    graph.set_clear_color(wgpu::Color::BLACK);
    GBufferFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    if config.transmissive_passes {
        SceneColorCopyFeature.build(&mut graph, &world);
        ForwardTransmissiveFeature.build(&mut graph, &world);
    }
    if config.transparent_pass {
        TransparentFeature.build(&mut graph, &world);
    }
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
        .expect("transmissive graph should execute");

    read_rgba8(gpu, &textures, hdr_target, VIEW, VIEW)
}

const GLASS_GRAPH: GraphConfig = GraphConfig {
    transmissive_passes: true,
    transparent_pass: false,
};

fn rgb_at(pixels: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * VIEW + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2]]
}

/// Project a world position to the pixel it lands on (camera fixed at z=5).
fn project(world_pos: Vec3) -> (u32, u32) {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(std::f32::consts::FRAC_PI_3, 1.0, 0.1, 100.0);
    let clip = proj * view * world_pos.extend(1.0);
    let ndc = clip.truncate() / clip.w;
    let sx = ((ndc.x * 0.5 + 0.5) * VIEW as f32).round() as i32;
    let sy = ((0.5 - ndc.y * 0.5) * VIEW as f32).round() as i32;
    (
        sx.clamp(0, VIEW as i32 - 1) as u32,
        sy.clamp(0, VIEW as i32 - 1) as u32,
    )
}

/// Fully transmissive glass: transmission 1 kills the diffuse and ambient
/// terms, so what remains is the specular glint plus whatever the snapshot
/// shows through the surface (tinted by `base_color`). Thin-walled by default
/// (thickness 0: no refraction offset, no absorption path).
fn glass_material(base_color: [f32; 4], roughness: f32) -> PbrMaterial {
    PbrMaterial {
        base_color,
        metallic: 0.0,
        roughness,
        transmission: 1.0,
        lobe_flags: MATERIAL_FLAG_TRANSMISSION,
        ..Default::default()
    }
}

/// Emissive-dominant deferred material: the dominant channel identifies the
/// sphere regardless of shading detail, and emission is light-independent.
fn emissive_material(emissive: [f32; 3]) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.0, 0.0, 0.0, 1.0],
        metallic: 0.0,
        roughness: 1.0,
        emissive_color: emissive,
        emissive_strength: 4.0,
        ..Default::default()
    }
}

const FRONT_POS: Vec3 = Vec3::new(0.0, 0.0, 1.0);
const BACK_POS: Vec3 = Vec3::new(1.0, 0.0, -1.0);
/// A huge emissive-white backdrop far behind the actors, covering the centre
/// of the frame, so "seen through the glass" pixels have a bright, known
/// scene-color source.
const BACKDROP_POS: Vec3 = Vec3::new(0.0, 0.0, -30.0);
const BACKDROP_SCALE: f32 = 20.0;

fn white_backdrop() -> SphereSpec {
    SphereSpec {
        material: emissive_material([1.0, 1.0, 1.0]),
        position: BACKDROP_POS,
        scale: BACKDROP_SCALE,
        route: Route::Deferred,
    }
}

/// A pixel inside BOTH spheres' screen footprints (between the projected
/// centres, on the shared y=0 row).
fn overlap_pixel() -> (u32, u32) {
    let (fx, fy) = project(FRONT_POS);
    let (bx, _) = project(BACK_POS);
    ((fx + bx) / 2, fy)
}

fn assert_red_dominant(px: [u8; 3], label: &str) {
    assert!(
        px[0] > 150 && px[2] < 90,
        "{label}: expected red-dominant pixel, got {px:?}"
    );
}

/// Transmission-through: a red emissive DEFERRED sphere behind a clear glass
/// sphere must shine through it. This proves the whole chain end-to-end: the
/// snapshot happens AFTER deferred lighting (a mis-ordered copy would sample
/// the cleared black target), the glass samples the snapshot at its own
/// screen position (thickness 0 = no refraction offset), and the transmitted
/// light replaces the diffuse term.
#[test]
fn transmission_shows_scene_behind_glass() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_scene(
        gpu,
        &[
            SphereSpec {
                material: glass_material([1.0, 1.0, 1.0, 1.0], 0.05),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0]),
                position: BACK_POS,
                scale: 1.0,
                route: Route::Deferred,
            },
        ],
        GLASS_GRAPH,
    );

    let (ox, oy) = overlap_pixel();
    let through = rgb_at(&pixels, ox, oy);
    eprintln!("transmission-through: overlap pixel {through:?}");
    assert_red_dominant(
        through,
        "overlap: the red deferred sphere must shine through the clear glass",
    );

    // The red sphere's exclusive region (right of the glass silhouette)
    // proves the deferred draw itself rendered normally.
    let (bx, by) = project(BACK_POS);
    let exclusive = rgb_at(&pixels, (bx + 8).min(VIEW - 1), by);
    eprintln!("transmission-through: red exclusive pixel {exclusive:?}");
    assert_red_dominant(
        exclusive,
        "the red deferred sphere must render in its exclusive region",
    );
}

/// Beer-Lambert volume absorption: red-pass attenuation
/// (attenuation_color [0.9, 0.05, 0.05], attenuation_distance 0.1) over a
/// thickness-0.25 path crushes green (sigma_g = -ln(0.05)/0.1 ~ 30/unit,
/// exp(-30 * 0.25) ~ 5e-4) while red survives (exp(-ln(0.9)/0.1 * 0.25)
/// ~ 0.77). The SAME material with attenuation_distance 0 -- the serialized
/// form of the spec's +infinity default -- absorbs nothing.
#[test]
fn volume_absorption_tints_transmitted_light() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let volume_glass = |attenuation_distance: f32| PbrMaterial {
        thickness: 0.25,
        attenuation_color: [0.9, 0.05, 0.05],
        attenuation_distance,
        ior: 1.5,
        ..glass_material([1.0, 1.0, 1.0, 1.0], 0.05)
    };
    let scene = |attenuation_distance: f32| {
        vec![
            SphereSpec {
                material: volume_glass(attenuation_distance),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            white_backdrop(),
        ]
    };

    let absorbing = render_scene(gpu, &scene(0.1), GLASS_GRAPH);
    let clear = render_scene(gpu, &scene(0.0), GLASS_GRAPH);

    // The glass centre pixel looks straight through the volume at the white
    // backdrop (view-aligned normal: the refraction ray continues straight).
    let (gx, gy) = project(FRONT_POS);
    let absorbing_px = rgb_at(&absorbing, gx, gy);
    let clear_px = rgb_at(&clear, gx, gy);
    eprintln!("beer-lambert: absorbing centre {absorbing_px:?}, distance-0 centre {clear_px:?}");

    // Red-pass filter: green dies, red survives.
    assert!(
        absorbing_px[1] < 80,
        "absorption must crush green through the volume, got {absorbing_px:?}"
    );
    assert!(
        absorbing_px[0] > 100,
        "red must survive the red-pass volume, got {absorbing_px:?}"
    );
    assert!(
        absorbing_px[0] > absorbing_px[1] + 60,
        "transmitted light must be red-shifted, got {absorbing_px:?}"
    );
    // attenuation_distance 0 = +infinity = no absorption: white passes.
    assert!(
        clear_px[0] > 150 && clear_px[1] > 150,
        "attenuation_distance 0 must mean no absorption, got {clear_px:?}"
    );
}

/// Depth-test: an opaque DEFERRED sphere in front must occlude the glass
/// behind it in their overlap (the transmissive pipeline depth-tests against
/// the loaded G-buffer depth), while the glass still renders in its exclusive
/// region (blue-tinted backdrop light proves it). If the depth test were
/// broken, the glass would overwrite the overlap with the red light crushed
/// through its blue tint (red * 0.2), failing the red-dominance assertion.
#[test]
fn opaque_in_front_occludes_glass_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_scene(
        gpu,
        &[
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0]),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Deferred,
            },
            SphereSpec {
                material: glass_material([0.2, 0.2, 1.0, 1.0], 0.05),
                position: BACK_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            white_backdrop(),
        ],
        GLASS_GRAPH,
    );

    let (ox, oy) = overlap_pixel();
    let overlap = rgb_at(&pixels, ox, oy);
    eprintln!("depth-test: overlap pixel {overlap:?}");
    assert_red_dominant(
        overlap,
        "overlap: the deferred (red) front sphere must occlude the glass behind it",
    );

    // The glass's exclusive region shows the white backdrop through the blue
    // tint: blue-dominant proves the transmissive draw actually rendered.
    let (bx, by) = project(BACK_POS);
    let exclusive = rgb_at(&pixels, (bx + 8).min(VIEW - 1), by);
    eprintln!("depth-test: glass exclusive pixel {exclusive:?}");
    assert!(
        exclusive[2] > exclusive[0] + 40,
        "blue-tinted glass must render in its exclusive region, got {exclusive:?}"
    );
}

/// Depth-write: transmissive surfaces are opaque geometry for depth purposes.
/// With the transparent pass in the graph, an alpha-blend draw BEHIND the
/// glass must be discarded by the depth the glass wrote; if depth-write were
/// off, the blue transparent sphere would blend over the glass in the
/// overlap. The transparent sphere's exclusive region proves it did render.
#[test]
fn glass_depth_write_discards_transparent_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let transparent_blue = PbrMaterial {
        base_color: [0.0, 0.0, 1.0, 0.6],
        metallic: 0.0,
        roughness: 1.0,
        emissive_color: [0.0, 0.0, 1.0],
        emissive_strength: 4.0,
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    let pixels = render_scene(
        gpu,
        &[
            SphereSpec {
                material: glass_material([1.0, 1.0, 1.0, 1.0], 0.05),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            SphereSpec {
                material: transparent_blue,
                position: BACK_POS,
                scale: 1.0,
                route: Route::Transparent,
            },
            white_backdrop(),
        ],
        GraphConfig {
            transmissive_passes: true,
            transparent_pass: true,
        },
    );

    // Overlap: the glass (showing the white backdrop) must NOT be tinted blue
    // by the transparent sphere behind it.
    let (ox, oy) = overlap_pixel();
    let overlap = rgb_at(&pixels, ox, oy);
    eprintln!("depth-write: overlap pixel {overlap:?}");
    assert!(
        (overlap[2] as i32) - (overlap[0] as i32) < 40,
        "the transparent draw behind the glass must be depth-discarded, got {overlap:?}"
    );

    // Exclusive region: the transparent sphere blends its blue over the white
    // backdrop where no glass covers it, proving the draw executed.
    let (bx, by) = project(BACK_POS);
    let exclusive = rgb_at(&pixels, (bx + 8).min(VIEW - 1), by);
    eprintln!("depth-write: transparent exclusive pixel {exclusive:?}");
    assert!(
        exclusive[2] > exclusive[0] + 40,
        "the transparent sphere must render in its exclusive region, got {exclusive:?}"
    );
}

/// Rough transmission blurs the background: the fragment reads the pyramid
/// mip proportional to its roughness, so a sharp red-sphere edge seen through
/// rough glass loses most of its gradient compared to smooth glass.
#[test]
fn rough_transmission_blurs_background() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let scene = |roughness: f32| {
        vec![
            SphereSpec {
                material: glass_material([1.0, 1.0, 1.0, 1.0], roughness),
                position: FRONT_POS,
                scale: 1.0,
                route: Route::Transmissive,
            },
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0]),
                position: BACK_POS,
                scale: 1.0,
                route: Route::Deferred,
            },
        ]
    };
    let sharp = render_scene(gpu, &scene(0.05), GLASS_GRAPH);
    let rough = render_scene(gpu, &scene(0.8), GLASS_GRAPH);

    // Max horizontal red-channel gradient inside a window centred on the
    // glass (the red sphere's left silhouette edge crosses it). Well inside
    // the glass footprint, so glass silhouette edges never enter the metric.
    // Red channel: the edge is a pure-red emitter over black, so red carries
    // the full 0..255 swing.
    let (gx, gy) = project(FRONT_POS);
    let max_gradient = |pixels: &[u8]| {
        let mut max_grad = 0i32;
        for y in gy - 12..gy + 12 {
            for x in gx - 12..gx + 12 {
                let grad =
                    (rgb_at(pixels, x + 1, y)[0] as i32 - rgb_at(pixels, x, y)[0] as i32).abs();
                if grad > max_grad {
                    max_grad = grad;
                }
            }
        }
        max_grad
    };
    let sharp_grad = max_gradient(&sharp);
    let rough_grad = max_gradient(&rough);
    eprintln!(
        "rough transmission: sharp max gradient {sharp_grad}, rough max gradient {rough_grad}"
    );
    assert!(
        sharp_grad > 100,
        "smooth glass must show a sharp edge through it (max gradient {sharp_grad})"
    );
    assert!(
        (rough_grad as f32) < sharp_grad as f32 * 0.5,
        "rough glass must blur the edge (rough {rough_grad} vs sharp {sharp_grad})"
    );
}

/// Byte-identity guard at the renderer level: a glass-free deferred scene
/// renders EXACTLY the same bytes whether or not the scene_color_copy and
/// forward_transmissive passes are in the graph. Both passes record zero
/// commands when the transmissive draw list is empty, so existing scenes
/// cannot be perturbed.
#[test]
fn empty_transmissive_passes_leave_scene_byte_identical() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let spheres = || {
        vec![SphereSpec {
            material: PbrMaterial {
                base_color: [0.75, 0.3, 0.2, 1.0],
                metallic: 0.1,
                roughness: 0.5,
                ..Default::default()
            },
            position: Vec3::ZERO,
            scale: 1.0,
            route: Route::Deferred,
        }]
    };
    let without_passes = render_scene(
        gpu,
        &spheres(),
        GraphConfig {
            transmissive_passes: false,
            transparent_pass: false,
        },
    );
    let with_passes = render_scene(gpu, &spheres(), GLASS_GRAPH);
    assert_eq!(
        without_passes, with_passes,
        "adding the empty snapshot + transmissive passes must not change a deferred-only scene"
    );
}

//! Forward-extended PBR opaque path guards (commit B4).
//!
//! Three layers of proof for the new `FORWARD_PBR` route:
//!
//!   1. Routing (no GPU): an opaque PBR material with any extension lobe flag
//!      routes to `FORWARD_PBR` (never `GBUFFER`); a plain opaque PBR material
//!      keeps the deferred `GBUFFER` route; a transparent PBR material stays on
//!      `TRANSPARENT` even with lobe flags set.
//!
//!   2. Graph ordering (no GPU): the `forward_opaque_pbr` pass compiles after
//!      `deferred_lighting`, purely from its declared reads (gbuffer `depth`)
//!      and writes (`hdr` after the deferred write).
//!
//!   3. GPU behaviour (Metal readback):
//!      * the SAME lit sphere rendered deferred vs forced-forward (via the
//!        SPECULAR lobe bit at its neutral KHR defaults -- F0 0.04, f90 1.0,
//!        the exact standard dielectric reflectance -- so both paths shade
//!        identical Cook-Torrance) scores MSSIM >= 0.98;
//!      * two overlapping spheres, one per path, occlude each other correctly
//!        BOTH ways (deferred-in-front hides the forward draw behind it, and a
//!        forward draw in front covers the deferred one), proving the forward
//!        pipeline depth-tests against the loaded G-buffer depth;
//!      * a deferred-only scene renders byte-identically whether or not the
//!        (empty) forward pass is in the graph.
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
    ForwardOpaquePbrFeature, GBufferFeature, GpuLight, InstanceGpuBuffer, LightBuffer, Material,
    MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind, PbrMaterial, PbrPipelineRes,
    SortKey, MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN,
    MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{GpuMesh, MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec3};
use image::RgbImage;
use image_compare::Algorithm;

const VIEW: u32 = 128;

// ---------------------------------------------------------------------------
// 1. Routing (no GPU)
// ---------------------------------------------------------------------------

#[test]
fn plain_opaque_pbr_routes_to_gbuffer() {
    let info = PbrMaterial::default().pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::TRANSPARENT));
    assert!(info.passes.contains(MaterialPassMask::DEPTH));
    assert!(info.passes.contains(MaterialPassMask::SHADOW));
}

#[test]
fn every_lobe_flag_routes_opaque_pbr_to_forward() {
    // TRANSMISSION is absent here on purpose: since B7 it routes to its own
    // FORWARD_TRANSMISSIVE pass (covered below), not FORWARD_PBR.
    for lobe in [
        MATERIAL_FLAG_CLEARCOAT,
        MATERIAL_FLAG_SHEEN,
        MATERIAL_FLAG_SPECULAR,
        MATERIAL_FLAG_ANISOTROPY,
    ] {
        let material = PbrMaterial {
            lobe_flags: lobe,
            ..Default::default()
        };
        assert!(material.has_extension_lobes());
        let info = material.pass_info();
        assert!(
            info.passes.contains(MaterialPassMask::FORWARD_PBR),
            "lobe bit {lobe:#x} must route to FORWARD_PBR"
        );
        assert!(
            !info.passes.contains(MaterialPassMask::GBUFFER),
            "lobe bit {lobe:#x} must not route to the deferred GBUFFER"
        );
        assert!(
            !info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE),
            "lobe bit {lobe:#x} must not route to FORWARD_TRANSMISSIVE"
        );
        // Depth/shadow participation is unchanged: the material is still opaque.
        assert!(info.passes.contains(MaterialPassMask::DEPTH));
        assert!(info.passes.contains(MaterialPassMask::SHADOW));
    }
}

/// The transmission lobe wins the routing: even combined with other lobes, an
/// opaque transmissive PBR material goes to FORWARD_TRANSMISSIVE (where all of
/// its lobes shade), never FORWARD_PBR or GBUFFER, while keeping the opaque
/// depth semantics (DEPTH + SHADOW) that TRANSPARENT would drop.
#[test]
fn transmission_routes_to_forward_transmissive_and_wins_over_lobes() {
    for lobe_flags in [
        MATERIAL_FLAG_TRANSMISSION,
        MATERIAL_FLAG_TRANSMISSION | MATERIAL_FLAG_CLEARCOAT,
        MATERIAL_FLAG_TRANSMISSION | MATERIAL_FLAG_SHEEN | MATERIAL_FLAG_SPECULAR,
    ] {
        let material = PbrMaterial {
            lobe_flags,
            ..Default::default()
        };
        assert!(material.has_extension_lobes());
        let info = material.pass_info();
        assert!(
            info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE),
            "flags {lobe_flags:#x} must route to FORWARD_TRANSMISSIVE"
        );
        assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
        assert!(!info.passes.contains(MaterialPassMask::GBUFFER));
        assert!(!info.passes.contains(MaterialPassMask::TRANSPARENT));
        // Transmission is glass, not alpha blending: opaque depth semantics.
        assert!(info.passes.contains(MaterialPassMask::DEPTH));
        assert!(info.passes.contains(MaterialPassMask::SHADOW));
    }
}

/// A transparent (alpha-blend) PBR material stays on TRANSPARENT even with the
/// transmission flag: alpha blending already composites it in the transparent
/// pass, and the snapshot pass never sees it.
#[test]
fn transparent_transmission_stays_transparent() {
    let material = PbrMaterial {
        alpha_mode: AlphaMode::Blend,
        lobe_flags: MATERIAL_FLAG_TRANSMISSION,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::TRANSPARENT));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE));
}

#[test]
fn transparent_pbr_with_lobes_stays_transparent() {
    let material = PbrMaterial {
        alpha_mode: AlphaMode::Blend,
        lobe_flags: MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_SHEEN,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::TRANSPARENT));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));
}

#[test]
fn lobe_flags_reach_the_material_flags_uniform_word() {
    let material = PbrMaterial {
        double_sided: true,
        lobe_flags: MATERIAL_FLAG_SPECULAR,
        ..Default::default()
    };
    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_SPECULAR, 0);
    // Bit 0 (double-sided) coexists with the lobe bits.
    assert_ne!(uniforms.texture_flags[1] & 1, 0);
}

/// The lobe block (bytes 96..176) for a default material carries the
/// physically-neutral KHR defaults (specular 1.0 / white, ior 1.5, attenuation
/// white) and zeros everywhere else. The deferred shader (`fs_main`) never
/// reads past `texture_flags`, and every lobe shader branch is gated on a
/// `texture_flags.y` bit that a default material leaves clear, so these
/// values never influence shading until a lobe is authored. Neutral (rather
/// than zero) matters: a zero ior would make `f0_from_ior` return 1.0 and
/// mirror every specular-flagged surface.
#[test]
fn lobe_block_carries_neutral_defaults() {
    let uniforms = PbrMaterial::default().to_uniforms();
    let bytes = bytemuck::bytes_of(&uniforms);
    assert_eq!(bytes.len(), 176);
    // No lobe flags set: every shader branch that reads the block is off.
    assert_eq!(uniforms.texture_flags[1], 0);
    // Clearcoat / anisotropy / sheen rest at zero.
    assert_eq!(uniforms.clearcoat_factor, 0.0);
    assert_eq!(uniforms.clearcoat_roughness, 0.0);
    assert_eq!(uniforms.anisotropy_strength, 0.0);
    assert_eq!(uniforms.anisotropy_rotation, 0.0);
    assert_eq!(uniforms.sheen_color, [0.0; 3]);
    assert_eq!(uniforms.sheen_roughness, 0.0);
    // Specular / ior / volume rest at their physically-neutral spec defaults.
    assert_eq!(uniforms.specular_color, [1.0; 3]);
    assert_eq!(uniforms.specular_factor, 1.0);
    assert_eq!(uniforms.ior, 1.5);
    assert_eq!(uniforms.attenuation_color, [1.0; 3]);
    // 0.0 is the serialized form of the spec's +infinity default (no absorption).
    assert_eq!(uniforms.attenuation_distance, 0.0);
    assert_eq!(uniforms.transmission_factor, 0.0);
    assert_eq!(uniforms.thickness, 0.0);
}

/// Routing + uniform packing for an authored clearcoat material: the opaque
/// draw promotes to FORWARD_PBR, the CLEARCOAT flag reaches the material_flags
/// word, and the coat scalars land in the reserved lobe block.
#[test]
fn clearcoat_material_routes_forward_and_fills_uniforms() {
    let material = PbrMaterial {
        clearcoat: 0.8,
        clearcoat_roughness: 0.2,
        lobe_flags: MATERIAL_FLAG_CLEARCOAT,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));

    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_CLEARCOAT, 0);
    assert_eq!(uniforms.clearcoat_factor, 0.8);
    assert_eq!(uniforms.clearcoat_roughness, 0.2);
}

/// A coat-free material (clearcoat 0, no lobe flag) keeps the deferred
/// G-buffer route with the clearcoat fields at rest and the lobe-flag word
/// clear, so the deferred output is byte-compatible with the pre-clearcoat
/// renderer (`fs_main` never reads the lobe block).
#[test]
fn clearcoat_zero_material_stays_deferred_byte_compatible() {
    let material = PbrMaterial {
        clearcoat: 0.0,
        lobe_flags: 0,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    let uniforms = material.to_uniforms();
    assert_eq!(uniforms.texture_flags[1], 0);
    assert_eq!(uniforms.clearcoat_factor, 0.0);
    assert_eq!(uniforms.clearcoat_roughness, 0.0);
}

/// Routing + uniform packing for an authored sheen material: the opaque draw
/// promotes to FORWARD_PBR, the SHEEN flag reaches the material_flags word, and
/// the sheen scalars (tint RGB + roughness) land in the reserved lobe block.
#[test]
fn sheen_material_routes_forward_and_fills_uniforms() {
    let material = PbrMaterial {
        sheen_color: [0.9, 0.4, 0.1],
        sheen_roughness: 0.3,
        lobe_flags: MATERIAL_FLAG_SHEEN,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));

    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_SHEEN, 0);
    assert_eq!(uniforms.sheen_color, [0.9, 0.4, 0.1]);
    assert_eq!(uniforms.sheen_roughness, 0.3);
}

/// A sheen-free material (black tint, no lobe flag) keeps the deferred G-buffer
/// route with the sheen fields at rest and the lobe-flag word clear, so the
/// deferred output is byte-compatible with the pre-sheen renderer (`fs_main`
/// never reads the lobe block).
#[test]
fn sheen_free_material_stays_deferred_byte_compatible() {
    let material = PbrMaterial {
        sheen_color: [0.0, 0.0, 0.0],
        lobe_flags: 0,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    let uniforms = material.to_uniforms();
    assert_eq!(uniforms.texture_flags[1], 0);
    assert_eq!(uniforms.sheen_color, [0.0; 3]);
    assert_eq!(uniforms.sheen_roughness, 0.0);
}

/// Routing + uniform packing for an authored anisotropy material: the opaque
/// draw promotes to FORWARD_PBR, the ANISOTROPY flag reaches the material_flags
/// word, and the strength + rotation scalars land in the lobe block (filling
/// the pair reserved by the earlier lobe commits).
#[test]
fn anisotropy_material_routes_forward_and_fills_uniforms() {
    let material = PbrMaterial {
        anisotropy_strength: 0.6,
        anisotropy_rotation: 1.25,
        lobe_flags: MATERIAL_FLAG_ANISOTROPY,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::FORWARD_PBR));
    assert!(!info.passes.contains(MaterialPassMask::GBUFFER));

    let uniforms = material.to_uniforms();
    assert_ne!(uniforms.texture_flags[1] & MATERIAL_FLAG_ANISOTROPY, 0);
    assert_eq!(uniforms.anisotropy_strength, 0.6);
    assert_eq!(uniforms.anisotropy_rotation, 1.25);
}

/// An isotropic material (anisotropy 0, no lobe flag) keeps the deferred
/// G-buffer route with the anisotropy fields at rest and the lobe-flag word
/// clear, so the deferred output stays byte-compatible and, even were the flag
/// forced on, `pbr_light` keys the anisotropic branch on a non-zero strength.
#[test]
fn anisotropy_zero_material_stays_deferred_byte_compatible() {
    let material = PbrMaterial {
        anisotropy_strength: 0.0,
        anisotropy_rotation: 0.0,
        lobe_flags: 0,
        ..Default::default()
    };
    let info = material.pass_info();
    assert!(info.passes.contains(MaterialPassMask::GBUFFER));
    assert!(!info.passes.contains(MaterialPassMask::FORWARD_PBR));
    let uniforms = material.to_uniforms();
    assert_eq!(uniforms.texture_flags[1], 0);
    assert_eq!(uniforms.anisotropy_strength, 0.0);
    assert_eq!(uniforms.anisotropy_rotation, 0.0);
}

// ---------------------------------------------------------------------------
// 2. Graph ordering (no GPU)
// ---------------------------------------------------------------------------

/// The forward-opaque pass must compile after deferred_lighting: it loads the
/// G-buffer depth (read edge on `depth`) and appends to the `hdr` writer chain
/// that deferred_lighting starts. No explicit ordering hints exist; the order
/// emerges from the declared reads/writes alone.
#[test]
fn forward_opaque_pass_orders_after_deferred_lighting() {
    let world = World::new();
    let mut graph = RenderGraph::new(VIEW, VIEW);
    // Register in plugin order (gbuffer, deferred, forward) and compile.
    GBufferFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    ForwardOpaquePbrFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec!["gbuffer", "deferred_lighting", "forward_opaque_pbr"]
    );
}

// ---------------------------------------------------------------------------
// 3. GPU behaviour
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
            eprintln!("skipping forward_opaque_pbr test: no adapter available");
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
            label: "fwd_white",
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
        label: Some("fwd_readback"),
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
    ForwardPbr,
}

struct SphereSpec {
    material: PbrMaterial,
    position: Vec3,
    route: Route,
}

/// Render `spheres` through the real gbuffer + deferred_lighting +
/// forward_opaque_pbr graph and read back the `hdr` target (Rgba8Unorm).
/// `include_forward_pass` toggles whether `ForwardOpaquePbrFeature` is built
/// into the graph at all (for the empty-pass byte-identity guard).
fn render_spheres(gpu: &GpuDevice, spheres: &[SphereSpec], include_forward_pass: bool) -> Vec<u8> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    // Rgba8Unorm hdr keeps the readback + SSIM simple; both paths write the
    // same format so the comparison is apples-to-apples.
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
    // forward path has no shadow bindings, so both paths shade shadow-free.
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
        let model_matrix = Mat4::from_translation(spec.position);
        let (_model_buf, model_bg) = create_model_bind_group(
            gpu,
            &mut buffers,
            &mut bind_groups,
            model_bg_layout,
            &model_matrix,
        );
        let passes = match spec.route {
            Route::Deferred => MaterialPassMask::GBUFFER,
            Route::ForwardPbr => MaterialPassMask::FORWARD_PBR,
        };
        let command = DrawCommand {
            entity_index: index as u32,
            material_id: MaterialId(AssetId::NIL),
            gpu_mesh: gpu_mesh.clone(),
            vertex_buffer_override: None,
            model_matrix,
            bounds_center: spec.position,
            bounds_radius: 1.0,
            material_bind_groups: MaterialPassBindGroups::for_passes(passes, material_bg),
            model_bind_group: model_bg,
            alpha_mode: AlphaMode::Opaque,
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
            Route::ForwardPbr => draw_lists.forward_pbr.push(command),
        }
    }

    let hdr_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "fwd_hdr",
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
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(light_buffer);
    world.insert_resource(draw_lists);

    let mut graph = RenderGraph::new(VIEW, VIEW);
    graph.import_texture("hdr", hdr_target);
    graph.set_clear_color(wgpu::Color::BLACK);
    GBufferFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    if include_forward_pass {
        ForwardOpaquePbrFeature.build(&mut graph, &world);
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
        .expect("pbr graph should execute");

    read_rgba8(gpu, &textures, hdr_target, VIEW, VIEW)
}

fn rgba_to_rgb_image(pixels: &[u8]) -> RgbImage {
    let mut img = RgbImage::new(VIEW, VIEW);
    for y in 0..VIEW {
        for x in 0..VIEW {
            let i = ((y * VIEW + x) * 4) as usize;
            img.put_pixel(x, y, image::Rgb([pixels[i], pixels[i + 1], pixels[i + 2]]));
        }
    }
    img
}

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

/// The lit-sphere material both SSIM renders share. No lobe parameters are
/// authored; the forced-forward variant only flips the SPECULAR flag bit to
/// promote the draw onto the forward path. The specular lobe at its neutral
/// KHR defaults (specular 1.0 / white, ior 1.5) resolves to F0 0.04 and f90
/// 1.0 -- exactly the standard dielectric reflectance -- so both paths shade
/// the same Cook-Torrance BRDF. (ANISOTROPY, which is a live stretch lobe as
/// of B8, is deliberately not used as the neutral forward marker.)
fn ssim_sphere_material(lobe_flags: u32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.75, 0.3, 0.2, 1.0],
        metallic: 0.1,
        roughness: 0.5,
        lobe_flags,
        ..Default::default()
    }
}

/// SSIM guard: the same lit sphere via deferred vs forced-forward must agree
/// to MSSIM >= 0.98. Differences come only from G-buffer quantization (Rgba8
/// albedo, fp16 normal, fp16-packed NDC depth for position reconstruction),
/// not from shading logic.
#[test]
fn forward_and_deferred_sphere_shading_match() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let deferred = render_spheres(
        gpu,
        &[SphereSpec {
            material: ssim_sphere_material(0),
            position: Vec3::ZERO,
            route: Route::Deferred,
        }],
        true,
    );
    let forward = render_spheres(
        gpu,
        &[SphereSpec {
            material: ssim_sphere_material(MATERIAL_FLAG_SPECULAR),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    // Sanity: the sphere is actually rendered in both images (not background).
    let (cx, cy) = project(Vec3::ZERO);
    assert_ne!(
        rgb_at(&deferred, cx, cy),
        [0, 0, 0],
        "deferred sphere must cover the centre pixel"
    );
    assert_ne!(
        rgb_at(&forward, cx, cy),
        [0, 0, 0],
        "forward sphere must cover the centre pixel"
    );

    let deferred_img = rgba_to_rgb_image(&deferred);
    let forward_img = rgba_to_rgb_image(&forward);
    let similarity = image_compare::rgb_similarity_structure(
        &Algorithm::MSSIMSimple,
        &deferred_img,
        &forward_img,
    )
    .expect("MSSIM compare on equal-size images");
    eprintln!(
        "forward_opaque_pbr SSIM(deferred, forward) = {:.6}",
        similarity.score
    );
    assert!(
        similarity.score >= 0.98,
        "deferred vs forced-forward sphere MSSIM {:.6} fell below 0.98",
        similarity.score
    );
}

/// A clearcoat sphere material: a rough, near-dielectric base so the coat's
/// tight secondary highlight stands out. Both the coated and uncoated variants
/// route FORWARD_PBR through the identical pipeline; only the coat strength
/// differs, isolating the clearcoat lobe's contribution.
fn clearcoat_sphere_material(clearcoat: f32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.25, 0.12, 0.1, 1.0],
        metallic: 0.0,
        // A broad, dim base highlight (rough 0.7) under a much tighter coat
        // highlight (rough 0.25). The coat stays wide enough to land on several
        // pixels of the ~34px sphere yet clearly distinct from the base lobe.
        roughness: 0.7,
        clearcoat,
        clearcoat_roughness: 0.25,
        lobe_flags: MATERIAL_FLAG_CLEARCOAT,
        ..Default::default()
    }
}

fn luminance(px: [u8; 3]) -> f32 {
    0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32
}

/// GPU proof of the clearcoat lobe: a clearcoat=1 low-roughness sphere shows a
/// bright secondary specular highlight that the same base material without a
/// coat (clearcoat=0) does not, while the rest of the sphere stays
/// structurally similar (the coat only perturbs a small region).
#[test]
fn clearcoat_adds_secondary_highlight() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let plain = render_spheres(
        gpu,
        &[SphereSpec {
            material: clearcoat_sphere_material(0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let coated = render_spheres(
        gpu,
        &[SphereSpec {
            material: clearcoat_sphere_material(1.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    // Both actually render the sphere.
    let (cx, cy) = project(Vec3::ZERO);
    assert_ne!(
        rgb_at(&plain, cx, cy),
        [0, 0, 0],
        "uncoated sphere must cover the centre pixel"
    );
    assert_ne!(
        rgb_at(&coated, cx, cy),
        [0, 0, 0],
        "coated sphere must cover the centre pixel"
    );

    // The coat adds a bright secondary highlight: measure the largest per-pixel
    // luminance increase and the size of the brightened region.
    let mut max_increase = 0.0f32;
    let mut brightened_pixels = 0u32;
    for y in 0..VIEW {
        for x in 0..VIEW {
            let delta = luminance(rgb_at(&coated, x, y)) - luminance(rgb_at(&plain, x, y));
            if delta > max_increase {
                max_increase = delta;
            }
            if delta > 20.0 {
                brightened_pixels += 1;
            }
        }
    }
    eprintln!(
        "clearcoat highlight: max_increase={max_increase:.1}, brightened_pixels={brightened_pixels}"
    );
    assert!(
        max_increase > 40.0,
        "clearcoat must add a visible secondary highlight (max luminance increase {max_increase:.1})"
    );
    assert!(
        brightened_pixels >= 3,
        "clearcoat highlight must brighten a region, not a single fluke pixel \
         (brightened {brightened_pixels} pixels)"
    );

    // Structural similarity elsewhere: the coat perturbs only a small region,
    // so the two images stay broadly similar.
    let plain_img = rgba_to_rgb_image(&plain);
    let coated_img = rgba_to_rgb_image(&coated);
    let similarity =
        image_compare::rgb_similarity_structure(&Algorithm::MSSIMSimple, &plain_img, &coated_img)
            .expect("MSSIM compare on equal-size images");
    eprintln!("clearcoat SSIM(plain, coated) = {:.6}", similarity.score);
    assert!(
        similarity.score >= 0.80,
        "clearcoat should preserve overall structure (SSIM {:.6})",
        similarity.score
    );
}

/// A sheen sphere material: a dark, near-dielectric base so the sheen's grazing
/// rim stands out with its tint. Both the sheened and sheen-free variants route
/// FORWARD_PBR through the identical pipeline; only the sheen tint differs,
/// isolating the sheen lobe's contribution. `sheen_roughness` 0.3 keeps the
/// Charlie lobe broad enough to land on several rim pixels of the ~34px sphere.
fn sheen_sphere_material(sheen_color: [f32; 3]) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.12, 0.12, 0.13, 1.0],
        metallic: 0.0,
        roughness: 0.6,
        sheen_color,
        sheen_roughness: 0.3,
        lobe_flags: MATERIAL_FLAG_SHEEN,
        ..Default::default()
    }
}

/// GPU proof of the sheen lobe: a sheened sphere shows a bright grazing rim that
/// carries the sheen tint, which the same base material without sheen (black
/// tint) does not, while the sphere centre (near-normal incidence) changes far
/// less than the rim. The sheen tint is blue, so the brightened rim's blue
/// channel must rise well above its red channel.
#[test]
fn sheen_brightens_grazing_rim_with_tint() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let sheen_tint = [0.15, 0.4, 0.95];
    let plain = render_spheres(
        gpu,
        &[SphereSpec {
            material: sheen_sphere_material([0.0, 0.0, 0.0]),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let sheened = render_spheres(
        gpu,
        &[SphereSpec {
            material: sheen_sphere_material(sheen_tint),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    // Both actually render the sphere.
    let (cx, cy) = project(Vec3::ZERO);
    assert_ne!(
        rgb_at(&plain, cx, cy),
        [0, 0, 0],
        "sheen-free sphere must cover the centre pixel"
    );
    assert_ne!(
        rgb_at(&sheened, cx, cy),
        [0, 0, 0],
        "sheened sphere must cover the centre pixel"
    );

    // Scan for the sheen rim: pixels that brightened, plus the per-channel delta
    // summed over them (to prove the tint hue).
    let mut max_increase = 0.0f32;
    let mut brightened_pixels = 0u32;
    let mut sum_dr = 0.0f32;
    let mut sum_db = 0.0f32;
    for y in 0..VIEW {
        for x in 0..VIEW {
            let p = rgb_at(&plain, x, y);
            let s = rgb_at(&sheened, x, y);
            let delta = luminance(s) - luminance(p);
            if delta > max_increase {
                max_increase = delta;
            }
            if delta > 15.0 {
                brightened_pixels += 1;
                sum_dr += s[0] as f32 - p[0] as f32;
                sum_db += s[2] as f32 - p[2] as f32;
            }
        }
    }
    eprintln!(
        "sheen rim: max_increase={max_increase:.1}, brightened_pixels={brightened_pixels}, \
         sum_dr={sum_dr:.0}, sum_db={sum_db:.0}"
    );
    assert!(
        max_increase > 24.0,
        "sheen must add a visible grazing rim (max luminance increase {max_increase:.1})"
    );
    assert!(
        brightened_pixels >= 8,
        "sheen rim must brighten a region, not a fluke pixel (brightened {brightened_pixels})"
    );
    // Tint: a blue sheen must raise blue far more than red across the rim.
    assert!(
        sum_db > sum_dr * 1.5,
        "sheen rim must carry the blue tint (sum_db {sum_db:.0} vs sum_dr {sum_dr:.0})"
    );

    // Centre stays similar: near-normal incidence gets little sheen, so the
    // centre pixel changes far less than the brightest rim pixel.
    let center_delta = luminance(rgb_at(&sheened, cx, cy)) - luminance(rgb_at(&plain, cx, cy));
    eprintln!("sheen centre delta = {center_delta:.1}");
    assert!(
        center_delta < max_increase * 0.5,
        "sheen centre must change less than the rim (centre {center_delta:.1}, rim {max_increase:.1})"
    );

    // Overall structure preserved (sheen perturbs mostly the rim).
    let plain_img = rgba_to_rgb_image(&plain);
    let sheened_img = rgba_to_rgb_image(&sheened);
    let similarity =
        image_compare::rgb_similarity_structure(&Algorithm::MSSIMSimple, &plain_img, &sheened_img)
            .expect("MSSIM compare on equal-size images");
    eprintln!("sheen SSIM(plain, sheened) = {:.6}", similarity.score);
    assert!(
        similarity.score >= 0.70,
        "sheen should preserve overall structure (SSIM {:.6})",
        similarity.score
    );
}

/// Emissive-dominant materials so the overlap pixel's dominant channel
/// identifies which sphere won the depth test regardless of shading detail.
fn emissive_material(emissive: [f32; 3], lobe_flags: u32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.0, 0.0, 0.0, 1.0],
        metallic: 0.0,
        roughness: 1.0,
        emissive_color: emissive,
        emissive_strength: 4.0,
        lobe_flags,
        ..Default::default()
    }
}

const FRONT_POS: Vec3 = Vec3::new(0.0, 0.0, 1.0);
const BACK_POS: Vec3 = Vec3::new(1.0, 0.0, -1.0);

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

fn assert_blue_dominant(px: [u8; 3], label: &str) {
    assert!(
        px[2] > 150 && px[0] < 90,
        "{label}: expected blue-dominant pixel, got {px:?}"
    );
}

/// Depth correctness, way 1: a DEFERRED sphere in front must occlude a FORWARD
/// sphere behind it in their overlap (the forward pipeline depth-tests against
/// the loaded G-buffer depth), while the forward sphere still renders in its
/// exclusive region.
#[test]
fn deferred_front_occludes_forward_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_spheres(
        gpu,
        &[
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0], 0),
                position: FRONT_POS,
                route: Route::Deferred,
            },
            SphereSpec {
                material: emissive_material([0.0, 0.0, 1.0], MATERIAL_FLAG_SPECULAR),
                position: BACK_POS,
                route: Route::ForwardPbr,
            },
        ],
        true,
    );

    let (ox, oy) = overlap_pixel();
    assert_red_dominant(
        rgb_at(&pixels, ox, oy),
        "overlap: deferred (red) front sphere must occlude the forward (blue) sphere",
    );

    // The forward sphere's exclusive region (right of the front sphere's
    // silhouette) proves the forward draw actually rendered.
    let (bx, by) = project(BACK_POS);
    let exclusive_x = (bx + 8).min(VIEW - 1);
    assert_blue_dominant(
        rgb_at(&pixels, exclusive_x, by),
        "forward (blue) sphere must render in its exclusive region",
    );
}

/// Depth correctness, way 2 (swapped): a FORWARD sphere in front must cover the
/// DEFERRED sphere behind it in their overlap, while the deferred sphere still
/// renders in its exclusive region.
#[test]
fn forward_front_covers_deferred_behind() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let pixels = render_spheres(
        gpu,
        &[
            SphereSpec {
                material: emissive_material([0.0, 0.0, 1.0], MATERIAL_FLAG_SPECULAR),
                position: FRONT_POS,
                route: Route::ForwardPbr,
            },
            SphereSpec {
                material: emissive_material([1.0, 0.0, 0.0], 0),
                position: BACK_POS,
                route: Route::Deferred,
            },
        ],
        true,
    );

    let (ox, oy) = overlap_pixel();
    assert_blue_dominant(
        rgb_at(&pixels, ox, oy),
        "overlap: forward (blue) front sphere must cover the deferred (red) sphere",
    );

    let (bx, by) = project(BACK_POS);
    let exclusive_x = (bx + 8).min(VIEW - 1);
    assert_red_dominant(
        rgb_at(&pixels, exclusive_x, by),
        "deferred (red) sphere must render in its exclusive region",
    );
}

/// Byte-identity guard at the renderer level: a deferred-only scene renders
/// EXACTLY the same bytes whether or not the (empty) forward_opaque_pbr pass is
/// in the graph. Materials without lobes never enter the forward list, so the
/// new pass cannot perturb existing scenes.
#[test]
fn empty_forward_pass_leaves_deferred_scene_byte_identical() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let spheres = || {
        vec![SphereSpec {
            material: ssim_sphere_material(0),
            position: Vec3::ZERO,
            route: Route::Deferred,
        }]
    };
    let without_pass = render_spheres(gpu, &spheres(), false);
    let with_pass = render_spheres(gpu, &spheres(), true);
    assert_eq!(
        without_pass, with_pass,
        "adding the empty forward_opaque_pbr pass must not change a deferred-only scene"
    );
}

// ---------------------------------------------------------------------------
// 3b. Anisotropic specular lobe (B8) GPU behaviour
// ---------------------------------------------------------------------------

/// A pure-metallic sphere whose only lit response is the specular lobe (no
/// diffuse, no emissive, no ambient), so a luminance threshold isolates the
/// specular highlight. The ANISOTROPY flag is set; a strength of 0 keeps
/// `pbr_light` on the standard isotropic branch (round highlight) while a
/// non-zero strength stretches it along the (rotated) surface tangent.
fn aniso_sphere_material(strength: f32, rotation: f32) -> PbrMaterial {
    PbrMaterial {
        base_color: [0.85, 0.85, 0.85, 1.0],
        metallic: 1.0,
        roughness: 0.45,
        anisotropy_strength: strength,
        anisotropy_rotation: rotation,
        lobe_flags: MATERIAL_FLAG_ANISOTROPY,
        ..Default::default()
    }
}

/// Bounding box (min_x, min_y, max_x, max_y inclusive) of the pixels whose
/// Rec.709 luminance is at least `frac` of the image's peak luminance. Returns
/// `None` when the image is entirely black.
fn bright_bbox(pixels: &[u8], frac: f32) -> Option<(u32, u32, u32, u32)> {
    let lum = |p: [u8; 3]| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
    let mut peak = 0.0f32;
    for y in 0..VIEW {
        for x in 0..VIEW {
            peak = peak.max(lum(rgb_at(pixels, x, y)));
        }
    }
    if peak <= 0.0 {
        return None;
    }
    let thresh = peak * frac;
    let mut bbox: Option<(u32, u32, u32, u32)> = None;
    for y in 0..VIEW {
        for x in 0..VIEW {
            if lum(rgb_at(pixels, x, y)) >= thresh {
                bbox = Some(match bbox {
                    None => (x, y, x, y),
                    Some((minx, miny, maxx, maxy)) => {
                        (minx.min(x), miny.min(y), maxx.max(x), maxy.max(y))
                    }
                });
            }
        }
    }
    bbox
}

/// Highlight extent as (width, height) in pixels from the thresholded bounding
/// box, and the signed elongation `width / height` (> 1 = wider than tall).
fn highlight_dims(pixels: &[u8]) -> (f32, f32) {
    let (x0, y0, x1, y1) = bright_bbox(pixels, 0.5).expect("a specular highlight must be present");
    ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32)
}

/// A strongly anisotropic highlight is measurably more elongated than the
/// isotropic one rendered from the same material with strength 0. Both share
/// the forward path and every other parameter, so the only difference is the
/// anisotropic GGX lobe stretching the highlight along the surface tangent.
#[test]
fn anisotropic_highlight_stretches_vs_isotropic() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let iso = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.0, 0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let aniso = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.9, 0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    let (iw, ih) = highlight_dims(&iso);
    let (aw, ah) = highlight_dims(&aniso);
    // Elongation measured as the aspect ratio of the longer over the shorter
    // side, so the assertion is agnostic to which screen axis the tangent maps
    // onto.
    let iso_elong = iw.max(ih) / iw.min(ih);
    let aniso_elong = aw.max(ah) / aw.min(ah);
    eprintln!(
        "anisotropy stretch: iso bbox {iw}x{ih} (elong {iso_elong:.3}), \
         aniso bbox {aw}x{ah} (elong {aniso_elong:.3})"
    );
    // The isotropic highlight is close to round; the anisotropic one is clearly
    // stretched. A comfortable margin keeps the guard robust to the ~31px
    // sphere's integer-pixel bounding-box quantization.
    assert!(
        iso_elong < 1.35,
        "isotropic highlight should be roughly round (elong {iso_elong:.3})"
    );
    assert!(
        aniso_elong > iso_elong + 0.4,
        "anisotropic highlight ({aniso_elong:.3}) should be clearly more elongated \
         than the isotropic one ({iso_elong:.3})"
    );
}

/// Rotating the anisotropy direction by pi/2 swaps the stretch axis: whichever
/// screen dimension the highlight was longer along at rotation 0, it becomes
/// longer along the perpendicular dimension at rotation pi/2.
#[test]
fn anisotropy_rotation_swaps_stretch_axis() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let rot0 = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.9, 0.0),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );
    let rot90 = render_spheres(
        gpu,
        &[SphereSpec {
            material: aniso_sphere_material(0.9, std::f32::consts::FRAC_PI_2),
            position: Vec3::ZERO,
            route: Route::ForwardPbr,
        }],
        true,
    );

    let (w0, h0) = highlight_dims(&rot0);
    let (w90, h90) = highlight_dims(&rot90);
    // Signed aspect (width / height): > 1 means the highlight is wider than
    // tall. A pi/2 rotation must flip which side of 1.0 the aspect lands on.
    let aspect0 = w0 / h0;
    let aspect90 = w90 / h90;
    eprintln!(
        "anisotropy rotation: rot0 bbox {w0}x{h0} (aspect {aspect0:.3}), \
         rot90 bbox {w90}x{h90} (aspect {aspect90:.3})"
    );
    // Both must be visibly elongated (not near-square, which would make the
    // axis ambiguous).
    assert!(
        (aspect0 - 1.0).abs() > 0.25,
        "rot0 highlight should be clearly elongated (aspect {aspect0:.3})"
    );
    assert!(
        (aspect90 - 1.0).abs() > 0.25,
        "rot90 highlight should be clearly elongated (aspect {aspect90:.3})"
    );
    // The stretch axis swaps: the aspect crosses 1.0 between the two rotations.
    assert!(
        (aspect0 > 1.0) != (aspect90 > 1.0),
        "pi/2 rotation must swap the stretch axis: rot0 aspect {aspect0:.3}, \
         rot90 aspect {aspect90:.3}"
    );
}

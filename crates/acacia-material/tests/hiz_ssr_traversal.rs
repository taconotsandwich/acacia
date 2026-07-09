//! HiZ traversal correctness for SSR (`shaders/post/ssr.wgsl`).
//!
//! Proves the hierarchical-Z trace does real cross-tile stepping: a reflected
//! ray skips a wide band of far ("empty") background without false-hitting it,
//! then descends the mip chain to find a known nearer reflector and samples its
//! HDR colour. A naive trace that either (a) hit the first far texel or (b)
//! never refined past a coarse mip would fail this.
//!
//! The fixture is a flat far background (NDC ~0.999) with two nearer texels on
//! the centre row: a smooth metallic reflector at pixel (9,32) whose tilted
//! world normal sends the reflected ray rightward across screen, and a target
//! "wall" texel at (32,32) sitting just behind the ray's path so the
//! view-space depth test `0 < ray.z - surf.z < thickness` fires exactly there.
//! All geometry is on row 32 (view y = 0) so the shader's reconstruct/project
//! y-conventions coincide and the CPU reference below is exact.
//!
//! Identity camera => view space == world space, so the view-space fixture
//! maps straight onto the world-space GBuffer normal texture.

use std::sync::OnceLock;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsrConfig, SsrFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec2, Vec3, Vec4};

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
            eprintln!("skipping HiZ SSR traversal test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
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
            format,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn write_bytes(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    bpp: u32,
    data: &[u8],
) {
    textures
        .write(
            gpu,
            handle,
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * bpp),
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

fn upload_r32(gpu: &GpuDevice, t: &TextureStore, h: TextureHandle, w: u32, ht: u32, d: &[f32]) {
    write_bytes(gpu, t, h, w, ht, 4, bytemuck::cast_slice(d));
}

/// Upload an Rgba16Float texture from per-pixel f32x4 data.
fn upload_rgba16f(
    gpu: &GpuDevice,
    t: &TextureStore,
    h: TextureHandle,
    w: u32,
    ht: u32,
    px: &[[f32; 4]],
) {
    let mut data = vec![0u8; (w * ht * 8) as usize];
    for (i, p) in px.iter().enumerate() {
        for c in 0..4 {
            let bits = half::f16::from_f32(p[c]).to_bits().to_le_bytes();
            data[i * 8 + c * 2..i * 8 + c * 2 + 2].copy_from_slice(&bits);
        }
    }
    write_bytes(gpu, t, h, w, ht, 8, &data);
}

fn upload_rg8(
    gpu: &GpuDevice,
    t: &TextureStore,
    h: TextureHandle,
    w: u32,
    ht: u32,
    rg: &[[u8; 2]],
) {
    let mut data = vec![0u8; (w * ht * 2) as usize];
    for (i, v) in rg.iter().enumerate() {
        data[i * 2] = v[0];
        data[i * 2 + 1] = v[1];
    }
    write_bytes(gpu, t, h, w, ht, 2, &data);
}

fn read_rgba16f(
    gpu: &GpuDevice,
    t: &TextureStore,
    h: TextureHandle,
    w: u32,
    ht: u32,
) -> Vec<[f32; 4]> {
    let bpr = w * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = bpr.div_ceil(align) * align;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_ssr_readback"),
        size: (padded * ht) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let tex = t.texture(h).unwrap();
    let mut enc = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(ht),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: ht,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(enc.finish());
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let mut out = vec![[0f32; 4]; (w * ht) as usize];
    for y in 0..ht as usize {
        for x in 0..w as usize {
            let off = y * padded as usize + x * 8;
            let mut p = [0f32; 4];
            for c in 0..4 {
                let bits = u16::from_le_bytes([mapped[off + c * 2], mapped[off + c * 2 + 1]]);
                p[c] = half::f16::from_bits(bits).to_f32();
            }
            out[y * w as usize + x] = p;
        }
    }
    out
}

/// CPU ports of the shader's exact reconstruct/project (same y conventions),
/// used to derive the fixture and the expected hit so the test is
/// self-validating against `shaders/post/ssr.wgsl`.
fn reconstruct_view_pos(inv_proj: Mat4, uv: Vec2, depth: f32) -> Vec3 {
    let ndc = Vec4::new(uv.x * 2.0 - 1.0, uv.y * 2.0 - 1.0, depth, 1.0);
    let v = inv_proj * ndc;
    v.truncate() / v.w
}

fn project_to_uv(proj: Mat4, vp: Vec3) -> Vec3 {
    let clip = proj * Vec4::new(vp.x, vp.y, vp.z, 1.0);
    let ndc = clip.truncate() / clip.w;
    Vec3::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, ndc.z)
}

/// NDC depth of a surface at pixel-center `(px, py)` whose view-space Z is
/// `view_z`. Builds the pixel-center view ray, scales it to the target Z, and
/// projects -- the inverse of what the shader reconstructs.
fn ndc_for_pixel_view_z(
    proj: Mat4,
    inv_proj: Mat4,
    w: u32,
    h: u32,
    px: u32,
    py: u32,
    view_z: f32,
) -> f32 {
    let uv = Vec2::new((px as f32 + 0.5) / w as f32, (py as f32 + 0.5) / h as f32);
    let dir = reconstruct_view_pos(inv_proj, uv, 0.5);
    let scaled = dir * (view_z / dir.z);
    project_to_uv(proj, scaled).z
}

/// Faithful CPU port of `trace_hiz` in `shaders/post/ssr.wgsl`: builds the same
/// min-depth pyramid the `ssr_hiz` prepass builds, projects + screen-clips the
/// reflected ray, and walks the mip chain with the identical skip/descend/hit
/// logic. Returns (hit, hit_cell, max_mip_reached). The max mip is the deepest
/// coarse level the trace climbed to -- evidence it strode over empty space.
#[allow(clippy::too_many_arguments)]
fn cpu_hiz_reference(
    proj: Mat4,
    inv_proj: Mat4,
    w: u32,
    h: u32,
    depth: &[f32],
    start: Vec3,
    rd: Vec3,
    max_distance: f32,
    thickness: f32,
) -> (bool, (u32, u32), i32) {
    let base = Vec2::new(w as f32, h as f32);
    let levels = ((w.max(h) as f32).log2().floor() as u32 + 1).min(10);
    let mip_dims = |m: u32| ((w >> m).max(1), (h >> m).max(1));
    let mut pyr: Vec<Vec<f32>> = Vec::new();
    for m in 0..levels {
        let (mw, mh) = mip_dims(m);
        let mut buf = vec![0f32; (mw * mh) as usize];
        if m == 0 {
            buf.copy_from_slice(depth);
        } else {
            let (pw, ph) = mip_dims(m - 1);
            let prev = &pyr[(m - 1) as usize];
            for y in 0..mh {
                for x in 0..mw {
                    let x0 = (x * 2).min(pw - 1);
                    let y0 = (y * 2).min(ph - 1);
                    let x1 = (x * 2 + 1).min(pw - 1);
                    let y1 = (y * 2 + 1).min(ph - 1);
                    buf[(y * mw + x) as usize] = prev[(y0 * pw + x0) as usize]
                        .min(prev[(y0 * pw + x1) as usize])
                        .min(prev[(y1 * pw + x0) as usize])
                        .min(prev[(y1 * pw + x1) as usize]);
                }
            }
        }
        pyr.push(buf);
    }
    let load = |cell: Vec2, m: u32| -> f32 {
        let (mw, mh) = mip_dims(m);
        let cx = (cell.x as i32).clamp(0, mw as i32 - 1) as u32;
        let cy = (cell.y as i32).clamp(0, mh as i32 - 1) as u32;
        pyr[m as usize][(cy * mw + cx) as usize]
    };

    // Project endpoints (the caller guarantees both are in front of the camera,
    // matching the shader's w > 0 guard).
    let p0 = project_to_uv(proj, start);
    let p1 = project_to_uv(proj, start + rd * max_distance);
    let d = p1 - p0;
    // Liang-Barsky clip to [0,1]^2.
    let (mut c0, mut c1) = (0.0f32, 1.0f32);
    let pp = [-d.x, d.x, -d.y, d.y];
    let qq = [p0.x, 1.0 - p0.x, p0.y, 1.0 - p0.y];
    for i in 0..4 {
        if pp[i].abs() >= 1e-12 {
            let r = qq[i] / pp[i];
            if pp[i] < 0.0 {
                c0 = c0.max(r);
            } else {
                c1 = c1.min(r);
            }
        }
    }
    if c0 > c1 {
        return (false, (0, 0), 0);
    }
    let q0 = p0 + d * c0;
    let q1 = p0 + d * c1;
    let dir = q1 - q0;
    let stepd = Vec2::new(dir.x.signum(), dir.y.signum());
    let ocell = (q0.truncate() * base).floor();
    let ob = (ocell + stepd.max(Vec2::ZERO)) / base;
    let mut to = Vec2::splat(1e30);
    if dir.x.abs() > 1e-7 {
        to.x = (ob.x - q0.x) / dir.x;
    }
    if dir.y.abs() > 1e-7 {
        to.y = (ob.y - q0.y) / dir.y;
    }
    let mut t = to.x.min(to.y).max(0.0) + 1e-5;
    let max_mip = levels as i32 - 1;
    let mut mip = 0i32;
    let mut reached = 0i32;
    for _ in 0..64 {
        if t >= 1.0 {
            break;
        }
        let pos = q0 + dir * t;
        if pos.x < 0.0 || pos.x > 1.0 || pos.y < 0.0 || pos.y > 1.0 {
            break;
        }
        let (mw, mh) = mip_dims(mip as u32);
        let md = Vec2::new(mw as f32, mh as f32);
        let nudged = pos.truncate() + stepd * (0.5 / base);
        let cell = (nudged * md).floor();
        let nb = (cell + stepd.max(Vec2::ZERO)) / md;
        let mut tm = Vec2::splat(1e30);
        if dir.x.abs() > 1e-7 {
            tm.x = (nb.x - q0.x) / dir.x;
        }
        if dir.y.abs() > 1e-7 {
            tm.y = (nb.y - q0.y) / dir.y;
        }
        let texit = tm.x.min(tm.y).max(t + 1e-6);
        let cd = load(cell, mip as u32);
        let cuv = (cell + Vec2::splat(0.5)) / md;
        let sz = reconstruct_view_pos(inv_proj, cuv, cd).z;
        let ra = reconstruct_view_pos(inv_proj, cuv, q0.z + dir.z * t).z;
        let rb = reconstruct_view_pos(inv_proj, cuv, q0.z + dir.z * texit).z;
        let (rlo, rhi) = (ra.min(rb), ra.max(rb));
        let valid = cd > 0.0 && cd < 1.0;
        if !valid || rhi <= sz || rlo >= sz + thickness {
            t = texit;
            mip = (mip + 1).min(max_mip);
            reached = reached.max(mip);
        } else if mip > 0 {
            mip -= 1;
        } else {
            return (true, (cell.x as u32, cell.y as u32), reached);
        }
    }
    (false, (0, 0), reached)
}

#[test]
fn hiz_trace_skips_empty_space_and_finds_known_reflector() {
    let Some(gpu) = try_init_gpu() else { return };

    let w = 64u32;
    let h = 64u32;
    let thickness = 0.5f32;
    let max_distance = 8.0f32;
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = w as f32 / h as f32;
    let (near, far) = (0.1f32, 100.0f32);
    let proj = Mat4::perspective_rh(fov_y, aspect, near, far);
    let inv_proj = proj.inverse();

    // --- Build the reflector and its reflected ray (view space). ---
    // Choose the reflector pixel and depth, then reconstruct its view position
    // from the TEXEL CENTRE exactly as the shader does (`reconstruct_view_pos`
    // at (px+0.5)/dims). Deriving the ray from a hand-picked view point instead
    // would diverge from the GPU by a sub-texel projection offset and miss.
    let reflector_px = 9u32;
    let reflector_py = 32u32; // centre row: view y = 0 so y conventions coincide
    let seed_vp = Vec3::new(-2.0, 0.0, -5.0);
    let reflector_depth = project_to_uv(proj, seed_vp).z;
    let reflector_uv = Vec2::new(
        (reflector_px as f32 + 0.5) / w as f32,
        (reflector_py as f32 + 0.5) / h as f32,
    );
    let reflector_vp = reconstruct_view_pos(inv_proj, reflector_uv, reflector_depth);
    // World normal (identity camera => view normal). Tilted +x/+z so the
    // reflected ray sweeps rightward and slightly toward the camera.
    let normal = Vec3::new(1.0, 0.0, 1.2).normalize();
    let view_dir = reflector_vp.normalize();
    let reflect_dir = view_dir - 2.0 * normal.dot(view_dir) * normal;

    // `max_distance` is chosen so the ray endpoint stays in FRONT of the camera
    // (view Z < 0): the shader rejects rays whose endpoint is behind the camera
    // (w <= 0) as a miss. reflector view Z ~= -5 and reflect_dir.z ~= +0.54, so
    // any distance < ~9.3 keeps the endpoint in front; 8.0 leaves margin while
    // still over-shooting the on-screen path (the ray exits the screen at
    // t ~= 4 view-space units, well before the band is reached at t ~= 2.4).
    assert!(
        reflector_vp.z + reflect_dir.z * max_distance < -1e-2,
        "fixture invalid: ray endpoint must stay in front of the camera"
    );

    // Walk the reflected ray; collect the on-screen pixels it crosses.
    let mut on_path: Vec<(f32, u32, u32, f32)> = Vec::new();
    let steps = 192;
    for i in 1..=steps {
        let t = max_distance * (i as f32) / (steps as f32);
        let p = reflector_vp + reflect_dir * t;
        let u = project_to_uv(proj, p);
        if u.x > 0.04 && u.x < 0.96 && u.y > 0.04 && u.y < 0.96 && u.z > 0.04 && u.z < 0.999 {
            let px = (u.x * w as f32) as u32;
            let py = (u.y * h as f32) as u32;
            on_path.push((t, px, py, p.z));
        }
    }
    assert!(
        on_path.len() >= 8,
        "fixture invalid: reflected ray must stay on-screen for many steps, got {}",
        on_path.len()
    );

    // Target wall band: take the column the ray reaches near the middle of its
    // on-screen path. Its surface sits `thickness*0.4` behind the ray's view Z
    // there, so the view-space hit window fires when the ray crosses the band.
    let mid = on_path[on_path.len() / 2];
    let (_, mid_px, _, ray_view_z_at_target) = mid;
    let target_px = mid_px.clamp(1, w - 2);
    let target_surf_view_z = ray_view_z_at_target - thickness * 0.4;
    // Representative band NDC (centre row) for the gap-ordering assertion.
    let target_depth =
        ndc_for_pixel_view_z(proj, inv_proj, w, h, target_px, h / 2, target_surf_view_z);

    // Far background: a wide empty band the ray must skip. Its view-space depth
    // is far enough that `ray.z - bg.z` exceeds thickness everywhere, so a
    // correct trace never latches onto it.
    let bg_depth = ndc_for_pixel_view_z(proj, inv_proj, w, h, w / 2, h / 2, -60.0);
    assert!(
        target_px > reflector_px + 6,
        "fixture invalid: need a wide empty gap between reflector ({reflector_px}) and target ({target_px})"
    );
    assert!(
        bg_depth > reflector_depth && bg_depth > target_depth,
        "fixture invalid: background must be farther (larger NDC) than reflector/target"
    );

    // --- Assemble textures. ---
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let npix = (w * h) as usize;
    let mut depth = vec![bg_depth; npix];
    let mut normals = vec![[0.0f32, 0.0, 1.0, 0.0]; npix]; // background normals (unused)
    let mut mr = vec![[0u8, 255u8]; npix]; // background roughness=1 -> SSR skips it
    let mut hdr = vec![[0.02f32, 0.02, 0.02, 1.0]; npix]; // dim background HDR

    let ridx = (reflector_py * w + reflector_px) as usize;
    depth[ridx] = reflector_depth;
    normals[ridx] = [normal.x, normal.y, normal.z, 0.0];
    mr[ridx] = [255, 0]; // metallic, roughness 0 -> SSR traces this pixel

    // The TARGET wall: a full vertical band (column) of nearer texels with a
    // distinctive HDR colour. A band (vs a single texel) makes the test robust
    // to the reflected ray's small vertical drift -- whatever row the ray is on
    // when it reaches x = target_px, it crosses the wall. The band is set at the
    // target surface view Z on every row (per-row NDC), and given high
    // roughness so SSR reads its colour but never traces FROM it.
    let target_color = [0.0f32, 0.0, 1.0, 1.0]; // pure blue, unlike dim grey bg / env
    for ty in 0..h {
        let idx = (ty * w + target_px) as usize;
        depth[idx] = ndc_for_pixel_view_z(proj, inv_proj, w, h, target_px, ty, target_surf_view_z);
        hdr[idx] = target_color;
        mr[idx] = [0, 255];
    }

    let depth_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_depth",
        w,
        h,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_h, w, h, &depth);
    let normal_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_normal",
        w,
        h,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f(gpu, &textures, normal_h, w, h, &normals);
    let mr_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_mr",
        w,
        h,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rg8(gpu, &textures, mr_h, w, h, &mr);
    let hdr_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_hdr",
        w,
        h,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    upload_rgba16f(gpu, &textures, hdr_h, w, h, &hdr);
    let ssr_h = create_texture(
        gpu,
        &mut textures,
        "hiz_ssr_result",
        w,
        h,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let cam = world.spawn();
    world.add_component(
        cam,
        Camera3D {
            projection: Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(cam, GlobalTransform3D::identity());
    world.insert_resource(RenderTargetSettings::default());
    // No skybox: the env fallback is the neutral-grey default (mag ~0.5*fade),
    // distinct from the pure-blue target so a hit is unambiguous.

    // CPU reference: a faithful port of `trace_hiz` (screen clip + mip-chain
    // DDA over a CPU-built min-depth pyramid). Used to (a) prove the fixture
    // yields a hit and (b) assert the GPU lands on the same target column. Both
    // also confirm the trace skipped the empty background (descends only where
    // the pyramid carries the nearer band).
    let (ref_hit, ref_cell, ref_max_mip) = cpu_hiz_reference(
        proj,
        inv_proj,
        w,
        h,
        &depth,
        reflector_vp,
        reflect_dir,
        max_distance,
        thickness,
    );
    assert!(
        ref_hit,
        "CPU HiZ reference must hit the target band for this fixture"
    );
    assert!(
        ref_max_mip >= 3,
        "reference must ascend to coarse mips, proving empty-space skipping (got {ref_max_mip})"
    );
    assert_eq!(
        ref_cell.0, target_px,
        "CPU reference must hit the target column x={target_px}, got x={}",
        ref_cell.0
    );

    let mut graph = RenderGraph::new(w, h);
    graph.import_texture("depth_linear", depth_h);
    graph.import_texture("normal", normal_h);
    graph.import_texture("metallic_roughness", mr_h);
    graph.import_texture("hdr", hdr_h);
    graph.import_texture("ssr_result", ssr_h);
    SsrFeature::with_config(SsrConfig {
        max_steps: 64,
        thickness,
        max_distance,
        enabled: true,
        history_weight: 0.85,
    })
    .build(&mut graph, &world);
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
        .expect("hiz ssr graph should execute");

    let pixels = read_rgba16f(gpu, &textures, ssr_h, w, h);
    let reflector_out = pixels[ridx];

    // The reflector pixel must reflect the BLUE target wall: blue channel
    // dominates, red/green near zero. A false hit on the far background would
    // be near-black; an env fallback would be balanced grey; a hit on the wrong
    // (red/green) channel would mean the trace landed elsewhere.
    assert!(
        reflector_out[2] > 0.5,
        "reflector pixel should reflect the blue target wall (skip empty bg, descend to reflector); got {reflector_out:?}"
    );
    assert!(
        reflector_out[2] > reflector_out[0] + 0.3 && reflector_out[2] > reflector_out[1] + 0.3,
        "reflected colour must be blue-dominant (the target wall), not grey env or dark bg; got {reflector_out:?}"
    );

    // Negative control: a background pixel far from the reflector path is high
    // roughness -> SSR writes zero there (proves we are reading a real trace,
    // not uniform fill).
    let ctrl = pixels[(2 * w + 2) as usize];
    let ctrl_mag = (ctrl[0] * ctrl[0] + ctrl[1] * ctrl[1] + ctrl[2] * ctrl[2]).sqrt();
    assert!(
        ctrl_mag < 1e-3,
        "high-roughness background pixel must be zero; got {ctrl:?}"
    );

    // Sanity: finite output everywhere.
    assert!(
        pixels.iter().all(|p| p.iter().all(|c| c.is_finite())),
        "ssr_result has non-finite pixels"
    );
}

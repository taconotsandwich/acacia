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

#[path = "hiz_ssr_traversal/traversal.rs"]
mod traversal;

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

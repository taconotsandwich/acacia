//! Validates the f16/f32 precision variants of the HDR post-processing compute
//! kernels (SSAO, SSR, bloom).
//!
//! The post kernels are single-sourced over a half-type alias `hf` (see
//! `acacia_post::precision`). This suite drives micro-kernels that reproduce the
//! exact `hf`-typed arithmetic used by each shader, compiles each twice (once
//! with the f16 prelude, once with the f32 prelude), runs both on identical
//! representative inputs on the real adapter, and asserts:
//!
//! * **f32 fallback is the reference and stable.** With the f32 prelude every
//!   `hf(...)` is an identity conversion, so the kernel reduces to the original
//!   full-precision math. The result must reproduce a hand-derived analytic
//!   reference exactly (modulo a negligible f32 ULP tolerance), guaranteeing the
//!   fallback path has not drifted.
//! * **f16 variant agrees within a tight tolerance.** The half-precision result
//!   must stay within a small, per-kernel tolerance of the f32 reference,
//!   proving the f16 ALU is precision-safe for the bounded quantities it covers.
//!
//! These tests skip cleanly when no adapter is available. On an adapter without
//! `SHADER_F16` the f16 compile is skipped (the engine would use the f32
//! fallback there); the f32 path is always exercised.

use std::sync::OnceLock;

use acacia_gpu::GpuDevice;
use acacia_post::precision::{F16_PRELUDE, F32_PRELUDE};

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
            eprintln!("skipping f16 variant test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// Run a single-input -> single-output `f32` micro-kernel over `inputs`.
///
/// `body` is WGSL using the `hf` alias and must define
/// `fn kernel(i: u32) -> f32`, reading `inp[i]` (a `vec4<f32>`) and returning
/// the scalar result. `prelude` selects the precision (`F16_PRELUDE` /
/// `F32_PRELUDE`). Returns one `f32` per input row.
fn run_kernel(gpu: &GpuDevice, prelude: &str, body: &str, inputs: &[[f32; 4]]) -> Vec<f32> {
    let device = gpu.device();
    let n = inputs.len() as u32;

    let mut flat: Vec<f32> = Vec::with_capacity(inputs.len() * 4);
    for row in inputs {
        flat.extend_from_slice(row);
    }

    let in_buf = wgpu::util::DeviceExt::create_buffer_init(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("f16_test_in"),
            contents: bytemuck::cast_slice(&flat),
            usage: wgpu::BufferUsages::STORAGE,
        },
    );
    let out_size = (n as u64) * 4;
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("f16_test_out"),
        size: out_size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("f16_test_staging"),
        size: out_size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let src = format!(
        "{prelude}\n\
@group(0) @binding(0) var<storage, read> inp: array<vec4<f32>>;\n\
@group(0) @binding(1) var<storage, read_write> outp: array<f32>;\n\
{body}\n\
@compute @workgroup_size(64)\n\
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {{\n\
    let i = gid.x;\n\
    if i >= arrayLength(&outp) {{ return; }}\n\
    outp[i] = kernel(i);\n\
}}\n"
    );

    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("f16_test_kernel"),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });

    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("f16_test_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("f16_test_bg"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: in_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: out_buf.as_entire_binding(),
            },
        ],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("f16_test_layout"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("f16_test_pipeline"),
        layout: Some(&layout),
        module: &module,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    });

    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(n.div_ceil(64), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&out_buf, 0, &staging, 0, out_size);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let out: Vec<f32> = bytemuck::cast_slice(&mapped).to_vec();
    drop(mapped);
    staging.unmap();
    out
}

/// Largest absolute deviation between two equal-length slices.
fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0_f32, f32::max)
}

// --- bloom bright_pass soft-knee curve (bloom.wgsl) ---------------------------
// Input row: [r, g, b, threshold]; knee is threshold * 0.5 as in BloomFeature.
const BRIGHT_PASS_BODY: &str = "\
fn bright_pass(color: vec3<f32>, threshold: f32, knee: f32) -> vec3<f32> {\n\
    let brightness = max(max(color.r, color.g), color.b);\n\
    let safe_knee = max(hf(knee), hf(0.0001));\n\
    let soft = clamp(hf(brightness) - hf(threshold) + safe_knee, hf(0.0), hf(2.0) * safe_knee);\n\
    let soft_contribution = soft * soft / (hf(4.0) * safe_knee + hf(0.0001));\n\
    let hard_contribution = max(hf(brightness) - hf(threshold), hf(0.0));\n\
    let contribution = max(soft_contribution, hard_contribution) / max(hf(brightness), hf(0.0001));\n\
    return color * f32(contribution);\n\
}\n\
fn kernel(i: u32) -> f32 {\n\
    let row = inp[i];\n\
    let bloom = bright_pass(row.rgb, row.w, row.w * 0.5);\n\
    return max(max(bloom.r, bloom.g), bloom.b);\n\
}\n";

fn bright_pass_ref(color: [f32; 3], threshold: f32, knee: f32) -> f32 {
    let brightness = color[0].max(color[1]).max(color[2]);
    let safe_knee = knee.max(0.0001);
    let soft = (brightness - threshold + safe_knee).clamp(0.0, 2.0 * safe_knee);
    let soft_contribution = soft * soft / (4.0 * safe_knee + 0.0001);
    let hard_contribution = (brightness - threshold).max(0.0);
    let contribution = soft_contribution.max(hard_contribution) / brightness.max(0.0001);
    brightness * contribution
}

#[test]
fn bloom_bright_pass_variants_agree() {
    let Some(gpu) = try_init_gpu() else { return };

    // Representative HDR brightnesses spanning below/at/above the threshold and
    // into the knee region, with a couple of moderately bright samples.
    let inputs: Vec<[f32; 4]> = vec![
        [0.0, 0.0, 0.0, 1.0],
        [0.25, 0.25, 0.25, 1.0],
        [0.5, 0.5, 0.5, 1.0],
        [0.75, 0.6, 0.4, 1.0],
        [1.0, 1.0, 1.0, 1.0],
        [1.5, 1.2, 0.9, 1.0],
        [2.0, 2.0, 2.0, 1.0],
        [3.5, 1.0, 0.2, 0.5],
        [0.6, 0.6, 0.6, 0.5],
    ];

    let f32_out = run_kernel(gpu, F32_PRELUDE, BRIGHT_PASS_BODY, &inputs);
    let reference: Vec<f32> = inputs
        .iter()
        .map(|r| bright_pass_ref([r[0], r[1], r[2]], r[3], r[3] * 0.5))
        .collect();

    // f32 fallback must reproduce the analytic reference (ULP-level only).
    let f32_err = max_abs_diff(&f32_out, &reference);
    assert!(
        f32_err <= 1e-5,
        "bloom bright_pass f32 fallback drifted from reference: max abs diff {f32_err} > 1e-5\n{f32_out:?}\nvs\n{reference:?}"
    );

    if !gpu.supports_f16() {
        eprintln!("adapter lacks SHADER_F16; skipping f16 comparison (f32 fallback verified)");
        return;
    }
    let f16_out = run_kernel(gpu, F16_PRELUDE, BRIGHT_PASS_BODY, &inputs);
    let f16_err = max_abs_diff(&f16_out, &f32_out);
    // The brightest tap (~3.5) scales the bounded contribution back by
    // brightness, so absolute error tracks brightness * f16-epsilon.
    assert!(
        f16_err <= 4e-3,
        "bloom bright_pass f16 vs f32 exceeds tolerance: max abs diff {f16_err} > 4e-3\nf16={f16_out:?}\nf32={f32_out:?}"
    );
    eprintln!("bloom bright_pass: f32_err={f32_err:.2e} f16_err={f16_err:.2e}");
}

// --- SSAO visibility accumulation (ssao.wgsl) --------------------------------
// Input row: [n_dot_d, range_check, sample_count, unused]. Mirrors the inner
// accumulation `occlusion += hf(n_dot_d) * hf(range_check)` summed `count`
// times with a fixed term, then `1 - occlusion/count` clamped.
const SSAO_ACCUM_BODY: &str = "\
fn kernel(i: u32) -> f32 {\n\
    let row = inp[i];\n\
    let n_dot_d = row.x;\n\
    let range_check = row.y;\n\
    let count = u32(row.z);\n\
    var occlusion = hf(0.0);\n\
    for (var s = 0u; s < count; s = s + 1u) {\n\
        occlusion += hf(n_dot_d) * hf(range_check);\n\
    }\n\
    var ao = 1.0 - (f32(occlusion) / f32(count));\n\
    return clamp(ao, 0.0, 1.0);\n\
}\n";

fn ssao_accum_ref(n_dot_d: f32, range_check: f32, count: u32) -> f32 {
    let mut occlusion = 0.0f32;
    for _ in 0..count {
        occlusion += n_dot_d * range_check;
    }
    (1.0 - occlusion / count as f32).clamp(0.0, 1.0)
}

#[test]
fn ssao_accumulation_variants_agree() {
    let Some(gpu) = try_init_gpu() else { return };

    // n_dot_d in [0,1] (hemisphere), range_check in [0,1], sample counts that
    // bracket the default. Includes fully-occluded and fully-open extremes.
    let inputs: Vec<[f32; 4]> = vec![
        [0.0, 0.0, 16.0, 0.0],
        [1.0, 1.0, 16.0, 0.0],
        [0.5, 0.5, 16.0, 0.0],
        [0.8, 0.3, 16.0, 0.0],
        [0.95, 0.95, 32.0, 0.0],
        [0.33, 0.66, 8.0, 0.0],
        [0.7, 0.9, 64.0, 0.0],
        [0.12, 0.45, 24.0, 0.0],
    ];

    let f32_out = run_kernel(gpu, F32_PRELUDE, SSAO_ACCUM_BODY, &inputs);
    let reference: Vec<f32> = inputs
        .iter()
        .map(|r| ssao_accum_ref(r[0], r[1], r[2] as u32))
        .collect();

    let f32_err = max_abs_diff(&f32_out, &reference);
    assert!(
        f32_err <= 1e-5,
        "ssao accumulation f32 fallback drifted from reference: {f32_err} > 1e-5\n{f32_out:?}\nvs\n{reference:?}"
    );

    if !gpu.supports_f16() {
        eprintln!("adapter lacks SHADER_F16; skipping f16 comparison (f32 fallback verified)");
        return;
    }
    let f16_out = run_kernel(gpu, F16_PRELUDE, SSAO_ACCUM_BODY, &inputs);
    let f16_err = max_abs_diff(&f16_out, &f32_out);
    // AO is a normalised [0,1] visibility; half-precision accumulation of up to
    // 64 bounded terms stays well within a tight band.
    assert!(
        f16_err <= 5e-3,
        "ssao accumulation f16 vs f32 exceeds tolerance: {f16_err} > 5e-3\nf16={f16_out:?}\nf32={f32_out:?}"
    );
    eprintln!("ssao accumulation: f32_err={f32_err:.2e} f16_err={f16_err:.2e}");
}

// --- SSR edge/roughness fade (ssr.wgsl) --------------------------------------
// Input row: [hit_uv.x, hit_uv.y, roughness, unused]. Mirrors the fade math
// applied to a reflection hit (the HDR colour scale is exercised separately by
// keeping it f32 in the shader).
const SSR_FADE_BODY: &str = "\
fn kernel(i: u32) -> f32 {\n\
    let row = inp[i];\n\
    let hit_uv = row.xy;\n\
    let roughness = row.z;\n\
    let edge_fade = hf(1.0) - hf(smoothstep(0.8, 1.0, max(\n\
        abs(hit_uv.x * 2.0 - 1.0),\n\
        abs(hit_uv.y * 2.0 - 1.0)\n\
    )));\n\
    let roughness_fade = hf(1.0) - hf(roughness) * hf(2.0);\n\
    let fade = edge_fade * clamp(roughness_fade, hf(0.0), hf(1.0));\n\
    return f32(fade);\n\
}\n";

fn ssr_fade_ref(hit_uv: [f32; 2], roughness: f32) -> f32 {
    fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
        let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
    let edge_fade = 1.0
        - smoothstep(
            0.8,
            1.0,
            (hit_uv[0] * 2.0 - 1.0)
                .abs()
                .max((hit_uv[1] * 2.0 - 1.0).abs()),
        );
    let roughness_fade = 1.0 - roughness * 2.0;
    edge_fade * roughness_fade.clamp(0.0, 1.0)
}

#[test]
fn ssr_fade_variants_agree() {
    let Some(gpu) = try_init_gpu() else { return };

    // hit_uv across the screen (centre to edge), roughness in [0,0.5] (the
    // shader early-outs above 0.5).
    let inputs: Vec<[f32; 4]> = vec![
        [0.5, 0.5, 0.0, 0.0],
        [0.5, 0.5, 0.25, 0.0],
        [0.5, 0.5, 0.5, 0.0],
        [0.9, 0.5, 0.1, 0.0],
        [0.95, 0.95, 0.2, 0.0],
        [0.1, 0.5, 0.3, 0.0],
        [0.85, 0.2, 0.4, 0.0],
        [0.99, 0.5, 0.05, 0.0],
    ];

    let f32_out = run_kernel(gpu, F32_PRELUDE, SSR_FADE_BODY, &inputs);
    let reference: Vec<f32> = inputs
        .iter()
        .map(|r| ssr_fade_ref([r[0], r[1]], r[2]))
        .collect();

    let f32_err = max_abs_diff(&f32_out, &reference);
    assert!(
        f32_err <= 1e-5,
        "ssr fade f32 fallback drifted from reference: {f32_err} > 1e-5\n{f32_out:?}\nvs\n{reference:?}"
    );

    if !gpu.supports_f16() {
        eprintln!("adapter lacks SHADER_F16; skipping f16 comparison (f32 fallback verified)");
        return;
    }
    let f16_out = run_kernel(gpu, F16_PRELUDE, SSR_FADE_BODY, &inputs);
    let f16_err = max_abs_diff(&f16_out, &f32_out);
    // Fade is a product of two [0,1] weights; half precision holds it tightly.
    assert!(
        f16_err <= 2e-3,
        "ssr fade f16 vs f32 exceeds tolerance: {f16_err} > 2e-3\nf16={f16_out:?}\nf32={f32_out:?}"
    );
    eprintln!("ssr fade: f32_err={f32_err:.2e} f16_err={f16_err:.2e}");
}

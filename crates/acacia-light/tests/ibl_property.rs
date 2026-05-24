//! Property tests for the IBL infrastructure.
//!
//! Skip gracefully when no GPU adapter is available so headless CI is
//! still green. The BRDF LUT properties are general split-sum identities
//! that any correct implementation must satisfy; they catch sign flips,
//! formula transcription bugs, and accidental wraparound in the Hammersley
//! generator.

use std::sync::OnceLock;

use acacia_gpu::GpuDevice;
use acacia_light::{IblBrdfLut, IblPrefilteredEnv, BRDF_LUT_SIZE, PREFILTER_MIP_COUNT};

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => Some(device),
        Err(_) => {
            eprintln!("skipping IBL property test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// Read the BRDF LUT back into a `(scale, bias)` grid indexed
/// `[y * SIZE + x]`. We pad the readback buffer to the wgpu copy
/// alignment requirement and strip the padding on the CPU side.
fn read_brdf_lut(gpu: &GpuDevice, lut: &IblBrdfLut) -> Vec<(f32, f32)> {
    let size = BRDF_LUT_SIZE;
    // Rgba16Float = 8 bytes per texel.
    let unpadded_bytes_per_row = size * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * size) as u64;

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ibl_brdf_lut_readback"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &lut.texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(size),
            },
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device().poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((size * size) as usize);
    for y in 0..size as usize {
        let row = y * padded_bytes_per_row as usize;
        for x in 0..size as usize {
            let off = row + x * 8;
            let r_bits = u16::from_le_bytes([mapped[off], mapped[off + 1]]);
            let g_bits = u16::from_le_bytes([mapped[off + 2], mapped[off + 3]]);
            let r = half::f16::from_bits(r_bits).to_f32();
            let g = half::f16::from_bits(g_bits).to_f32();
            out.push((r, g));
        }
    }
    out
}

/// Property: every (scale, bias) cell is in [0, 1] -- split-sum factors
/// are always non-negative and bounded above by 1 by construction
/// (`fc = pow(1-V.H, 5)` is in [0, 1], the visibility term is too).
#[test]
fn brdf_lut_values_are_in_unit_range() {
    let Some(gpu) = try_init_gpu() else { return };
    let lut = IblBrdfLut::new(gpu);
    let data = read_brdf_lut(gpu, &lut);

    for (i, (scale, bias)) in data.iter().enumerate() {
        // A small epsilon above 1.0 accommodates fp16 quantisation
        // (worst-case ULP at 1.0 in fp16 is ~9.77e-4).
        assert!(
            *scale >= 0.0 && *scale <= 1.0 + 1e-3,
            "scale out of range at idx {i}: {scale}"
        );
        assert!(
            *bias >= 0.0 && *bias <= 1.0 + 1e-3,
            "bias out of range at idx {i}: {bias}"
        );
    }
}

/// Property: at high `NdotV` (head-on view) and low roughness (mirror),
/// `scale` should approach 1.0 -- this is the classic top-right corner
/// of the BRDF LUT in the Karis paper. Any non-trivial deviation means
/// the importance sampler isn't converging on the V == H == N delta,
/// or the geometry term is mis-signed.
#[test]
fn brdf_lut_head_on_mirror_corner_has_unit_scale() {
    let Some(gpu) = try_init_gpu() else { return };
    let lut = IblBrdfLut::new(gpu);
    let data = read_brdf_lut(gpu, &lut);

    // Bottom-right corner: high NdotV (x near size-1), low roughness
    // (y=0). The texel center for x=size-1 is at NdotV ~= (255.5/256)
    // = 0.998, and roughness ~= 0.002.
    let size = BRDF_LUT_SIZE as usize;
    let (scale, bias) = data[0 * size + (size - 1)];
    assert!(
        scale > 0.9,
        "expected scale near 1 at head-on mirror corner, got {scale}"
    );
    assert!(
        bias < 0.1,
        "expected bias near 0 at head-on mirror corner, got {bias}"
    );
}

/// Property: at fixed `NdotV` in the well-sampled range, `scale`
/// monotonically decreases with roughness (sharper mirrors transmit
/// more of the F0 contribution; rougher surfaces split more into
/// the Fresnel-leakage `bias` term). We compare the first and last
/// rows so Monte Carlo noise between adjacent rows can't break the
/// assertion.
#[test]
fn brdf_lut_scale_decreases_with_roughness() {
    let Some(gpu) = try_init_gpu() else { return };
    let lut = IblBrdfLut::new(gpu);
    let data = read_brdf_lut(gpu, &lut);
    let size = BRDF_LUT_SIZE as usize;

    // Sample a representative middle column (mid-NdotV) so neither
    // grazing nor head-on dominates.
    let x = size / 2;
    let scale_low_r = data[0 * size + x].0; // roughness ~= 0
    let scale_high_r = data[(size - 1) * size + x].0; // roughness ~= 1
    assert!(
        scale_low_r > scale_high_r,
        "expected scale to decrease with roughness at x={x}: low_r={scale_low_r} high_r={scale_high_r}"
    );
}

/// Property: at fixed `NdotV`, `scale + bias` is bounded above by ~1
/// (the integral is over Fresnel-weighted GGX visibility which sums
/// to at most 1 for the no-loss case). Crucial for energy conservation
/// of the final IBL specular term `prefilter * (F0 * scale + bias)`.
#[test]
fn brdf_lut_scale_plus_bias_below_unit() {
    let Some(gpu) = try_init_gpu() else { return };
    let lut = IblBrdfLut::new(gpu);
    let data = read_brdf_lut(gpu, &lut);

    for (i, (scale, bias)) in data.iter().enumerate() {
        let sum = scale + bias;
        // Slightly more tolerance than the strict [0, 1] check because
        // Monte Carlo noise can push the sum above 1 by a few percent
        // at certain (NdotV, roughness) cells. The visible artefact
        // threshold in real-time rendering is closer to 1.2; 1.05 is
        // a tight bound that still allows the integrator to be noisy.
        assert!(
            sum < 1.05,
            "scale + bias out of bounds at idx {i}: scale={scale}, bias={bias}, sum={sum}"
        );
    }
}

/// Property: the prefiltered env cube generator produces a non-empty
/// texture chain of the expected mip count when built from a real
/// source cube. This is a structural assertion -- visual correctness
/// is exercised end-to-end by the SSR snapshot and the IBL deferred
/// lighting paths.
#[test]
fn prefilter_chain_has_full_mip_count() {
    let Some(gpu) = try_init_gpu() else { return };
    let source = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("ibl_property_source"),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let zero = [0u8; 32]; // 4x1 row at 8 bytes/texel
    for face in 0..6 {
        for row in 0..4 {
            gpu.queue().write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &source,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: row,
                        z: face,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &zero,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(32),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 4,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    let source_view = source.create_view(&wgpu::TextureViewDescriptor {
        label: Some("ibl_property_source_view"),
        dimension: Some(wgpu::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });
    let prefilter = IblPrefilteredEnv::build_from(gpu, &source_view);
    assert_eq!(prefilter.texture.mip_level_count(), PREFILTER_MIP_COUNT);
    assert_eq!(prefilter.texture.depth_or_array_layers(), 6);
}

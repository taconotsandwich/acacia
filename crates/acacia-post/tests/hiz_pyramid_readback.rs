//! GPU readback proof for the HiZ pyramid builder.
//!
//! Builds a min-depth pyramid from a known `depth_linear` texture using the
//! production shader (`shaders/post/hiz_build.wgsl`), reads the flat storage
//! buffer back, and asserts the layout/values:
//!   - mip 0 equals the input depth, row-major.
//!   - each subsequent mip equals the 2x2 min-downsample of its parent, with
//!     source coordinates clamped to the parent extent (odd-sized parents).
//!
//! The buffer layout (per-mip offset/dims) mirrors `sample_hiz()` in
//! `shaders/cull/gpu_cull.wgsl`, the consumer this build must conform to.
//!
//! Gated behind `try_init_gpu`: when no adapter is available the test skips
//! with a log line rather than failing.

use std::sync::OnceLock;

const HIZ_BUILD_WGSL: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/hiz_build.wgsl"));

fn mip_dims(width: u32, height: u32, level: u32) -> (u32, u32) {
    ((width >> level).max(1), (height >> level).max(1))
}

fn mip_offset_elements(width: u32, height: u32, level: u32) -> u32 {
    let mut offset = 0u32;
    for i in 0..level {
        let (w, h) = mip_dims(width, height, i);
        offset += w * h;
    }
    offset
}

fn mip_level_count(width: u32, height: u32) -> u32 {
    let max_dim = width.max(height);
    (max_dim as f32).log2().floor() as u32 + 1
}

fn pyramid_elements(width: u32, height: u32, levels: u32) -> u32 {
    (0..levels)
        .map(|l| {
            let (w, h) = mip_dims(width, height, l);
            w * h
        })
        .sum()
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HiZParamsGpu {
    src_offset: u32,
    dst_offset: u32,
    src_dims: [u32; 2],
    dst_dims: [u32; 2],
    _pad: [u32; 2],
}

// SAFETY: `#[repr(C)]` plain-old-data composed of u32/arrays-of-u32.
unsafe impl bytemuck::Zeroable for HiZParamsGpu {}
unsafe impl bytemuck::Pod for HiZParamsGpu {}

fn try_init_gpu() -> Option<&'static acacia_gpu::GpuDevice> {
    static GPU: OnceLock<Option<acacia_gpu::GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match acacia_gpu::GpuDevice::new(None) {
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
            // SAFETY: atexit and _exit are standard C library functions.
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping HiZ readback test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// CPU reference: build the expected flat pyramid from `depth` (row-major,
/// width x height). Mirrors the shader's clamped 2x2 min reduction.
fn cpu_reference_pyramid(depth: &[f32], width: u32, height: u32, levels: u32) -> Vec<f32> {
    let total = pyramid_elements(width, height, levels) as usize;
    let mut pyramid = vec![0.0f32; total];

    // Mip 0 is a verbatim copy of the input.
    let base = mip_offset_elements(width, height, 0) as usize;
    pyramid[base..base + depth.len()].copy_from_slice(depth);

    for level in 1..levels {
        let (dst_w, dst_h) = mip_dims(width, height, level);
        let (src_w, src_h) = mip_dims(width, height, level - 1);
        let src_off = mip_offset_elements(width, height, level - 1) as usize;
        let dst_off = mip_offset_elements(width, height, level) as usize;
        for y in 0..dst_h {
            for x in 0..dst_w {
                let x0 = (x * 2).min(src_w - 1);
                let y0 = (y * 2).min(src_h - 1);
                let x1 = (x * 2 + 1).min(src_w - 1);
                let y1 = (y * 2 + 1).min(src_h - 1);
                let s = |sx: u32, sy: u32| pyramid[src_off + (sy * src_w + sx) as usize];
                let m = s(x0, y0).min(s(x1, y0)).min(s(x0, y1)).min(s(x1, y1));
                pyramid[dst_off + (y * dst_w + x) as usize] = m;
            }
        }
    }
    pyramid
}

fn build_pyramid_gpu(
    gpu: &acacia_gpu::GpuDevice,
    depth: &[f32],
    width: u32,
    height: u32,
    levels: u32,
) -> Vec<f32> {
    let device = gpu.device();
    let queue = gpu.queue();

    // Upload the known depth pattern into an R32Float texture (matches the
    // depth_linear format produced by DepthCopyFeature).
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("hiz_test_depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &depth_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(depth),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let total_elems = pyramid_elements(width, height, levels);
    let pyramid_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_test_pyramid"),
        size: (total_elems as u64) * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });

    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hiz_test_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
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
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("hiz_test_pl"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("hiz_test_shader"),
        source: wgpu::ShaderSource::Wgsl(HIZ_BUILD_WGSL.into()),
    });
    let make_pipeline = |entry: &str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("hiz_test_pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    let mip0_pipeline = make_pipeline("cs_mip0");
    let down_pipeline = make_pipeline("cs_down");

    // One bind group + params uniform per mip.
    let mut bind_groups = Vec::with_capacity(levels as usize);
    for level in 0..levels {
        let (dst_w, dst_h) = mip_dims(width, height, level);
        let (src_w, src_h) = if level == 0 {
            (dst_w, dst_h)
        } else {
            mip_dims(width, height, level - 1)
        };
        let params = HiZParamsGpu {
            src_offset: if level == 0 {
                0
            } else {
                mip_offset_elements(width, height, level - 1)
            },
            dst_offset: mip_offset_elements(width, height, level),
            src_dims: [src_w, src_h],
            dst_dims: [dst_w, dst_h],
            _pad: [0; 2],
        };
        let params_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hiz_test_params"),
            size: std::mem::size_of::<HiZParamsGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&params_buf, 0, bytemuck::bytes_of(&params));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hiz_test_bg"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pyramid_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&depth_view),
                },
            ],
        });
        bind_groups.push((bind_group, dst_w.div_ceil(8), dst_h.div_ceil(8)));
    }

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("hiz_test_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("hiz_test_pass"),
            timestamp_writes: None,
        });
        for (level, (bind_group, wg_x, wg_y)) in bind_groups.iter().enumerate() {
            if level == 0 {
                pass.set_pipeline(&mip0_pipeline);
            } else if level == 1 {
                pass.set_pipeline(&down_pipeline);
            }
            pass.set_bind_group(0, bind_group, &[]);
            pass.dispatch_workgroups(*wg_x, *wg_y, 1);
        }
    }

    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_test_staging"),
        size: (total_elems as u64) * 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_buffer_to_buffer(&pyramid_buf, 0, &staging, 0, (total_elems as u64) * 4);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv()
        .expect("readback channel closed")
        .expect("map_async failed");

    let mapped = slice.get_mapped_range();
    bytemuck::cast_slice::<u8, f32>(&mapped).to_vec()
}

fn assert_pyramid_matches(depth: &[f32], width: u32, height: u32) {
    let Some(gpu) = try_init_gpu() else { return };
    let levels = mip_level_count(width, height);
    let expected = cpu_reference_pyramid(depth, width, height, levels);
    let actual = build_pyramid_gpu(gpu, depth, width, height, levels);

    assert_eq!(
        actual.len(),
        expected.len(),
        "pyramid element count mismatch for {width}x{height}"
    );

    // Mip 0 must equal the input verbatim.
    let mip0_len = (width * height) as usize;
    for i in 0..mip0_len {
        assert_eq!(
            actual[i], depth[i],
            "mip 0 element {i} differs: gpu={} input={}",
            actual[i], depth[i]
        );
    }

    // Every level must match the CPU 2x2-min reference.
    for level in 0..levels {
        let off = mip_offset_elements(width, height, level) as usize;
        let (w, h) = mip_dims(width, height, level);
        for idx in 0..(w * h) as usize {
            let e = expected[off + idx];
            let a = actual[off + idx];
            assert!(
                (a - e).abs() <= 1e-6,
                "mip {level} idx {idx} (offset {off}) mismatch: gpu={a} expected={e}"
            );
        }
    }
}

#[test]
fn hiz_pyramid_4x4_min_downsample() {
    // A 4x4 ramp so each 2x2 block has a distinct minimum.
    let width = 4u32;
    let height = 4u32;
    let depth: Vec<f32> = (0..16).map(|i| i as f32 / 16.0).collect();
    assert_pyramid_matches(&depth, width, height);
}

#[test]
fn hiz_pyramid_known_min_values() {
    // Hand-checkable: mip 1 cell (0,0) = min(corners of top-left 2x2).
    let Some(gpu) = try_init_gpu() else { return };
    let width = 4u32;
    let height = 4u32;
    // Row-major 4x4. Top-left 2x2 block = {0.9, 0.2, 0.5, 0.7} -> min 0.2.
    let depth = vec![
        0.9, 0.2, 0.8, 0.1, // row 0
        0.5, 0.7, 0.3, 0.6, // row 1
        0.4, 0.95, 0.15, 0.25, // row 2
        0.55, 0.65, 0.35, 0.05, // row 3
    ];
    let levels = mip_level_count(width, height);
    let actual = build_pyramid_gpu(gpu, &depth, width, height, levels);

    // mip 1 is 2x2 at offset 16.
    let mip1_off = mip_offset_elements(width, height, 1) as usize;
    assert_eq!(mip1_off, 16);
    let mip1_00 = actual[mip1_off]; // min(0.9,0.2,0.5,0.7)
    let mip1_10 = actual[mip1_off + 1]; // min(0.8,0.1,0.3,0.6)
    let mip1_01 = actual[mip1_off + 2]; // min(0.4,0.95,0.55,0.65)
    let mip1_11 = actual[mip1_off + 3]; // min(0.15,0.25,0.35,0.05)
    assert!((mip1_00 - 0.2).abs() <= 1e-6, "mip1[0,0]={mip1_00}");
    assert!((mip1_10 - 0.1).abs() <= 1e-6, "mip1[1,0]={mip1_10}");
    assert!((mip1_01 - 0.4).abs() <= 1e-6, "mip1[0,1]={mip1_01}");
    assert!((mip1_11 - 0.05).abs() <= 1e-6, "mip1[1,1]={mip1_11}");

    // mip 2 is 1x1 at offset 20 = min of the whole image = 0.05.
    let mip2_off = mip_offset_elements(width, height, 2) as usize;
    assert_eq!(mip2_off, 20);
    assert!(
        (actual[mip2_off] - 0.05).abs() <= 1e-6,
        "mip2={}",
        actual[mip2_off]
    );
}

#[test]
fn hiz_pyramid_odd_dimensions_clamped() {
    // 5x3 exercises the odd-extent clamp in cs_down (last column/row of an
    // odd mip is sampled twice rather than out of bounds).
    let width = 5u32;
    let height = 3u32;
    let depth: Vec<f32> = (0..15).map(|i| (15 - i) as f32 / 15.0).collect();
    assert_pyramid_matches(&depth, width, height);
}

#[test]
fn hiz_pyramid_larger_non_power_of_two() {
    // 13x7 produces several mips with repeated odd reductions.
    let width = 13u32;
    let height = 7u32;
    let depth: Vec<f32> = (0..(width * height))
        .map(|i| ((i * 37) % 101) as f32 / 101.0)
        .collect();
    assert_pyramid_matches(&depth, width, height);
}

//! GPU execution parity tests for `acacia-post` features (`BloomFeature` and
//! `ColorGradingFeature`) migrated onto `acacia-render`'s shared filter passes.

use std::sync::Arc;

use acacia_app::App;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, BufferDescriptor, ColorTargetState, CommandEncoderDescriptor, FragmentState,
    Origin3d, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline as GpuPipeline,
    RenderPipelineDescriptor, ShaderModuleDescriptor, TexelCopyBufferInfo, TexelCopyBufferLayout, TexelCopyTextureInfo,
    TextureAspect, TextureSampleType, TextureViewDimension, VertexState,
};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, ColorWrites, Extent3d,
    GpuDevice, MultisampleState, PipelineCache, PrimitiveState, SamplerCache, ShaderStages, TextureDescriptor,
    TextureDimension, TextureFormat, TextureHandle, TexturePool, TextureStore, TextureUsages,
};
use acacia_post::{BloomConfig, BloomFeature, ColorGradingConfig, ColorGradingFeature, ColorGradingMode};
use acacia_render::feature::RenderFeature;
use acacia_render::shader_registry::VARIANT_SETS as RENDER_SHADERS;
use acacia_render::{RenderCorePlugin, RenderGraph, RenderTargetSettings, SCENE_COLOR_GRAPH_TEXTURE};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;
use acacia_shader_test_support::shader_backend;

const COPY_HDR: ShaderVariantSet = ShaderVariantSet {
    name: "post_filters_copy_hdr",
    root_path: "tests/post_filters_copy_hdr.wgsl",
    root_source: "
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(src_tex, vec2<i32>(pos.xy), 0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from((bits >> 15) & 1) << 31;
    let exp = u32::from((bits >> 10) & 0x1f);
    let mant = u32::from(bits & 0x3ff);
    let f32_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant;
            let mut e = 127_u32 - 14;
            while (m & 0x400) == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | (e << 23) | ((m & 0x3ff) << 13)
        }
    } else if exp == 31 {
        sign | (0xff << 23) | (mant << 13)
    } else {
        sign | ((exp + 112) << 23) | (mant << 13)
    };
    f32::from_bits(f32_bits)
}

fn f32_to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32 - 127;
    let mant = bits & 0x7f_ffff;
    if exp < -14 {
        sign
    } else if exp > 15 {
        sign | 0x7c00
    } else {
        sign | (((exp + 15) as u16) << 10) | ((mant >> 13) as u16)
    }
}

fn hdr_app(gpu: &GpuDevice) -> (App, Arc<BindGroupLayout>, Arc<GpuPipeline>) {
    let test_sets: &[ShaderVariantSet] = &[COPY_HDR];
    let shaders = Arc::new(
        build_shader_library(
            &[
                ("acacia-render", RENDER_SHADERS),
                ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
                ("post-filters-test", test_sets),
            ],
            &[shader_backend(gpu)],
        )
        .expect("build post filter shader library"),
    );
    let key = VariantKey::new("post_filters_copy_hdr", Default::default());
    let package = shaders.package(&key).expect("copy shader package");
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("post_filters_copy_hdr"),
            package,
        })
        .unwrap();
    let layout = Arc::new(
        gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("post_filters_copy_bgl"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        })
        .unwrap(),
    );
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("post_filters_copy_pl"),
            bind_group_layouts: &[Some(layout.as_ref())],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = Arc::new(
        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("post_filters_copy_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
        .unwrap(),
    );
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_resource(RenderTargetSettings::default());
    app.add_plugin(RenderCorePlugin);
    app.update();
    (app, layout, pipeline)
}

fn create_hdr_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
    label: &'static str,
    pixels: Option<&[[f32; 4]]>,
) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST
                | TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    if let Some(pixels) = pixels {
        let mut bytes = Vec::with_capacity(pixels.len() * 8);
        for px in pixels {
            for ch in px {
                bytes.extend_from_slice(&f32_to_f16(*ch).to_le_bytes());
            }
        }
        let tex = textures.texture(handle).unwrap().clone();
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            &bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    }
    handle
}

fn read_hdr_f32(gpu: &GpuDevice, texture: &acacia_gpu::api::Texture, width: u32, height: u32) -> Vec<[f32; 4]> {
    let row_bytes = width * 8;
    let padded = row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("post_filter_hdr_readback"),
            size: u64::from(padded) * u64::from(height),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("post_filter_hdr_readback"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut pixels = Vec::with_capacity((width * height) as usize);
    pollster::block_on(
        gpu.map_buffer(&buffer, 0..buffer.size(), Some(submission), |bytes: &[u8]| {
            for row in bytes.chunks_exact(padded as usize) {
                for pixel in row[..row_bytes as usize].as_chunks::<8>().0 {
                    pixels.push(std::array::from_fn(|ch| {
                        f16_to_f32(u16::from_le_bytes([pixel[ch * 2], pixel[ch * 2 + 1]]))
                    }));
                }
            }
        }),
    )
    .unwrap();
    pixels
}

fn run_hdr_readback(
    app: &App,
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    mut graph: RenderGraph,
    (read_slot, extra_reads): (&'static str, &[&'static str]),
    (copy_layout, copy_pipeline): (&Arc<BindGroupLayout>, &Arc<GpuPipeline>),
    out_size: (u32, u32),
) -> Vec<[f32; 4]> {
    let out_handle = create_hdr_texture(gpu, textures, out_size.0, out_size.1, "post_filter_out", None);
    let layout = Arc::clone(copy_layout);
    let pipeline = Arc::clone(copy_pipeline);
    graph.import_texture("post_filter_out", out_handle);
    let deps: Vec<&'static str> = extra_reads.to_vec();
    graph.add_pass("post_filter_readback", move |b| {
        b.read(read_slot);
        for dep in deps {
            b.read(dep);
        }
        b.write_to("post_filter_out");
        b.set_execute(move |ctx, res| {
            let id = *res.resource_names.get(read_slot).expect("readback slot missing");
            let handle = res.allocations.texture_handle(id).expect("readback handle missing");
            let view = res.textures.view(handle).expect("readback view failed");
            let bg = res
                .gpu
                .create_bind_group(&BindGroupDescriptor {
                    label: Some("post_filter_copy_bg"),
                    layout: &layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(view),
                    }],
                })
                .unwrap();
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
        });
    });
    graph.set_output("post_filter_out");

    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &app.world,
        )
        .expect("execute hdr filter graph");

    let tex = textures.texture(out_handle).unwrap();
    read_hdr_f32(gpu, tex, out_size.0, out_size.1)
}

fn reference_color_grade(color: [f32; 4], cfg: ColorGradingConfig) -> [f32; 4] {
    let exposure = 2.0_f32.powf(cfg.post_exposure.clamp(-10.0, 10.0));
    let balance = [
        (1.0 + cfg.temperature.clamp(-1.0, 1.0) * 0.12).max(0.0),
        (1.0 + cfg.tint.clamp(-1.0, 1.0) * 0.08).max(0.0),
        (1.0 - cfg.temperature.clamp(-1.0, 1.0) * 0.12).max(0.0),
    ];
    let contrast = cfg.contrast.clamp(0.0, 4.0);
    let saturation = cfg.saturation.clamp(0.0, 4.0);
    let mut graded = [0.0_f32; 3];
    for c in 0..3 {
        let val = color[c].max(0.0) * exposure * balance[c];
        graded[c] = ((val - 0.18) * contrast + 0.18).max(0.0);
    }
    let lum = graded[0] * 0.2126 + graded[1] * 0.7152 + graded[2] * 0.0722;
    for c in &mut graded {
        *c = (lum + (*c - lum) * saturation).max(0.0);
    }
    [graded[0], graded[1], graded[2], color[3]]
}

#[test]
fn color_grading_matches_hdr_reference() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (app, copy_layout, copy_pipeline) = hdr_app(&gpu);
    let mut textures = TextureStore::new();
    let cfg = ColorGradingConfig {
        mode: ColorGradingMode::Simple,
        post_exposure: 1.0,
        contrast: 1.5,
        saturation: 0.625,
        temperature: 0.5,
        tint: -0.25,
    };
    let samples = [
        [2.5, 1.0, 0.25, 0.75],
        [0.125, 1.5, 4.0, 1.0],
        [0.25, 0.25, 0.25, 0.5],
        [-0.25, 0.5, 1.0, 0.25],
    ];
    let (w, h) = (16_u32, 16_u32);
    let mut seed = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let idx = ((y / 8) * 2 + (x / 8)) as usize;
            seed.push(samples[idx]);
        }
    }
    let hdr_in = create_hdr_texture(&gpu, &mut textures, w, h, "grade_hdr_in", Some(&seed));
    let mut graph = RenderGraph::new(w, h);
    graph.import_texture(SCENE_COLOR_GRAPH_TEXTURE, hdr_in);
    let feature = ColorGradingFeature::with_config(cfg);
    feature
        .warm(&app.world, Default::default())
        .expect("warm color grading");
    feature.build(&mut graph, &app.world);

    let out = run_hdr_readback(
        &app,
        &gpu,
        &mut textures,
        graph,
        ("color_graded_hdr", &[]),
        (&copy_layout, &copy_pipeline),
        (w, h),
    );
    for (i, (got, src)) in out.iter().zip(seed.iter()).enumerate() {
        let expected = reference_color_grade(*src, cfg);
        for ch in 0..4 {
            let diff = (got[ch] - expected[ch]).abs();
            assert!(
                diff <= 0.02,
                "pixel {i} channel {ch}: got {}, expected {} (diff {diff})",
                got[ch],
                expected[ch]
            );
        }
    }
}

#[test]
fn bloom_separable_blur_spreads_energy_and_combines_within_tolerance() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (app, copy_layout, copy_pipeline) = hdr_app(&gpu);
    let mut textures = TextureStore::new();
    let (w, h) = (64_u32, 64_u32);
    let base = [0.125_f32, 0.125, 0.125, 1.0];
    let bright = [8.0_f32, 4.0, 2.0, 1.0];
    let mut seed = vec![base; (w * h) as usize];
    for y in 30..34 {
        for x in 30..34 {
            seed[(y * w + x) as usize] = bright;
        }
    }
    let hdr_in = create_hdr_texture(&gpu, &mut textures, w, h, "bloom_hdr_in", Some(&seed));

    let mut run_bloom = |cfg: BloomConfig, read_slot: &'static str, out_size: (u32, u32)| {
        let mut graph = RenderGraph::new(w, h);
        graph.import_texture(SCENE_COLOR_GRAPH_TEXTURE, hdr_in);
        let feature = BloomFeature::with_config(cfg);
        feature.warm(&app.world, Default::default()).expect("warm bloom");
        feature.build(&mut graph, &app.world);
        let extra: &[&'static str] = if read_slot == "bloom_result" {
            &["bloomed_hdr"]
        } else {
            &[]
        };
        run_hdr_readback(
            &app,
            &gpu,
            &mut textures,
            graph,
            (read_slot, extra),
            (&copy_layout, &copy_pipeline),
            out_size,
        )
    };

    let cfg_mid = BloomConfig {
        enabled: true,
        threshold: 1.0,
        intensity: 0.75,
        scatter: 0.75,
        max_iterations: 4,
    };
    let half_mid = run_bloom(cfg_mid, "bloom_result", (w / 2, h / 2));
    let px = |buf: &[[f32; 4]], x: u32, y: u32| buf[(y * (w / 2) + x) as usize];
    let peak = px(&half_mid, 15, 15);
    let mid = px(&half_mid, 18, 15);
    let corner = px(&half_mid, 0, 0);
    assert!(
        peak[0] > mid[0] && mid[0] > corner[0] && corner[0] < 0.01,
        "bloom radial falloff broken: peak={} mid={} corner={}",
        peak[0],
        mid[0],
        corner[0]
    );
    assert!(
        peak[0] > peak[1] && peak[1] > peak[2],
        "bloom channel ratio lost: peak={peak:?}"
    );

    // Compare total luminance of `bloom_result` against the legacy 2D loop
    // (normalized weights conserve prefilter energy cleanly within tolerance).
    let blurred_r_sum: f32 = half_mid.iter().map(|p| p[0]).sum();
    // 4x4 bright center downsamples to ~2x2 texels at half-res with R = bright_pass(8.0) ~ 7.0.
    let expected_r_sum = 4.0 * 7.0;
    assert!(
        (blurred_r_sum - expected_r_sum).abs() <= expected_r_sum * 0.15,
        "bloom energy shifted too far: sum={blurred_r_sum}, expected~={expected_r_sum}"
    );

    let cfg_wide = BloomConfig {
        max_iterations: 8,
        ..cfg_mid
    };
    let half_wide = run_bloom(cfg_wide, "bloom_result", (w / 2, h / 2));
    let wide_peak = px(&half_wide, 15, 15)[0];
    let wide_halo = px(&half_wide, 20, 15)[0];
    let mid_halo = px(&half_mid, 20, 15)[0];
    assert!(
        wide_peak < peak[0] && wide_halo > mid_halo,
        "max_iterations=8 should spread wider than 4: wide=({wide_peak}, {wide_halo}) vs mid=({}, {mid_halo})",
        peak[0]
    );

    let combined = run_bloom(cfg_mid, "bloomed_hdr", (w, h));
    let combined_center = combined[(32 * w + 32) as usize];
    let combined_corner = combined[0];
    assert!(combined_center[0] > bright[0] + 0.5, "center={combined_center:?}");
    for ch in 0..4 {
        assert!(
            (combined_corner[ch] - base[ch]).abs() <= 0.01,
            "corner={combined_corner:?}"
        );
    }
}

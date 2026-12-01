//! GPU execution contracts for `acacia-render`'s shared filter passes
//! (`separable_blur`, `color_matrix`, `shadow`) across region bounds and masks.

use std::sync::Arc;

use acacia_app::App;
use acacia_gpu::api::{Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, Extent3d, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureDimension, TextureFormat, TextureHandle, TexturePool, TextureStore, TextureUsages,
};
use acacia_render::filters::{
    BlurAxis, ColorMatrixSpec, FilterMaskMode, FilterMaskResource, FilterRegion, FilterTarget, FilterUniforms,
    SeparableBlurSpec, ShadowSpec, add_color_matrix_pass, add_separable_blur_pass, add_shadow_pass,
};
use acacia_render::shader_registry::VARIANT_SETS;
use acacia_render::{RenderCorePlugin, RenderGraph};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet};
use acacia_shader_aot::{ShaderBackend, build_shader_library};
use acacia_shader_test_support::shader_backend;

const SIZE: u32 = 64;

fn filter_app(gpu: &GpuDevice) -> App {
    let shaders = Arc::new(
        build_shader_library(&[("acacia-render", VARIANT_SETS)], &[shader_backend(gpu)])
            .expect("build shared filter shaders"),
    );
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_plugin(RenderCorePlugin);
    app
}

fn create_rgba8_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    data: &[u8],
) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST
                | TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let texture = textures.texture(handle).unwrap().clone();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        data,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    handle
}

fn run_graph(
    app: &App,
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    mut graph: RenderGraph,
    output: TextureHandle,
) -> Vec<u8> {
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
        .expect("execute shared filter graph");
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE + x) * 4) as usize;
    pixels[i..i + 4].try_into().unwrap()
}

#[test]
fn separable_blur_respects_subsurface_region_and_optional_mask() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let app = filter_app(&gpu);
    let mut textures = TextureStore::new();
    let mut src_data = vec![0u8; (SIZE * SIZE * 4) as usize];
    let mut mask_data = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let idx = ((y * SIZE + x) * 4) as usize;
            if (8..24).contains(&x) && (8..24).contains(&y) {
                src_data[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
            let mask_alpha = if x < 16 { 255 } else { 128 };
            mask_data[idx..idx + 4].copy_from_slice(&[255, 255, 255, mask_alpha]);
        }
    }
    let src = create_rgba8_texture(&gpu, &mut textures, "blur_src", &src_data);
    let mask = create_rgba8_texture(&gpu, &mut textures, "blur_mask", &mask_data);
    let dst = create_rgba8_texture(&gpu, &mut textures, "blur_dst", &[0u8; (SIZE * SIZE * 4) as usize]);

    let uniforms = FilterUniforms::new("blur_test_uniforms");
    let mut graph = RenderGraph::new(SIZE, SIZE);
    graph.import_texture("src", src);
    graph.import_texture("mask", mask);
    graph.import_texture("dst", dst);

    let spec_h = SeparableBlurSpec::ui_layer(BlurAxis::Horizontal, (32, 32), (SIZE, SIZE), 3.0);
    let spec_v = SeparableBlurSpec::ui_layer(BlurAxis::Vertical, (32, 32), (SIZE, SIZE), 3.0);
    add_separable_blur_pass(
        &mut graph,
        "blur_h",
        "src",
        FilterTarget::Color {
            name: "mid".into(),
            format: TextureFormat::Rgba8Unorm,
        },
        None,
        spec_h,
        uniforms.slot(0),
    );
    add_separable_blur_pass(
        &mut graph,
        "blur_v",
        "mid",
        FilterTarget::Existing {
            name: "dst".into(),
            format: TextureFormat::Rgba8Unorm,
        },
        Some(FilterMaskResource {
            name: "mask".into(),
            uv_bounds: [0.0, 0.0, 0.5, 0.5],
            mode: FilterMaskMode::Alpha,
        }),
        spec_v,
        uniforms.slot(1),
    );
    graph.set_output("dst");

    let pixels = run_graph(&app, &gpu, &mut textures, graph, dst);
    let left_inside = pixel(&pixels, 12, 16);
    let right_masked = pixel(&pixels, 20, 16);
    let outside_halo = pixel(&pixels, 5, 16);
    let inside_zero = pixel(&pixels, 1, 1);
    let beyond_region = pixel(&pixels, 40, 16);
    assert!(left_inside[0] > 225, "expected bright center left: {left_inside:?}");
    assert!(
        (right_masked[0] as i32 - 120).abs() <= 15,
        "expected half mask right: {right_masked:?}"
    );
    assert!(
        outside_halo[0] > 0 && outside_halo[0] < 128,
        "blur halo: {outside_halo:?}"
    );
    assert_eq!(inside_zero, [0, 0, 0, 0], "zero border inside region");
    assert_eq!(
        beyond_region,
        [0, 0, 0, 255],
        "untouched graph clear outside target region"
    );
}

#[test]
fn color_matrix_and_shadow_apply_region_rect_and_luminance_mask() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let app = filter_app(&gpu);
    let mut textures = TextureStore::new();
    let mut src_data = vec![0u8; (SIZE * SIZE * 4) as usize];
    let mut mask_data = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let idx = ((y * SIZE + x) * 4) as usize;
            if (16..32).contains(&x) && (16..32).contains(&y) {
                src_data[idx..idx + 4].copy_from_slice(&[200, 100, 50, 255]);
            }
            mask_data[idx..idx + 4].copy_from_slice(&[128, 128, 128, 255]);
        }
    }
    let src = create_rgba8_texture(&gpu, &mut textures, "cm_src", &src_data);
    let mask = create_rgba8_texture(&gpu, &mut textures, "cm_mask", &mask_data);
    let dst = create_rgba8_texture(&gpu, &mut textures, "cm_dst", &[0u8; (SIZE * SIZE * 4) as usize]);

    let uniforms = FilterUniforms::new("cm_shadow_test_uniforms");
    let mut graph = RenderGraph::new(SIZE, SIZE);
    graph.import_texture("src", src);
    graph.import_texture("mask", mask);
    graph.import_texture("dst", dst);

    let matrix_region = FilterRegion::pixel_rect(
        [12, 12, 40, 40],
        [SIZE, SIZE],
        [12.0 / 64.0, 12.0 / 64.0, 52.0 / 64.0, 52.0 / 64.0],
    );
    let cm_spec = ColorMatrixSpec::ui_layer(
        [[0.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]],
        1.0,
        matrix_region,
    );
    add_color_matrix_pass(
        &mut graph,
        "grade_masked",
        "src",
        FilterTarget::Color {
            name: "graded".into(),
            format: TextureFormat::Rgba8Unorm,
        },
        Some(FilterMaskResource {
            name: "mask".into(),
            uv_bounds: [0.0, 0.0, 1.0, 1.0],
            mode: FilterMaskMode::Luminance,
        }),
        cm_spec,
        uniforms.slot(0),
    );
    let blur_h = SeparableBlurSpec::ui_layer(BlurAxis::Horizontal, (SIZE, SIZE), (SIZE, SIZE), 2.0);
    let blur_v = SeparableBlurSpec::ui_layer(BlurAxis::Vertical, (SIZE, SIZE), (SIZE, SIZE), 2.0);
    add_separable_blur_pass(
        &mut graph,
        "shadow_blur_h",
        "graded",
        FilterTarget::Color {
            name: "blur_mid".into(),
            format: TextureFormat::Rgba8Unorm,
        },
        None,
        blur_h,
        uniforms.slot(1),
    );
    add_separable_blur_pass(
        &mut graph,
        "shadow_blur_v",
        "blur_mid",
        FilterTarget::Color {
            name: "blurred".into(),
            format: TextureFormat::Rgba8Unorm,
        },
        None,
        blur_v,
        uniforms.slot(2),
    );
    let shadow_spec = ShadowSpec::ui_layer((SIZE, SIZE), (SIZE, SIZE), [6.0, 6.0], [0.0, 0.0, 1.0, 1.0]);
    add_shadow_pass(
        &mut graph,
        "drop_shadow",
        "graded",
        "blurred",
        FilterTarget::Existing {
            name: "dst".into(),
            format: TextureFormat::Rgba8Unorm,
        },
        None,
        shadow_spec,
        uniforms.slot(3),
    );
    graph.set_output("dst");

    let pixels = run_graph(&app, &gpu, &mut textures, graph, dst);
    let fg = pixel(&pixels, 24, 24);
    let shadow_px = pixel(&pixels, 34, 34);
    let corner = pixel(&pixels, 2, 2);
    assert!(
        fg[0] > fg[1] && fg[0] > 100 && fg[3] < 200,
        "masked graded foreground: {fg:?}"
    );
    assert!(
        shadow_px[2] > 20 && shadow_px[0] < 20,
        "offset blue shadow: {shadow_px:?}"
    );
    assert_eq!(corner, [0, 0, 0, 255], "outside region must retain graph clear");
}

#[test]
fn hdr_color_matrix_preserves_values_above_one_without_clamping() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let app = filter_app(&gpu);
    let mut textures = TextureStore::new();
    let src_data = [255u8; (SIZE * SIZE * 4) as usize];
    let src = create_rgba8_texture(&gpu, &mut textures, "hdr_seed", &src_data);
    let dst = create_rgba8_texture(&gpu, &mut textures, "hdr_out", &[0u8; (SIZE * SIZE * 4) as usize]);

    let uniforms = FilterUniforms::new("hdr_cm_test");
    let mut graph = RenderGraph::new(SIZE, SIZE);
    graph.import_texture("src", src);
    graph.import_texture("dst", dst);

    let boost = ColorMatrixSpec {
        rows: [[4.0, 0.0, 0.0, 0.0], [0.0, 2.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
        alpha_scale: 1.0,
        saturation: 1.0,
        alpha_mode: acacia_render::ColorMatrixAlphaMode::HdrStraight,
        region: FilterRegion::full(),
    };
    let grade = ColorMatrixSpec::color_grading(0.0, 0.2, -0.1, 1.2, 1.15);
    let downscale = ColorMatrixSpec {
        rows: [[0.2, 0.0, 0.0, 0.0], [0.0, 0.2, 0.0, 0.0], [0.0, 0.0, 0.2, 0.0]],
        alpha_scale: 1.0,
        saturation: 1.0,
        alpha_mode: acacia_render::ColorMatrixAlphaMode::HdrStraight,
        region: FilterRegion::full(),
    };
    add_color_matrix_pass(
        &mut graph,
        "hdr_boost",
        "src",
        FilterTarget::Color {
            name: "hdr_a".into(),
            format: TextureFormat::Rgba16Float,
        },
        None,
        boost,
        uniforms.slot(0),
    );
    add_color_matrix_pass(
        &mut graph,
        "hdr_grade",
        "hdr_a",
        FilterTarget::Color {
            name: "hdr_b".into(),
            format: TextureFormat::Rgba16Float,
        },
        None,
        grade,
        uniforms.slot(1),
    );
    add_color_matrix_pass(
        &mut graph,
        "hdr_pack",
        "hdr_b",
        FilterTarget::Existing {
            name: "dst".into(),
            format: TextureFormat::Rgba8Unorm,
        },
        None,
        downscale,
        uniforms.slot(2),
    );
    graph.set_output("dst");

    let pixels = run_graph(&app, &gpu, &mut textures, graph, dst);
    let center = pixel(&pixels, 32, 32);
    // 4.0 boosted through contrast 1.2 & temp +0.2 yields > 4.5 before 0.2 downscale (~0.95 = 242/255).
    // If HDR had clamped at 1.0, 0.2 downscale would yield <= 0.25 (<= 64).
    assert!(
        center[0] > 200 && center[1] > 80 && center[0] > center[1],
        "expected unclamped HDR grading: {center:?}"
    );
}

#[test]
fn shared_filter_shaders_compile_to_spirv_and_wgsl() {
    let sets: &[ShaderVariantSet] = &[
        acacia_render::shader_registry::SEPARABLE_BLUR_VARIANTS,
        acacia_render::shader_registry::COLOR_MATRIX_VARIANTS,
        acacia_render::shader_registry::SHADOW_VARIANTS,
    ];
    let backends = if cfg!(target_os = "macos") {
        &[ShaderBackend::Wgpu, ShaderBackend::Ash, ShaderBackend::Metal][..]
    } else {
        &[ShaderBackend::Wgpu, ShaderBackend::Ash][..]
    };
    let library =
        build_shader_library(&[("acacia-render", sets)], backends).expect("shared filters must emit SPIR-V and WGSL");
    assert_eq!(library.len(), 3);
}

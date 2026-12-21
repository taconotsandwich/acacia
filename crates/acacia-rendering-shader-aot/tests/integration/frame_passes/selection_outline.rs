//! GPU readback contracts for `acacia-render`'s `AcaciaSelectionOutlineFeature`,
//! verifying sRGB `OutlineStyle` colors reach both sRGB and linear targets
//! accurately.

use std::sync::Arc;

use acacia_app::App;
use acacia_core::Color as CoreColor;
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{BindGroupStore, BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool, TextureStore};
use acacia_render::shader_registry::VARIANT_SETS;
use acacia_render::{
    AcaciaRenderFeature, AcaciaSelectionOutlineFeature, CurrentRenderView, FRAME_TARGET_GRAPH_OUTPUT, OutlineKind,
    OutlineShape, OutlineStyle, RenderCorePlugin, RenderTargetSettings, RenderViewSpace, SelectionOutline,
    engine::RhiRenderGraph,
};
use acacia_rhi::{
    BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use acacia_shader_test_support::shader_backend;
use glam::{Mat4, Quat};

const SIZE: u32 = 64;
const ACCENT: [u8; 4] = [110, 148, 204, 255];

fn srgb_from_u8([r, g, b, a]: [u8; 4]) -> [f32; 4] {
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        f32::from(a) / 255.0,
    ]
}

fn outline_style() -> OutlineStyle {
    let mut active = srgb_from_u8(ACCENT);
    active[3] = 1.0;
    let mut selected = active;
    selected[3] = 0.6;
    OutlineStyle {
        active,
        selected,
        hovered: [0.0, 0.0, 1.0, 0.6],
        hidden_opacity: 0.35,
        selection_width: 3.0,
        hover_width: 1.0,
    }
}

fn center_quad_triangles() -> Vec<[[f32; 3]; 3]> {
    let a = [-0.25, -0.25, 0.0];
    let b = [0.25, -0.25, 0.0];
    let c = [0.25, 0.25, 0.0];
    let d = [-0.25, 0.25, 0.0];
    vec![[a, b, c], [a, c, d]]
}

fn render_outline(kind: OutlineKind, style: OutlineStyle, format: TextureFormat) -> Option<Vec<u8>> {
    let gpu = acacia_gpu::test_helpers::try_init_gpu()?;
    let shaders = Arc::new(
        build_shader_library(&[("acacia-render", VARIANT_SETS)], &[shader_backend(&gpu)])
            .expect("build acacia-render shaders"),
    );
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_plugin(RenderCorePlugin);
    app.add_resource(RenderTargetSettings::default());
    app.add_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));
    app.add_resource(SelectionOutline {
        style,
        shapes: vec![OutlineShape {
            kind,
            triangles: center_quad_triangles(),
        }],
    });

    let mut textures = TextureStore::new();
    let target = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST
                | TextureUsages::TEXTURE_BINDING,
        )
        .with_label("selection_outline_target"),
    );
    let black = [0, 0, 0, 255].repeat((SIZE * SIZE) as usize);
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(target).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &black,
        BufferDataLayout {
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

    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, target);
    acacia_render::engine::run_feature_passes(&AcaciaSelectionOutlineFeature, &mut graph, &app.world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &app.world,
        )
        .expect("execute selection outline graph");

    Some(pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(target).unwrap(),
        SIZE,
        SIZE,
    )))
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let index = ((y * SIZE + x) * 4) as usize;
    pixels[index..index + 4].try_into().unwrap()
}

#[test]
fn active_outline_ring_encodes_srgb_accent_onto_srgb_target() {
    let Some(pixels) = render_outline(OutlineKind::Active, outline_style(), TextureFormat::Rgba8UnormSrgb) else {
        return;
    };
    let ring = pixel(&pixels, 22, 32);
    assert!(
        ring.iter()
            .zip(ACCENT)
            .all(|(actual, expected)| actual.abs_diff(expected) <= 1),
        "expected sRGB accent {ACCENT:?} on Rgba8UnormSrgb target, got {ring:?}"
    );
    assert_eq!(pixel(&pixels, 32, 32), [0, 0, 0, 255], "interior stays bare");
    assert_eq!(pixel(&pixels, 2, 2), [0, 0, 0, 255], "far background stays bare");
}

#[test]
fn selected_outline_ring_alpha_blends_in_linear_light_on_srgb_target() {
    let Some(pixels) = render_outline(OutlineKind::Selected, outline_style(), TextureFormat::Rgba8UnormSrgb) else {
        return;
    };
    let ring = pixel(&pixels, 22, 32);
    let accent = srgb_from_u8(ACCENT);
    let linear = CoreColor::new(accent[0], accent[1], accent[2], 1.0).to_linear() * 0.6;
    let encoded = CoreColor::from_linear(linear);
    let expected = [
        (encoded.r * 255.0).round() as u8,
        (encoded.g * 255.0).round() as u8,
        (encoded.b * 255.0).round() as u8,
    ];
    assert!(
        ring[..3]
            .iter()
            .zip(expected)
            .all(|(actual, exp)| actual.abs_diff(exp) <= 1),
        "expected linear-blended sRGB accent {expected:?} on Rgba8UnormSrgb target, got {ring:?}"
    );
}

#[test]
fn active_outline_ring_keeps_srgb_values_on_linear_unorm_target() {
    let Some(pixels) = render_outline(OutlineKind::Active, outline_style(), TextureFormat::Rgba8Unorm) else {
        return;
    };
    let ring = pixel(&pixels, 22, 32);
    assert!(
        ring.iter()
            .zip(ACCENT)
            .all(|(actual, expected)| actual.abs_diff(expected) <= 1),
        "expected sRGB accent {ACCENT:?} on Rgba8Unorm target, got {ring:?}"
    );
}

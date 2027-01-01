use acacia_app::{App, FrameExecution};
use acacia_core::engine::ToScript;
use acacia_core::{Color, Vector2, Vector3};
use acacia_gizmos::{GizmoDepthMode, Gizmos3D};
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::try_init_gpu;
use glam::Vec3;

use super::{BufferWrites, counting_device, frame_writes};
use crate::shader_scenes::mixed_camera_jobs::bare_mixed_app_with;

const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;

/// Queues one line and one triangle in each layer, in front of the camera,
/// which looks along +z.
fn queue_primitives(app: &mut App) {
    let mut gizmos = app.world.resource_mut::<Gizmos3D>();
    let (a, b, c) = (
        Vec3::new(-8.0, -8.0, 10.0),
        Vec3::new(8.0, -8.0, 10.0),
        Vec3::new(0.0, 8.0, 10.0),
    );
    let yellow = Color::new(1.0, 1.0, 0.0, 1.0);
    {
        let mut depth = gizmos.with_depth_mode(GizmoDepthMode::DepthTested);
        depth.line(a.to_script(), b.to_script(), yellow);
        depth.triangle(a.to_script(), b.to_script(), c.to_script(), yellow);
    }
    let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    overlay.line(b.to_script(), c.to_script(), yellow);
    overlay.triangle(a.to_script(), b.to_script(), c.to_script(), yellow);
}

/// The writes of the still frames of a mixed app that queues the same
/// immediate primitives every frame, or none.
fn still_frame_writes(gpu: &GpuDevice, primitives: bool) -> Vec<BufferWrites> {
    let (mut app, _, _) = bare_mixed_app_with(gpu, false, &[]);
    let written = frame_writes(gpu, FRAMES, || {
        if primitives {
            queue_primitives(&mut app);
        }
        app.run_frame(FrameExecution::UpdateAndRender);
    });
    written[STILL_FROM..].to_vec()
}

#[test]
fn still_frames_write_no_immediate_primitives() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let bare = still_frame_writes(&gpu, false);
    let drawn = still_frame_writes(&gpu, true);
    // Each still frame queues the primitives of the frame before, seen from
    // the same camera, so drawing them writes nothing.
    assert_eq!(drawn, bare);
}

fn render_gizmo_label_overlay(
    space: acacia_render::RenderViewSpace,
    format: acacia_rhi::TextureFormat,
    culling_mask: u32,
    queue: impl FnOnce(&mut acacia_ecs::World),
) -> Option<Vec<u8>> {
    use acacia_gpu::api::TexelCopyTextureInfo;
    use acacia_gpu::{BindGroupStore, BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool, TextureStore};
    use acacia_render::{
        AcaciaImmediateOverlayFeature, AcaciaWorldTextFeature, CurrentRenderCamera, CurrentRenderView,
        FRAME_TARGET_GRAPH_OUTPUT, RenderCorePlugin, RenderTargetSettings, engine::RhiRenderGraph,
        font_asset_sync_system, world_text_gpu_upload_system, world_text_prepare_system,
    };
    use acacia_rhi::{
        BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureDimension, TextureUsages,
    };
    use acacia_shader::ShaderVariantCache;
    use acacia_shader_aot::build_shader_library;
    use acacia_shader_test_support::shader_backend;
    use glam::{Mat4, Quat};
    use std::sync::Arc;

    const SIZE: u32 = 128;

    let gpu = try_init_gpu()?;
    let shaders = Arc::new(
        build_shader_library(
            &[("acacia-render", acacia_render::shader_registry::VARIANT_SETS)],
            &[shader_backend(&gpu)],
        )
        .expect("build acacia-render shaders"),
    );

    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_plugin(RenderCorePlugin);
    app.add_resource(RenderTargetSettings {
        ldr_format: format,
        ..RenderTargetSettings::default()
    });
    app.add_resource(CurrentRenderView::new(
        None,
        space,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));
    app.add_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask,
    });

    queue(&mut app.world);

    let mut frame = acacia_gizmos::GizmoRenderFrame::default();
    let cfg = acacia_gizmos::GizmoConfigStore::new();
    acacia_gizmos::engine::collect_gizmos_2d(
        &app.world.resource::<acacia_gizmos::Gizmos2D>(),
        &cfg,
        &mut frame.batch_2d,
    );
    acacia_gizmos::engine::collect_gizmos_3d(
        &app.world.resource::<acacia_gizmos::Gizmos3D>(),
        &cfg,
        &mut frame.batch_3d,
    );
    app.world.insert_resource(frame);

    font_asset_sync_system(&mut app.world);
    world_text_prepare_system(&mut app.world);
    world_text_gpu_upload_system(&mut app.world);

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
        .with_label("gizmo_label_overlay_target"),
    );
    let black = [0u8, 0, 0, 255].repeat((SIZE * SIZE) as usize);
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
    acacia_render::engine::run_feature_passes(
        &AcaciaWorldTextFeature::new(FRAME_TARGET_GRAPH_OUTPUT, false),
        &mut graph,
        &app.world,
    );
    acacia_render::engine::run_feature_passes(&AcaciaImmediateOverlayFeature, &mut graph, &app.world);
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
        .expect("execute gizmo label overlay render graph");

    Some(pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(target).unwrap(),
        SIZE,
        SIZE,
    )))
}

#[test]
fn runtime_gizmo_labels_render_in_2d_and_3d_overlay_passes_on_unorm_and_srgb_targets() {
    use acacia_app::RenderLayerMask;
    use acacia_gizmos::Gizmos2D;
    use acacia_render::{RenderViewSpace, TextRenderer};
    use acacia_rhi::TextureFormat;

    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        let Some(pixels_2d) = render_gizmo_label_overlay(RenderViewSpace::World2D, format, u32::MAX, |world| {
            world
                .resource_mut::<Gizmos2D>()
                .label(Vector2::ZERO, "HI", Color::new(1.0, 0.0, 0.0, 1.0), 24.0);
        }) else {
            return;
        };
        let red_2d: Vec<_> = pixels_2d.as_chunks::<4>().0.iter().filter(|px| px[0] > 0).collect();
        assert!(
            red_2d.len() > 20,
            "2D gizmo label must produce red glyph pixels for {format:?}, got {}",
            red_2d.len()
        );
        assert!(
            red_2d.iter().all(|px| px[1] == 0 && px[2] == 0),
            "red 2D gizmo label must only light the red channel for {format:?}"
        );

        let pixels_3d = render_gizmo_label_overlay(RenderViewSpace::World3D, format, u32::MAX, |world| {
            world
                .resource_mut::<Gizmos3D>()
                .label(Vector3::ZERO, "HI", Color::new(0.0, 1.0, 0.0, 1.0), 24.0);
        })
        .unwrap();
        let green_3d: Vec<_> = pixels_3d.as_chunks::<4>().0.iter().filter(|px| px[1] > 0).collect();
        assert!(
            green_3d.len() > 20,
            "3D gizmo label must produce green glyph pixels for {format:?}, got {}",
            green_3d.len()
        );
        assert!(
            green_3d.iter().all(|px| px[0] == 0 && px[2] == 0),
            "green 3D gizmo label must only light the green channel for {format:?}"
        );
    }

    // Layer mask filtering must hide labels outside the camera's mask.
    let masked = render_gizmo_label_overlay(
        RenderViewSpace::World3D,
        TextureFormat::Rgba8UnormSrgb,
        0b0010,
        |world| {
            let mut gizmos = world.resource_mut::<Gizmos3D>();
            let mut scoped = gizmos.with_layer_mask(RenderLayerMask::new(0b0001));
            scoped.label(Vector3::ZERO, "HI", Color::new(1.0, 0.0, 0.0, 1.0), 24.0);
        },
    )
    .unwrap();
    assert!(
        masked
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[0] == 0 && px[1] == 0 && px[2] == 0),
        "gizmo label outside camera culling mask must draw nothing"
    );

    // Coexistence: a TextRenderer and a Gizmos2D label in the same frame both draw.
    let combined = render_gizmo_label_overlay(
        RenderViewSpace::World2D,
        TextureFormat::Rgba8UnormSrgb,
        u32::MAX,
        |world| {
            let entity = world.spawn();
            world.add_component(
                entity,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(0.0, 0.5))
                    .to_world(),
            );
            world.add_component(
                entity,
                TextRenderer::default()
                    .with_text("AB")
                    .with_font_size(24.0)
                    .unwrap()
                    .with_pixels_per_unit(64.0)
                    .unwrap()
                    .with_color(Color::new(1.0, 0.0, 0.0, 1.0)),
            );
            world
                .resource_mut::<Gizmos2D>()
                .label(Vector2::new(0.0, -0.5), "HI", Color::new(0.0, 1.0, 0.0, 1.0), 24.0);
        },
    )
    .unwrap();
    let red_count = combined
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 80 && px[1] == 0)
        .count();
    let green_count = combined
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[1] > 80 && px[0] == 0)
        .count();
    assert!(
        red_count > 20,
        "TextRenderer must draw alongside gizmo label (got {red_count})"
    );
    assert!(
        green_count > 20,
        "gizmo label must draw alongside TextRenderer (got {green_count})"
    );
}

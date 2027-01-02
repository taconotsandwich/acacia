use acacia_core::engine::EntityBits;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::{AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind};
use acacia_rhi::TextureFormat;
use acacia_ui_paint::UIRectInstance;
use acacia_ui_paint::batch::{BatchKind, UIBatch, UIOverlayDrawList, UIWorldSpaceDrawList};
use acacia_ui_paint::clip::ClipId;
use acacia_ui_paint::feature::{AcaciaUIOverlayTargetFeature, AcaciaUIWorldSpaceFeature};

use super::{CanvasMode, SIZE, assert_pixel, configured_world, render_prepared, scene};

/// A 2D renderer draws world UI into its LDR target and the overlay into the
/// frame target, and a window's frame target is often BGRA where LDR is RGBA.
/// The UI has to draw into both in the same frame.
#[test]
fn ui_draws_into_every_format_its_renderer_targets() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let ldr = TextureFormat::Rgba8UnormSrgb;
    let frame = TextureFormat::Bgra8UnormSrgb;
    let mut textures = acacia_gpu::TextureStore::new();
    let frame_texture = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            frame,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("ui_pixel_frame_target"),
    );

    // The world canvas draws the red rect at batch 0; the overlay canvas draws
    // a green one at batch 1.
    let mut list = scene(&[Vec::new()]);
    list.rect_instances
        .push(UIRectInstance::solid([8.0, 8.0], [8.0, 8.0], [0.0, 1.0, 0.0, 1.0]));
    list.batches.push(UIBatch {
        kind: BatchKind::Rect,
        instance_start: 1,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    let mode = CanvasMode::World {
        projection: glam::Mat4::IDENTITY,
        depth_test: false,
        depth_attachment: false,
    };
    let (world, world_ui) = configured_world(&gpu, list, ldr, mode, |world| {
        let mut overlay = {
            let mut world_list = world.resource_mut::<UIWorldSpaceDrawList>();
            world_list.entries[0].batch_count = 1;
            world_list.entries[0].clone()
        };
        overlay.entity = acacia_core::Entity::new(1, 1);
        overlay.world_placement = None;
        overlay.view_index = 1;
        overlay.pixels_per_unit = 1.0;
        overlay.world_size = [0.0; 2];
        overlay.batch_start = 1;
        world.insert_resource(UIOverlayDrawList { entries: vec![overlay] });
        world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            frame_texture,
            SIZE,
            SIZE,
            frame,
        ));
        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(AcaciaUIWorldSpaceFeature::new("ldr", false)));
        pipeline.add_feature(Box::new(AcaciaUIOverlayTargetFeature::new(FRAME_TARGET_GRAPH_OUTPUT)));
        world.insert_resource(pipeline);
    });

    let world_pixels = render_prepared(&gpu, &world, world_ui.as_ref(), ldr, mode, [SIZE; 2]);
    assert_pixel(&world_pixels, [24, 24], [255, 0, 0, 255], 1);
    assert_pixel(&world_pixels, [10, 10], [0, 0, 0, 255], 1);

    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, frame_texture);
    graph.add_pass("scene", |pass| {
        pass.write_color(FRAME_TARGET_GRAPH_OUTPUT, frame);
    });
    acacia_render::engine::run_feature_passes(
        &AcaciaUIOverlayTargetFeature::new(FRAME_TARGET_GRAPH_OUTPUT),
        &mut graph,
        &world,
    );
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
    graph
        .execute_with_world(
            &gpu,
            &mut acacia_gpu::TexturePool::new(),
            &mut acacia_gpu::BufferPool::new(),
            &mut textures,
            &mut acacia_gpu::BufferStore::new(),
            &acacia_gpu::PipelineCache::new(),
            &acacia_gpu::BindGroupStore::new(),
            &acacia_gpu::SamplerCache::new(),
            &world,
        )
        .expect("execute the overlay into the frame target");
    let frame_pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(frame_texture).unwrap(),
        SIZE,
        SIZE,
    ));
    assert_pixel(&frame_pixels, [10, 10], [0, 255, 0, 255], 1);
    assert_pixel(&frame_pixels, [24, 24], [0, 0, 0, 255], 1);
}

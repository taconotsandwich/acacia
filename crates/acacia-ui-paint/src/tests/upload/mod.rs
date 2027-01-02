use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_ui_api::UIImageSampler;

use crate::batch::UIBatch;
use crate::clip::ClipId;
use crate::instance::{UIImageDrawInstance, UIImagePlacement, UITextInstance};

mod assets;
mod background;
mod fit;
mod gradients;
mod nine_slice;
mod pixels;
mod text;

/// The column-major 4x4 matrix a batch carries for the 2D affine map
/// `[a, b, c, d, tx, ty]`.
fn affine([a, b, c, d, tx, ty]: [f32; 6]) -> [f32; 16] {
    [
        a, b, 0.0, 0.0, //
        c, d, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        tx, ty, 0.0, 1.0,
    ]
}

/// A batch matrix that turns its box a little about the vertical axis and
/// sees it through a perspective, so its `w` row is not the identity's.
fn tilted() -> [f32; 16] {
    let mut matrix = affine([0.9, 0.0, 0.0, 1.0, 0.0, 0.0]);
    matrix[3] = -0.001;
    matrix
}

fn image_batch(source: &str, instance_start: u32, instance_count: u32) -> UIBatch {
    UIBatch {
        kind: BatchKind::Image,
        instance_start,
        instance_count,
        clip: ClipId::ROOT,
        image_source: Some(UIImageSource::Key(source.to_string())),
        image_sampler: UIImageSampler::default(),
        transform: None,
        view_slot: 0,
    }
}

fn quad(x: f32) -> UIImageDrawInstance {
    UIImageDrawInstance {
        instance: UITextInstance {
            position: [x, 0.0],
            size: [16.0, 16.0],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        },
        placement: UIImagePlacement::Authored,
    }
}

#[test]
fn sprite_image_uvs_rewrite_matching_image_batches() {
    let mut draw_list = UIDrawList::new();
    draw_list.image_instances = vec![quad(0.0), quad(16.0), quad(32.0)];
    draw_list.batches = vec![image_batch("hero", 0, 2), image_batch("background", 2, 1)];

    let mut sprite_uvs = HashMap::new();
    sprite_uvs.insert(
        UIImageSource::Key("hero".to_string()),
        ResolvedUIImage {
            uv_min: [0.25, 0.5],
            uv_max: [0.5, 0.75],
            size_px: [64.0, 64.0],
        },
    );

    let mut instances = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &sprite_uvs, &HashMap::new(), &[], &mut instances);
    assert_eq!(instances[0].uv_min, [0.25, 0.5]);
    assert_eq!(instances[0].uv_max, [0.5, 0.75]);
    assert_eq!(instances[1].uv_min, [0.25, 0.5]);
    assert_eq!(instances[1].uv_max, [0.5, 0.75]);
    assert_eq!(instances[2].uv_min, [0.0, 0.0]);
    assert_eq!(instances[2].uv_max, [1.0, 1.0]);
}

#[test]
fn a_dynamic_batch_keeps_the_quad_it_was_painted_with() {
    let mut draw_list = UIDrawList::new();
    draw_list.image_instances = vec![quad(0.0)];
    draw_list.batches = vec![UIBatch {
        kind: BatchKind::Image,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: Some(UIImageSource::Dynamic(crate::UIDynamicSourceId::new(
            acacia_core::engine::window_id_from_raw(1),
            acacia_core::Entity::new(4, 1),
        ))),
        image_sampler: UIImageSampler::default(),
        transform: None,
        view_slot: 0,
    }];

    let mut instances = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &HashMap::new(), &HashMap::new(), &[], &mut instances);
    assert_eq!(instances[0].uv_min, [0.0, 0.0]);
    assert_eq!(instances[0].uv_max, [1.0, 1.0]);
}

#[test]
fn image_corner_radii_upload_into_gpu_instances() {
    let mut draw_list = UIDrawList::new();
    draw_list.image_instances = vec![quad(0.0)];
    draw_list
        .image_corner_radii
        .insert(0, [[4.0, 8.0], [6.0, 10.0], [12.0, 2.0], [0.0, 0.0]]);
    draw_list.batches = vec![image_batch("hero", 0, 1)];

    let mut instances = Vec::new();
    resolved_ui_image_instances_into(&draw_list, &HashMap::new(), &HashMap::new(), &[], &mut instances);
    assert_eq!(instances[0].corner_radii_x, [4.0, 6.0, 12.0, 0.0]);
    assert_eq!(instances[0].corner_radii_y, [8.0, 10.0, 2.0, 0.0]);
}

#[test]
fn ui_image_sources_reuses_seen_scratch() {
    let mut draw_list = UIDrawList::new();
    draw_list.batches = vec![
        image_batch("hero", 0, 1),
        image_batch("hero", 1, 1),
        image_batch("ignored", 2, 0),
        UIBatch {
            kind: BatchKind::Rect,
            instance_start: 0,
            instance_count: 1,
            clip: ClipId::ROOT,
            image_source: Some(UIImageSource::Key("not-image".to_string())),
            image_sampler: UIImageSampler::default(),
            transform: None,
            view_slot: 0,
        },
        image_batch("background", 3, 1),
    ];
    let expected = vec![
        UIImageSource::Key("hero".to_string()),
        UIImageSource::Key("background".to_string()),
    ];
    let mut sources = Vec::new();
    let mut seen = HashSet::new();

    ui_image_sources_into(&draw_list, &mut sources, &mut seen);
    let seen_capacity = seen.capacity();
    assert_eq!(sources, expected);
    assert!(seen_capacity >= 2);
    assert!(seen.is_empty());

    sources.clear();
    ui_image_sources_into(&draw_list, &mut sources, &mut seen);
    assert_eq!(sources, expected);
    assert_eq!(seen.capacity(), seen_capacity);
    assert!(seen.is_empty());
}

/// A dynamic source is collected like any other, because it too has to be
/// resolved before the instances are built -- not from the catalog, which has
/// no key to answer with, but from the extent of the texture its owner's
/// frames land in. Without it in this list an attached surface has no natural
/// size and every fit falls back to stretching.
#[test]
fn a_dynamic_source_is_collected_so_its_size_can_be_measured() {
    let mut draw_list = UIDrawList::new();
    draw_list.batches = vec![UIBatch {
        kind: BatchKind::Image,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: Some(UIImageSource::Dynamic(crate::UIDynamicSourceId::new(
            acacia_core::engine::window_id_from_raw(1),
            acacia_core::Entity::new(4, 1),
        ))),
        image_sampler: UIImageSampler::default(),
        transform: None,
        view_slot: 0,
    }];
    let mut sources = Vec::new();
    let mut seen = HashSet::new();
    ui_image_sources_into(&draw_list, &mut sources, &mut seen);
    assert_eq!(sources.len(), 1);
    // The catalog is asked only for sources that carry a key, so collecting it
    // never turns into a lookup that cannot succeed.
    assert_eq!(sources[0].asset_key(), None);
}

/// A mask is an image the compositor reads rather than one a quad draws, so
/// nothing in the batches names it. It still has to be resolved before the
/// frame is drawn -- asked of the catalog, and measured -- so it is gathered
/// here with the rest.
#[test]
fn a_mask_names_an_image_the_frame_still_has_to_resolve() {
    let mut draw_list = UIDrawList::new();
    let layer = draw_list.layers.open(crate::UILayerId::ROOT, 0, 0.0);
    draw_list.layers.set_chain(
        layer,
        vec![crate::UIEffect::Mask {
            source: crate::UIMaskSource::Image(UIImageSource::Key("cutout".to_string())),
            mode: crate::UIMaskMode::Alpha,
        }],
    );
    let mut sources = Vec::new();
    let mut seen = HashSet::new();
    ui_image_sources_into(&draw_list, &mut sources, &mut seen);
    assert_eq!(sources, vec![UIImageSource::Key("cutout".to_string())]);
}

/// One key is one image however it is used. A mask that names what a batch
/// already draws is resolved once and uploaded once, so masking an element
/// with its own artwork costs no second copy of it.
#[test]
fn an_image_used_as_both_a_mask_and_a_picture_is_collected_once() {
    let mut draw_list = UIDrawList::new();
    draw_list.batches = vec![image_batch("hero", 0, 1)];
    let layer = draw_list.layers.open(crate::UILayerId::ROOT, 1, 0.0);
    draw_list.layers.set_chain(
        layer,
        vec![crate::UIEffect::Mask {
            source: crate::UIMaskSource::Image(UIImageSource::Key("hero".to_string())),
            mode: crate::UIMaskMode::Luminance,
        }],
    );
    let mut sources = Vec::new();
    let mut seen = HashSet::new();
    ui_image_sources_into(&draw_list, &mut sources, &mut seen);
    assert_eq!(sources, vec![UIImageSource::Key("hero".to_string())]);
}

#[test]
fn the_view_matrix_count_covers_the_highest_index_any_list_uses() {
    let mut world = World::new();
    let mut overlay = UIOverlayDrawList::new();
    overlay.entries.push(entry_with_view(0));
    let mut world_space = UIWorldSpaceDrawList::new();
    world_space.entries.push(entry_with_view(3));
    world.insert_resource(overlay);
    world.insert_resource(world_space);

    assert_eq!(ui_canvas_view_matrix_count(&world), 4);
}

/// The view slots an isolated layer needs sit above every slot the frame's
/// canvases named, so the buffer the upload sizes and the slots the render
/// graph writes into are the same slots.
#[test]
fn an_isolated_layer_is_given_slots_above_every_canvas() {
    let mut world = World::new();
    let mut overlay = UIOverlayDrawList::new();
    let mut entry = entry_with_view(0);
    entry.batch_count = 4;
    entry.view_count = 2;
    overlay.entries.push(entry);
    let mut world_space = UIWorldSpaceDrawList::new();
    world_space.entries.push(entry_with_view(3));

    let mut draw_list = UIDrawList::new();
    draw_list.batches = (0..4).map(|_| image_batch("hero", 0, 1)).collect();
    let layer = draw_list.layers.open(crate::UILayerId::ROOT, 1, 0.0);
    draw_list.layers.grow(layer, [0.0, 0.0, 20.0, 20.0]);
    draw_list.layers.close(layer, 3);

    world.insert_resource(overlay);
    world.insert_resource(world_space);
    world.insert_resource(draw_list);

    let plans = ui_frame_layer_plans(&world);
    assert_eq!(plans.len(), 1);
    assert_eq!(
        plans[0].view_base,
        ui_canvas_view_matrix_count(&world),
        "the layer starts where the canvases stopped"
    );
    assert_eq!(ui_layer_view_end(&plans, plans[0].view_base), 5);
}

#[test]
fn every_screen_canvas_is_drawn_through_a_view_of_its_own_size() {
    let mut world = World::new();
    let mut overlay = UIOverlayDrawList::new();
    overlay.entries.push(entry_with_view(0));
    overlay.entries.push(UICanvasDrawEntry {
        layout_size: [1024.0, 640.0],
        ..entry_with_view(2)
    });
    world.insert_resource(overlay);

    let mut matrices = Vec::new();
    ui_screen_view_matrices_into(&world, &mut matrices);
    assert_eq!(
        matrices,
        vec![(0usize, [640.0, 480.0]), (2usize, [1024.0, 640.0])],
        "no canvas shares a view with another, so a canvas measured against a \
         second window is projected through that window and not the first"
    );
}

/// A world-space canvas is projected by the camera looking at it, not by a
/// window, so it asks for no orthographic view of its own.
#[test]
fn a_world_space_canvas_asks_for_no_screen_view() {
    let mut world = World::new();
    let mut world_space = UIWorldSpaceDrawList::new();
    world_space.entries.push(entry_with_view(1));
    world.insert_resource(world_space);

    let mut matrices = Vec::new();
    ui_screen_view_matrices_into(&world, &mut matrices);
    assert!(matrices.is_empty());
}

#[test]
fn a_ui_drawn_into_a_missing_frame_target_leaves_the_other_formats_to_upload() {
    let mut world = World::new();
    world.insert_resource(pipeline_of(Box::new(crate::AcaciaUIOverlayFeature)));
    let mut renderers = acacia_render::CameraRenderers::default();
    renderers.insert_kind(
        acacia_render::CameraSourceKind::Camera2D,
        pipeline_of(Box::new(crate::AcaciaUIOverlayTargetFeature::new(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
        ))),
    );
    world.insert_resource(renderers);

    let ldr = acacia_render::RenderTargetSettings::default().ldr_format;
    assert_eq!(ui_pipeline_target_formats(&world, ldr), Some(vec![ldr]));
}

#[test]
fn a_ui_drawn_only_into_a_missing_frame_target_has_nothing_to_upload() {
    let mut world = World::new();
    world.insert_resource(pipeline_of(Box::new(crate::AcaciaUIOverlayTargetFeature::new(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
    ))));

    let ldr = acacia_render::RenderTargetSettings::default().ldr_format;
    assert_eq!(ui_pipeline_target_formats(&world, ldr), None);
}

fn pipeline_of(feature: Box<dyn acacia_render::engine::NativeRenderFeature>) -> acacia_render::AcaciaRenderer {
    let mut pipeline = acacia_render::AcaciaRenderer::new();
    pipeline.add_feature(feature);
    pipeline
}

fn entry_with_view(view_index: u32) -> UICanvasDrawEntry {
    UICanvasDrawEntry {
        entity: acacia_core::Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: SortLayer::new(1),
        sort_order: SortOrder::new(0),
        target_camera: None,
        world_placement: None,
        view_index,
        layout_size: [640.0, 480.0],
        screen_rect: None,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        batch_start: 0,
        batch_count: 0,
        view_count: 1,
    }
}

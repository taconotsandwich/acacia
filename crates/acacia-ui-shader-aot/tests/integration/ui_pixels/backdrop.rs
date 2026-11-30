use super::{CanvasMode, assert_pixel, render, render_in, scene};
use acacia_ui_paint::{
    ClipId, ClipShape, UiColorMatrix, UiDrawList, UiEffect, UiLayerId, UiRectInstance,
};

fn backdrop(list: &mut UiDrawList, parent: UiLayerId, ops: Vec<UiEffect>) -> UiLayerId {
    let start = list.batches.len();
    let layer = list.layers.open(parent, start, 6.0);
    list.layers
        .set_chain(layer, [vec![UiEffect::Backdrop], ops].concat());
    let clip = list.clips.push_shape(
        ClipId::ROOT,
        ClipShape::Ellipse {
            center: [28.0; 2],
            radii: [10.0; 2],
        },
    );
    list.layers.set_boundary_clip(layer, clip);
    list.layers.grow(layer, [18.0, 18.0, 20.0, 20.0]);
    list.layers.close(layer, start);
    layer
}

fn rect(list: &mut UiDrawList, position: [f32; 2], color: [f32; 4]) {
    let mut batch = list.batches[0].clone();
    batch.instance_start = list.rect_instances.len() as u32;
    batch.instance_count = 1;
    batch.clip = ClipId::ROOT;
    list.batches.push(batch);
    list.rect_instances
        .push(UiRectInstance::solid(position, [4.0; 2], color));
}

#[test]
fn backdrop_reads_earlier_paint_and_preserves_own_content_and_later_siblings() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (mode, isolated) in [
        (CanvasMode::Overlay, false),
        (CanvasMode::Overlay, true),
        (CanvasMode::Camera { screen_rect: None }, true),
        (
            CanvasMode::World {
                projection: glam::Mat4::IDENTITY,
                depth_test: true,
                depth_attachment: true,
            },
            true,
        ),
    ] {
        let surfaces = if isolated {
            vec![Vec::new()]
        } else {
            Vec::new()
        };
        let mut list = scene(&surfaces);
        let parent = list
            .layers
            .resolve_order()
            .next()
            .unwrap_or(UiLayerId::ROOT);
        backdrop(
            &mut list,
            parent,
            vec![UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5))],
        );
        rect(&mut list, [24.0, 24.0], [0.0, 1.0, 0.0, 1.0]);
        rect(&mut list, [32.0, 24.0], [0.0, 0.0, 1.0, 1.0]);
        if isolated {
            list.layers.close(parent, list.batches.len());
        }
        let pixels = render_in(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm, mode);
        assert_pixel(&pixels, [22, 28], [128, 0, 0, 255], 2);
        assert_pixel(&pixels, [17, 28], [255, 0, 0, 255], 1);
        assert_pixel(&pixels, [20, 20], [255, 0, 0, 255], 1);
        assert_pixel(&pixels, [25, 25], [0, 255, 0, 255], 1);
        assert_pixel(&pixels, [33, 25], [0, 0, 255, 255], 1);
    }
}

#[test]
fn consecutive_backdrops_read_the_prior_result_with_source_over() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut list = scene(&[
        Vec::new(),
        vec![UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5))],
    ]);
    let parent = list
        .layers
        .parent(list.layers.resolve_order().next().unwrap())
        .unwrap();
    backdrop(
        &mut list,
        parent,
        vec![UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5))],
    );
    backdrop(
        &mut list,
        parent,
        vec![UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5))],
    );
    rect(&mut list, [24.0, 24.0], [0.0, 1.0, 0.0, 1.0]);
    list.layers.close(parent, list.batches.len());
    let pixels = render(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm);
    assert_pixel(&pixels, [22, 28], [96, 0, 0, 255], 2);
    assert_pixel(&pixels, [17, 28], [128, 0, 0, 255], 2);
    assert_pixel(&pixels, [25, 25], [0, 255, 0, 255], 1);
}

#[test]
fn an_empty_backdrop_box_captures_the_existing_render_target() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut list = UiDrawList::new();
    backdrop(
        &mut list,
        UiLayerId::ROOT,
        vec![UiEffect::ColorMatrix(UiColorMatrix::contrast(0.0))],
    );
    let pixels = render(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm);
    assert_pixel(&pixels, [28, 28], [128, 128, 128, 255], 2);
    assert_pixel(&pixels, [20, 20], [0, 0, 0, 255], 1);
}

#[test]
fn a_backdrop_on_a_later_empty_canvas_reads_the_previous_canvas() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut list = UiDrawList::new();
    let first = backdrop(
        &mut list,
        UiLayerId::ROOT,
        vec![UiEffect::ColorMatrix(UiColorMatrix::contrast(0.0))],
    );
    let second = backdrop(
        &mut list,
        UiLayerId::ROOT,
        vec![UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5))],
    );
    list.layers.set_canvas(
        first,
        acacia_ui_paint::UiDrawEntryId {
            entity: acacia_core::Entity::new(0, 1),
            view_index: 0,
        },
    );
    list.layers.set_canvas(
        second,
        acacia_ui_paint::UiDrawEntryId {
            entity: acacia_core::Entity::new(1, 1),
            view_index: 1,
        },
    );
    let pixels = super::render_configured(
        &gpu,
        list,
        acacia_gpu::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            let entries = world.resource_mut::<acacia_ui_paint::UiOverlayDrawList>();
            let mut next = entries.entries[0].clone();
            next.entity = acacia_core::Entity::new(1, 1);
            next.view_index = 1;
            entries.entries.push(next);
        },
    );
    assert_pixel(&pixels, [28, 28], [64, 64, 64, 255], 2);
    assert_pixel(&pixels, [20, 20], [0, 0, 0, 255], 1);
}

#[test]
fn a_fully_transparent_backdrop_filter_leaves_the_parent_pixels_unchanged() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut list = scene(&[]);
    backdrop(
        &mut list,
        UiLayerId::ROOT,
        vec![UiEffect::ColorMatrix(UiColorMatrix::opacity(0.0))],
    );
    let pixels = render(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm);
    assert_pixel(&pixels, [28, 28], [255, 0, 0, 255], 1);
}

#[test]
fn backdrop_blur_reads_neighboring_parent_pixels_before_its_own_clip() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut list = scene(&[]);
    list.rect_instances[0] =
        UiRectInstance::solid([16.0, 16.0], [12.0, 24.0], [1.0, 0.0, 0.0, 1.0]);
    backdrop(&mut list, UiLayerId::ROOT, vec![UiEffect::Blur(2.0)]);
    rect(&mut list, [24.0, 24.0], [0.0, 1.0, 0.0, 1.0]);
    let pixels = render(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm);
    let blurred = super::pixel(&pixels, [30, 28]);
    assert!(blurred[0] > 0 && blurred[0] < 100, "{blurred:?}");
    assert_pixel(&pixels, [25, 25], [0, 255, 0, 255], 1);
    assert_pixel(&pixels, [40, 28], [0, 0, 0, 255], 1);
}

#[test]
fn backdrop_visibility_blends_the_filtered_image_with_its_parent() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut list = scene(&[]);
    let layer = backdrop(
        &mut list,
        UiLayerId::ROOT,
        vec![UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5))],
    );
    list.layers.set_chain(
        layer,
        vec![
            UiEffect::Backdrop,
            UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5)),
            UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5)),
        ],
    );
    let pixels = render(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm);
    assert_pixel(&pixels, [28, 28], [192, 0, 0, 255], 2);
}

// The planner is what everything else about an isolated layer agrees through:
// the buffer its view matrices come out of, the pass it is drawn in, and the
// composite that puts it back. These pin what it decides -- which layers get a
// surface, how large, out of which slots -- and what happens to the ones it
// turns down.

use super::*;

use crate::UiPixelGrid;
use crate::batch::{BatchKind, UiBatch};
use crate::clip::ClipId;
use crate::instance::{UiBlurAxis, UiCompositeUniform, UiImageSampler, UiImageSource};
use crate::layer::{UiBlendMode, UiColorMatrix, UiEffect, UiEffectPass, UiMaskMode};

fn batch(view_slot: u32) -> UiBatch {
    UiBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: UiImageSampler::default(),
        transform: None,
        view_slot,
    }
}

fn canvas(batch_start: usize, batch_count: usize) -> UiCanvasDrawEntry {
    UiCanvasDrawEntry {
        entity: acacia_core::Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        view_index: 0,
        view_count: 1,
        layout_size: [800.0, 600.0],
        screen_rect: None,
        pixels_per_unit: 1.0,
        world_size: [0.0, 0.0],
        depth_test: false,
        face_camera: false,
        batch_start,
        batch_count,
    }
}

/// A draw list of `count` plain batches, with the tree left to the caller.
fn draw_list(count: usize) -> UiDrawList {
    let mut list = UiDrawList::new();
    list.batches = (0..count).map(|_| batch(0)).collect();
    list
}

#[test]
fn empty_layers_keep_their_entry_when_same_entity_text_sorts_first() {
    let mut list = draw_list(1);
    let owner = canvas(0, 0);
    let mut text = owner.clone();
    text.view_index = 1;
    text.batch_count = 1;
    text.layout_size = [16.0; 2];
    let root = list.layers.open(UiLayerId::ROOT, 0, 0.0);
    list.layers.set_canvas(root, owner.id());
    let child = list.layers.open(root, 0, 0.0);
    list.layers.grow(child, [0.0, 0.0, 48.0, 48.0]);
    list.layers.close(child, 0);
    list.layers.close(root, 0);

    let plans = ui_layer_plans(
        &list,
        &[
            (text.clone(), UiPixelGrid::CANVAS),
            (owner.clone(), UiPixelGrid::CANVAS),
        ],
        2,
        8192,
    );
    assert_eq!(plans.len(), 2);
    assert!(plans.iter().all(|plan| plan.canvas == owner.id()));
    assert!(
        plans
            .iter()
            .all(|plan| plan.bounds == [0.0, 0.0, 48.0, 48.0])
    );
    assert_eq!(
        ui_canvas_steps(&list.layers, &plans, 0..1, text.id()),
        vec![UiLayerStep::Batches(0..1)],
    );
    assert_eq!(
        ui_canvas_steps(&list.layers, &plans, 0..0, owner.id()),
        vec![UiLayerStep::Composite(root)],
    );
}

#[test]
fn a_layer_is_planned_at_the_size_its_effect_asks_for() {
    let mut list = draw_list(6);
    let layer = list.layers.open(UiLayerId::ROOT, 1, 4.0);
    list.layers.set_chain(layer, Vec::new());
    list.layers.grow(layer, [100.0, 50.0, 30.0, 20.0]);
    list.layers.close(layer, 4);

    let plans = ui_layer_plans(&list, &[(canvas(0, 6), UiPixelGrid::CANVAS)], 3, 8192);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].layer, layer);
    assert_eq!(plans[0].parent, UiLayerId::ROOT);
    assert_eq!(
        plans[0].bounds,
        [96.0, 46.0, 38.0, 28.0],
        "the reach the effect declared is already in the bounds"
    );
    assert_eq!(plans[0].content, (38, 28));
    assert_eq!(plans[0].surface, (64, 64));
    assert_eq!(
        (plans[0].view_base, plans[0].view_count),
        (3, 1),
        "the layer's slots start after every slot the canvases named"
    );
    assert_eq!(ui_layer_view_end(&plans, 3), 4);
}

#[test]
fn a_layer_owns_a_slot_for_every_view_its_batches_name() {
    let mut list = draw_list(6);
    list.batches[2].view_slot = 1;
    list.batches[3].view_slot = 3;
    let layer = list.layers.open(UiLayerId::ROOT, 1, 0.0);
    list.layers.grow(layer, [0.0, 0.0, 10.0, 10.0]);
    list.layers.close(layer, 5);

    let plans = ui_layer_plans(&list, &[(canvas(0, 6), UiPixelGrid::CANVAS)], 4, 8192);
    assert_eq!(
        (plans[0].view_base, plans[0].view_count),
        (4, 4),
        "slot zero is the layer's own projection and the transforms follow it"
    );
}

#[test]
fn two_layers_are_given_slots_of_their_own() {
    let mut list = draw_list(8);
    let first = list.layers.open(UiLayerId::ROOT, 0, 0.0);
    list.layers.grow(first, [0.0, 0.0, 10.0, 10.0]);
    list.layers.close(first, 2);
    let second = list.layers.open(UiLayerId::ROOT, 4, 0.0);
    list.layers.grow(second, [0.0, 0.0, 10.0, 10.0]);
    list.layers.close(second, 6);

    let plans = ui_layer_plans(&list, &[(canvas(0, 8), UiPixelGrid::CANVAS)], 2, 8192);
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0].view_base, 2);
    assert_eq!(plans[1].view_base, 3);
    assert_eq!(ui_layer_view_end(&plans, 2), 4);
}

#[test]
fn a_layer_that_drew_nothing_is_not_planned() {
    let mut list = draw_list(4);
    let empty = list.layers.open(UiLayerId::ROOT, 2, 0.0);
    list.layers.close(empty, 2);
    let unbounded = list.layers.open(UiLayerId::ROOT, 2, 0.0);
    list.layers.close(unbounded, 3);

    assert!(ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192).is_empty());
}

#[test]
fn a_layer_no_canvas_in_the_list_holds_is_not_planned() {
    let mut list = draw_list(8);
    let layer = list.layers.open(UiLayerId::ROOT, 5, 0.0);
    list.layers.grow(layer, [0.0, 0.0, 10.0, 10.0]);
    list.layers.close(layer, 7);

    assert!(
        ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192).is_empty(),
        "the canvas that holds it is drawn by some other feature"
    );
}

#[test]
fn a_nested_layer_is_planned_after_the_one_that_composites_it() {
    let mut list = draw_list(8);
    let outer = list.layers.open(UiLayerId::ROOT, 1, 0.0);
    let inner = list.layers.open(outer, 3, 0.0);
    list.layers.grow(inner, [10.0, 10.0, 20.0, 20.0]);
    list.layers.close(inner, 5);
    list.layers.close(outer, 7);

    let plans = ui_layer_plans(&list, &[(canvas(0, 8), UiPixelGrid::CANVAS)], 0, 8192);
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0].layer, outer);
    assert_eq!(plans[1].layer, inner);
    assert_eq!(plans[1].parent, outer);
    assert!(
        plans[1].view_base > plans[0].view_base,
        "a layer's slots never overlap the one that composites it"
    );
}

#[test]
fn a_canvas_composites_what_was_planned_and_draws_what_was_not() {
    let mut list = draw_list(8);
    let planned = list.layers.open(UiLayerId::ROOT, 1, 0.0);
    list.layers.grow(planned, [0.0, 0.0, 10.0, 10.0]);
    list.layers.close(planned, 3);
    let skipped = list.layers.open(UiLayerId::ROOT, 4, 0.0);
    list.layers.close(skipped, 6);

    let plans = ui_layer_plans(&list, &[(canvas(0, 8), UiPixelGrid::CANVAS)], 0, 8192);
    assert_eq!(plans.len(), 1);
    assert_eq!(
        ui_canvas_steps(&list.layers, &plans, 0..8, canvas(0, 0).id()),
        vec![
            UiLayerStep::Batches(0..1),
            UiLayerStep::Composite(planned),
            UiLayerStep::Batches(3..8),
        ],
        "the unplanned layer's batches are drawn in the run they were cut out of"
    );
}

#[test]
fn an_unplanned_layer_inside_a_planned_one_is_drawn_in_place() {
    let mut list = draw_list(8);
    let outer = list.layers.open(UiLayerId::ROOT, 1, 0.0);
    let inner = list.layers.open(outer, 3, 0.0);
    list.layers.close(inner, 5);
    list.layers.grow(outer, [0.0, 0.0, 10.0, 10.0]);
    list.layers.close(outer, 7);

    let plans = ui_layer_plans(&list, &[(canvas(0, 8), UiPixelGrid::CANVAS)], 0, 8192);
    assert_eq!(plans.len(), 1, "the inner layer covered nothing");
    assert_eq!(
        ui_layer_steps(&list.layers, &plans, outer),
        vec![UiLayerStep::Batches(1..7)],
        "what the inner layer held is drawn where it sat, in one run"
    );
    assert_eq!(ui_layer_plan(&plans, inner), None);
    assert_eq!(ui_layer_plan(&plans, outer).map(|(slot, _)| slot), Some(0));
}

#[test]
fn a_layers_projection_puts_its_bounds_in_the_corner_of_its_surface() {
    let mut list = draw_list(4);
    let layer = list.layers.open(UiLayerId::ROOT, 0, 0.0);
    list.layers.grow(layer, [100.0, 50.0, 40.0, 30.0]);
    list.layers.close(layer, 4);
    let plans = ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192);
    let view = plans[0].view_matrix();

    let project = |x: f32, y: f32| {
        (
            view[0] * x + view[4] * y + view[12],
            view[1] * x + view[5] * y + view[13],
        )
    };
    let (left, top) = project(100.0, 50.0);
    assert!(
        (left + 1.0).abs() < 1e-5 && (top - 1.0).abs() < 1e-5,
        "the layer's own origin is the top left of the surface, got {left} {top}"
    );
    let (right, bottom) = project(100.0 + 64.0, 50.0 + 64.0);
    assert!(
        (right - 1.0).abs() < 1e-5 && (bottom + 1.0).abs() < 1e-5,
        "one surface across is the far corner, got {right} {bottom}"
    );
    assert_eq!(plans[0].surface_rect(), [0, 0, 64, 64]);
}

#[test]
fn a_composite_samples_only_the_corner_the_layer_drew_into() {
    let plain = UiLayerComposite::default();
    let uniform = UiCompositeUniform::new(
        [0.0; 16],
        [10.0, 20.0, 40.0, 30.0],
        (40, 30),
        (64, 64),
        &plain,
    );
    assert_eq!(uniform.dest, [10.0, 20.0, 40.0, 30.0]);
    assert_eq!(uniform.uv, [0.0, 0.0, 40.0 / 64.0, 30.0 / 64.0]);

    let full = UiCompositeUniform::new([0.0; 16], [0.0; 4], (64, 64), (64, 64), &plain);
    assert_eq!(full.uv, [0.0, 0.0, 1.0, 1.0]);
}

#[test]
fn a_masked_layer_carries_its_mask_as_far_as_the_composite() {
    let mut list = draw_list(4);
    let layer = list.layers.open(UiLayerId::ROOT, 0, 0.0);
    list.layers.set_chain(
        layer,
        vec![UiEffect::Mask {
            source: UiImageSource::Asset("mask.png".to_string()),
            mode: UiMaskMode::Luminance,
        }],
    );
    list.layers.grow(layer, [0.0, 0.0, 40.0, 30.0]);
    list.layers.close(layer, 4);
    let plans = ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192);

    assert!(
        plans[0].passes.is_empty(),
        "a mask is applied where the layer was going back anyway"
    );
    let uniform = UiCompositeUniform::new(
        [0.0; 16],
        plans[0].bounds,
        plans[0].content,
        plans[0].surface,
        &plans[0].composite,
    );
    assert_eq!(uniform.params[1], 2.0, "read by luminance");
}

#[test]
fn a_filtered_layer_reserves_ordered_passes_before_its_final_composite() {
    let mut list = draw_list(4);
    let layer = list.layers.open(UiLayerId::ROOT, 0, 6.0);
    list.layers.set_chain(
        layer,
        vec![
            UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5)),
            UiEffect::Blur(2.0),
        ],
    );
    list.layers.grow(layer, [0.0, 0.0, 40.0, 30.0]);
    list.layers.close(layer, 4);
    let plans = ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192);

    assert_eq!(plans[0].composite.alpha, 1.0);
    assert_eq!(plans[0].passes.len(), 3);
    assert_eq!(plans[0].uniform_base, 0);
    let uniform = UiCompositeUniform::new(
        [0.0; 16],
        plans[0].bounds,
        plans[0].content,
        plans[0].surface,
        &plans[0].composite,
    );
    assert_eq!(uniform.params[0], 1.0);
    assert_eq!(uniform.params[1], 0.0, "nothing masks it");
    assert_eq!(uniform.blur, [0.0; 4], "the blur is the passes before it");
}

/// A chain that ends in a colour step hands that step to the composite, which
/// samples the surface once whatever it does, so it costs no pass of its own.
#[test]
fn a_trailing_colour_step_is_applied_by_the_composite() {
    let mut list = draw_list(4);
    let layer = list.layers.open(UiLayerId::ROOT, 0, 6.0);
    let mask = UiEffect::Mask {
        source: UiImageSource::Asset("mask.png".to_string()),
        mode: UiMaskMode::Alpha,
    };
    list.layers.set_chain(
        layer,
        vec![
            UiEffect::Blur(2.0),
            UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5)),
            mask,
        ],
    );
    list.layers.grow(layer, [0.0, 0.0, 40.0, 30.0]);
    list.layers.close(layer, 4);
    let plans = ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192);

    assert_eq!(
        plans[0].passes.len(),
        3,
        "two blur halves, then the opacity"
    );
    assert!(matches!(&plans[0].passes[2], UiEffectPass::Color(color) if color.alpha == 0.5));
    assert_eq!(
        plans[0].composite.mask_mode(),
        1.0,
        "the mask is the composite"
    );
    assert_eq!(plans[0].uniform_count(), 4);
}

/// A backdrop is where the chain starts, not a pass over it: it takes the one
/// extra slot the capture of what lies behind needs.
#[test]
fn a_backdrop_chain_starts_from_what_lies_behind() {
    let mut list = draw_list(4);
    let layer = list.layers.open(UiLayerId::ROOT, 2, 0.0);
    list.layers.set_chain(
        layer,
        vec![
            UiEffect::Backdrop,
            UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5)),
        ],
    );
    list.layers.grow(layer, [0.0, 0.0, 40.0, 30.0]);
    list.layers.close(layer, 4);
    let plans = ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192);

    assert!(plans[0].backdrop);
    assert!(plans[0].passes.is_empty());
    assert_eq!(plans[0].composite.color[0][0], 0.5);
    assert_eq!(plans[0].uniform_count(), 2, "the composite and the capture");
}

#[test]
fn a_blur_steps_a_texel_at_a_time_until_that_would_take_too_many_steps() {
    let near = UiCompositeUniform::blur((40, 30), (64, 64), UiBlurAxis::Across, 3.0);
    assert_eq!(near.uv, [0.0, 0.0, 40.0 / 64.0, 30.0 / 64.0]);
    assert_eq!(
        near.blur,
        [1.0 / 64.0, 0.0, 3.0, 9.0],
        "one texel a step, three deviations of reach"
    );

    // Ten times the deviation over ten times the step, which is the same
    // Gaussian read at a coarser spacing rather than a longer loop.
    let far = UiCompositeUniform::blur((300, 200), (512, 256), UiBlurAxis::Down, 100.0);
    assert_eq!(far.blur, [0.0, 10.0 / 256.0, 10.0, 30.0]);
}

#[test]
fn surfaces_follow_the_device_limit_without_dropping_nested_effects() {
    let mut list = draw_list(1);
    let outer = list.layers.open(UiLayerId::ROOT, 0, 0.0);
    let inner = list.layers.open(outer, 0, 3.0);
    list.layers.set_chain(inner, vec![UiEffect::Blur(1.0)]);
    list.layers.grow(inner, [0.0, 0.0, 3.0e38, 3.0e38]);
    list.layers.close(inner, 1);
    list.layers.close(outer, 1);
    let plans = ui_layer_plans(&list, &[(canvas(0, 1), UiPixelGrid::CANVAS)], 0, 127);
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[1].passes.len(), 2);
    for plan in &plans {
        assert!(plan.surface.0 <= 127 && plan.surface.1 <= 127);
        assert!(
            plan.raster_scale
                .iter()
                .all(|scale| *scale > 0.0 && *scale < 1.0)
        );
        assert!(plan.view_matrix().iter().all(|value| value.is_finite()));
    }
    assert_eq!(
        ui_canvas_steps(&list.layers, &plans, 0..1, canvas(0, 0).id()),
        vec![UiLayerStep::Composite(outer)]
    );
}

#[test]
fn a_capable_device_can_allocate_a_surface_above_8192() {
    let mut list = draw_list(1);
    let layer = list.layers.open(UiLayerId::ROOT, 0, 0.0);
    list.layers.grow(layer, [0.0, 0.0, 9000.0, 4.0]);
    list.layers.close(layer, 1);
    let mut entry = canvas(0, 1);
    entry.layout_size = [10000.0, 600.0];
    let plans = ui_layer_plans(&list, &[(entry, UiPixelGrid::CANVAS)], 0, 16384);
    assert_eq!(plans[0].surface, (9024, 64));
    assert_eq!(plans[0].raster_scale, [1.0; 2]);
}

#[test]
fn a_layer_is_drawn_on_the_pixels_it_composites_onto() {
    let mut list = draw_list(1);
    let outer = list.layers.open(UiLayerId::ROOT, 0, 0.0);
    let inner = list.layers.open(outer, 0, 0.0);
    list.layers.grow(inner, [11.0, 6.0, 2.0, 2.0]);
    list.layers.close(inner, 1);
    list.layers.grow(outer, [10.25, 5.0, 4.0, 4.0]);
    list.layers.close(outer, 1);
    // A canvas drawn at two pixels a unit into a rectangle at [8, 4].
    let rectangle = UiPixelGrid {
        scale: [2.0; 2],
        offset: [8.0, 4.0],
    };
    let plans = ui_layer_plans(&list, &[(canvas(0, 1), rectangle)], 0, 8192);
    assert_eq!(plans.len(), 2);
    assert_eq!(
        plans[0].bounds,
        [10.0, 5.0, 4.5, 4.0],
        "widened out to the pixels [28, 37) by [14, 22) it composites onto"
    );
    assert_eq!(plans[0].content, (9, 8));
    assert_eq!(plans[0].raster_scale, [2.0; 2]);
    assert_eq!(
        plans[0].surface_grid(),
        UiPixelGrid {
            scale: [2.0; 2],
            offset: [-20.0, -10.0],
        }
    );
    assert_eq!(
        (plans[1].bounds, plans[1].content, plans[1].raster_scale),
        ([11.0, 6.0, 2.0, 2.0], (4, 4), [2.0; 2]),
        "a nested layer is drawn on the pixels of the surface it sits in"
    );
}

#[test]
fn surface_padding_cannot_overflow_before_limit_checks() {
    assert_eq!(
        padded_surface_size(u32::MAX, u32::MAX - 10),
        (u32::MAX, u32::MAX)
    );
    assert_eq!(padded_surface_size(0, 1), (64, 64));
}

/// A blend that reads its backdrop is composited against a copy of what lies
/// behind the layer, drawn as a backdrop's surface is: from the paint before
/// the layer as well as the layer's own, and with the one slot the capture
/// takes. A blend the GPU's blend state computes needs neither.
#[test]
fn a_blend_that_reads_its_backdrop_draws_what_lies_behind_as_well() {
    let plan = |mode| {
        let mut list = draw_list(4);
        list.batches[0] = batch(3);
        let layer = list.layers.open(UiLayerId::ROOT, 2, 0.0);
        list.layers.set_chain(layer, vec![UiEffect::Blend(mode)]);
        list.layers.grow(layer, [0.0, 0.0, 40.0, 30.0]);
        list.layers.close(layer, 4);
        ui_layer_plans(&list, &[(canvas(0, 4), UiPixelGrid::CANVAS)], 0, 8192).remove(0)
    };

    let overlay = plan(UiBlendMode::Overlay);
    assert!(
        !overlay.backdrop,
        "the layer's own surface is still its own"
    );
    assert!(overlay.draws_behind());
    assert_eq!(overlay.composite.blend, UiBlendMode::Overlay);
    assert_eq!(overlay.uniform_count(), 2, "the composite and the capture");
    assert_eq!(
        overlay.view_count, 4,
        "the views of the paint behind the layer, which the copy draws"
    );

    let multiply = plan(UiBlendMode::Multiply);
    assert!(!multiply.draws_behind());
    assert_eq!(multiply.composite.blend, UiBlendMode::Multiply);
    assert_eq!(multiply.uniform_count(), 1);
    assert_eq!(multiply.view_count, 1);
}

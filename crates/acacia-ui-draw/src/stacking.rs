//! CSS stacking contexts, Appendix E 7-step paint order, and group opacity /
//! backdrop-root layer isolation.

use std::collections::HashMap;

use acacia_ui_mount::canvas_state::{InlineLayoutState, TextMeasureKey};
use acacia_ui_mount::geometry_cache::{GeometryCache, NodeGeometry};
use acacia_ui_mount::mounted::MountedDom;
use acacia_ui_mount::mounted::generated::GeneratedBoxes;
use acacia_ui_mount::systems::coordinates::ChildSpace;
use acacia_ui_mount::systems::geometry::boxes::{containing_block_width, generated_containing_block_width};
use acacia_ui_mount::systems::geometry::stacking::{
    BlockEntry, FloatEntry, GeneratedBoxPlacement, InlineEntry, NodePlacement, PaintScope, StackingChildContent,
    StackingContextPlan, StackingSources, Step6Entry, collect_stacking_context, effective_opacity, is_backdrop_root,
    subtree_reads_backdrop,
};
use acacia_ui_paint::{UIColorMatrix, UIEffect};
use acacia_ui_style::{BackgroundImage, ComputedStyle, Display, Visibility};
use acacia_ui_text::{ShapedText, TextFieldState};

use super::builder::DrawListBuilder;
use super::cache::{
    mask_gradient_tile_size, mask_placement, material_effect, paint_backdrop, prepare_node_geometry, subtree_effects,
};
use super::generated_text::paint_generated_box;
use super::geometry::{replay_box_surfaces_with_style, replay_box_text_with_opacity, replay_outline_with_opacity};

pub(super) struct PaintContext<'a, 's> {
    pub view: MountedDom<'a>,
    pub layout_tree: &'a LayoutTree,
    pub inline_layout: &'a InlineLayoutState,
    pub shaped_text: &'a HashMap<u32, ShapedText>,
    pub shaped_text_keys: &'a HashMap<u32, TextMeasureKey>,
    pub cache: &'a mut GeometryCache,
    pub compositor_opacity: &'a HashMap<u32, f32>,
    pub focused_node: Option<u32>,
    pub focused_field: Option<&'a TextFieldState>,
    pub caret_shown: bool,
    pub generated: &'a GeneratedBoxes,
    pub mounts: &'a mut super::mount::Mounts<'s>,
}

use acacia_ui_layout::LayoutTree;

/// Paint a tree rooted at `root` in CSS 2.1 Appendix E 7-step order.
pub(super) fn paint_root_stacking_context(
    ctx: &mut PaintContext<'_, '_>,
    root: u32,
    space: ChildSpace,
    builder: &mut DrawListBuilder,
) {
    let Some(plan) = collect_stacking_context(
        StackingSources {
            tree: ctx.view,
            layout_tree: ctx.layout_tree,
            inline_layout: ctx.inline_layout,
            generated: Some(ctx.generated),
            compositor_opacity: Some(ctx.compositor_opacity),
        },
        root,
        space,
        true,
    ) else {
        return;
    };
    prepare_stacking_cache(ctx, &plan);
    paint_stacking_context(ctx, &plan, builder);
}

fn prepare_stacking_cache(ctx: &mut PaintContext<'_, '_>, plan: &StackingContextPlan) {
    prepare_scope_cache(ctx, &plan.scope);
    for neg in &plan.neg_stacking {
        if let StackingChildContent::Element(sub) = &neg.content {
            prepare_stacking_cache(ctx, sub);
        }
    }
    for pos in &plan.pos_stacking {
        if let StackingChildContent::Element(sub) = &pos.content {
            prepare_stacking_cache(ctx, sub);
        }
    }
}

fn prepare_scope_cache(ctx: &mut PaintContext<'_, '_>, scope: &PaintScope) {
    prepare_placement_cache(ctx, &scope.root);
    for block in &scope.blocks {
        if let BlockEntry::Element(el) = block {
            prepare_placement_cache(ctx, el);
        }
    }
    for float_entry in &scope.floats {
        if let FloatEntry::Element(float_scope) = float_entry {
            prepare_scope_cache(ctx, float_scope);
        }
    }
    for inline in &scope.inlines {
        prepare_inline_cache(ctx, inline);
    }
    for item in &scope.step6 {
        match item {
            Step6Entry::Positioned(sub) => prepare_scope_cache(ctx, sub),
            Step6Entry::StackingContext(sub) => prepare_stacking_cache(ctx, sub),
            Step6Entry::Generated(_) => {}
        }
    }
}

fn prepare_inline_cache(ctx: &mut PaintContext<'_, '_>, entry: &InlineEntry) {
    match entry {
        InlineEntry::OwnerDirectText(_) | InlineEntry::Generated(_) => {}
        InlineEntry::TextNode(el) => prepare_placement_cache(ctx, el),
        InlineEntry::InlineElement { node, children } => {
            prepare_placement_cache(ctx, node);
            for child in children {
                prepare_inline_cache(ctx, child);
            }
        }
        InlineEntry::AtomicInline(sub) => prepare_scope_cache(ctx, sub),
    }
}

fn prepare_placement_cache(ctx: &mut PaintContext<'_, '_>, placement: &NodePlacement) {
    let idx = placement.idx;
    if is_suppressed_text_child(ctx.view, idx) {
        return;
    }
    let style = ctx.view.style(idx);
    let hidden = style.visibility != Visibility::Visible;
    let promoted = ctx.compositor_opacity.get(&idx).copied();
    let has_material = !hidden
        && material_effect(
            ctx.view,
            idx,
            style,
            placement.coordinates.canvas_border_box(),
            promoted.unwrap_or(style.opacity),
        )
        .is_some();
    prepare_node_geometry(
        ctx,
        idx,
        placement.coordinates.border_box,
        has_material,
        promoted,
        hidden,
    );
}

fn is_suppressed_text_child(view: MountedDom<'_>, idx: u32) -> bool {
    let node = view.node(idx);
    node.is_text()
        && node
            .parent
            .is_some_and(|parent| acacia_ui_mount::systems::controls::is_text_input(view, parent))
}

fn has_overlapping_primitives(view: MountedDom<'_>, idx: u32, geo: &NodeGeometry, style: &ComputedStyle) -> bool {
    let has_bg_fill = style.background_color.a > 0.0 && !geo.rects.is_empty();
    let has_border = !geo.rects.is_empty() && (!has_bg_fill || geo.rects.len() > 1);
    let multi_vector = view.live_node(idx).is_some_and(|live| {
        live.state()
            .vector_image
            .as_deref()
            .is_some_and(|img| img.drawing.as_deref().is_some_and(|d| d.shapes.len() > 1))
            || live.state().draw_list.as_deref().is_some_and(|dl| dl.items.len() > 1)
    }) || (matches!(view.node(idx).tag.as_str(), "path" | "circle" | "line" | "rect")
        && style.fill.resolve(style.color).a > 0.0
        && style.stroke.resolve(style.color).a > 0.0
        && super::path::effective_stroke_width(view, idx).is_ok_and(|w| w > 0.0));
    let vector_layers = if geo.path_vertices.is_empty() {
        0
    } else {
        1 + usize::from(multi_vector)
    };
    let text_layers = usize::from(!geo.text.is_empty())
        + usize::from(!geo.text_effects.is_empty())
        + usize::from(!geo.over_text_rects.is_empty());
    let layer_count = geo.shadows.len()
        + usize::from(has_bg_fill)
        + usize::from(has_border)
        + geo.gradients.len()
        + geo.images.len()
        + geo.background_layers.len()
        + usize::from(!geo.nine_slices.is_empty())
        + usize::from(!geo.outline_rects.is_empty())
        + usize::from(!geo.control_rects.is_empty())
        + geo.control_parts.len()
        + vector_layers
        + text_layers;
    layer_count > 1
}

fn scope_has_children(view: MountedDom<'_>, plan: &StackingContextPlan) -> bool {
    !plan.neg_stacking.is_empty()
        || !plan.pos_stacking.is_empty()
        || !plan.scope.blocks.is_empty()
        || !plan.scope.floats.is_empty()
        || !plan.scope.step6.is_empty()
        || plan.scope.inlines.iter().any(|entry| match entry {
            InlineEntry::OwnerDirectText(_) => false,
            InlineEntry::TextNode(el) => !is_suppressed_text_child(view, el.idx),
            InlineEntry::InlineElement { .. } | InlineEntry::AtomicInline(_) | InlineEntry::Generated(_) => true,
        })
}

fn push_opacity_before_blend(chain: &mut Vec<UIEffect>, opacity: f32) {
    let effect = UIEffect::ColorMatrix(UIColorMatrix::opacity(opacity.clamp(0.0, 1.0)));
    if let Some(pos) = chain.iter().position(|e| matches!(e, UIEffect::Blend(_))) {
        chain.insert(pos, effect);
    } else {
        chain.push(effect);
    }
}

fn grow_placement_layers(
    ctx: &PaintContext<'_, '_>,
    placement: &NodePlacement,
    hidden: bool,
    builder: &mut DrawListBuilder,
) {
    builder.grow_layers(placement.coordinates.canvas_border_box());
    if !hidden
        && let Some(bounds) = ctx
            .cache
            .get(placement.idx)
            .and_then(|geo| super::path::bounds(&geo.path_vertices))
    {
        builder.grow_layers(placement.coordinates.transform.map_rect(bounds));
    }
}

fn paint_stacking_context(ctx: &mut PaintContext<'_, '_>, plan: &StackingContextPlan, builder: &mut DrawListBuilder) {
    builder.with_clips(&plan.parent_clips, |builder| {
        let sc_root = &plan.scope.root;
        let idx = sc_root.idx;
        if is_suppressed_text_child(ctx.view, idx) {
            return;
        }
        let style = ctx.view.style(idx);
        let coordinates = sc_root.coordinates;
        let hidden = style.visibility != Visibility::Visible;
        let promoted = ctx.compositor_opacity.get(&idx).copied();
        let effective_op = effective_opacity(style, Some(ctx.compositor_opacity), idx);
        if effective_op <= 0.0 && promoted.is_none() {
            return;
        }

        let material = if hidden {
            None
        } else {
            material_effect(
                ctx.view,
                idx,
                style,
                coordinates.canvas_border_box(),
                promoted.unwrap_or(style.opacity),
            )
        };
        let has_material = material.is_some();

        if !hidden {
            paint_backdrop(style, coordinates, promoted.unwrap_or(style.opacity), builder);
        }

        let cb_width = containing_block_width(ctx.view, ctx.layout_tree, idx, coordinates.border_box.width);
        let mask_info = mask_placement(style, coordinates, cb_width, builder.base());
        let mask_gradient_size = mask_info.as_ref().map_or(
            [coordinates.border_box.width, coordinates.border_box.height],
            mask_gradient_tile_size,
        );
        let (reach, mut chain) = subtree_effects(style, mask_gradient_size, material);
        let has_children = scope_has_children(ctx.view, plan);
        let overlapping = !hidden
            && ctx
                .cache
                .get(idx)
                .is_some_and(|geo| has_overlapping_primitives(ctx.view, idx, geo, style));

        let effect_depends_on_alpha = chain.iter().any(|e| match e {
            UIEffect::DropShadow { .. } => true,
            UIEffect::ColorMatrix(matrix) => matrix.color != acacia_ui_paint::COLOR_IDENTITY,
            UIEffect::Blur(_)
            | UIEffect::Mask { .. }
            | UIEffect::Backdrop
            | UIEffect::Shader(_)
            | UIEffect::Blend(_) => false,
        });
        let needs_group_opacity = (style.opacity < 1.0 && (has_children || overlapping || effect_depends_on_alpha))
            || (promoted.is_some()
                && style.opacity >= 1.0
                && style.filter.is_none()
                && matches!(style.mask_image, BackgroundImage::None)
                && has_children);
        let (group_layer_opacity, sc_replay_opacity) = if has_material {
            (false, 1.0)
        } else if needs_group_opacity {
            push_opacity_before_blend(&mut chain, effective_op);
            (true, 1.0)
        } else if !has_children && !overlapping && !effect_depends_on_alpha {
            (false, effective_op)
        } else {
            (false, promoted.unwrap_or(1.0))
        };

        let needs_backdrop_root = chain.is_empty()
            && promoted.is_none()
            && !group_layer_opacity
            && is_backdrop_root(style, effective_op, has_material)
            && subtree_reads_backdrop(ctx.view, idx, Some(ctx.compositor_opacity));
        let isolated = !chain.is_empty() || promoted.is_some() || needs_backdrop_root;
        if isolated {
            let layer = builder.push_layer(reach, chain);
            if let Some(placement) = mask_info {
                builder.set_layer_mask_placement(layer, placement);
            }
        }

        builder.set_transform(coordinates.batch_transform());
        grow_placement_layers(ctx, sc_root, hidden, builder);

        let clip_path_pushed = plan.clip_path.is_some();
        if let Some(shape) = &plan.clip_path {
            builder.push_clip_shape(shape.clone());
        }

        // Step 1: stacking root's background, borders, shadows, replaced content.
        if !hidden && let Some(geo) = ctx.cache.get(idx) {
            replay_box_surfaces_with_style(
                geo,
                Some((style, &coordinates.border_box, coordinates.transform)),
                builder,
                sc_replay_opacity,
            );
        }

        // Step 2: negative z-index child stacking contexts.
        for neg in &plan.neg_stacking {
            match &neg.content {
                StackingChildContent::Element(sub) => paint_stacking_context(ctx, sub, builder),
                StackingChildContent::Generated(placed) => paint_generated_placement(ctx, placed, builder),
            }
        }

        // Steps 3..6 + scrollbars inside this stacking context.
        paint_scope_contents(ctx, &plan.scope, builder, sc_replay_opacity, false);

        // Step 7: positive z-index child stacking contexts.
        for pos in &plan.pos_stacking {
            match &pos.content {
                StackingChildContent::Element(sub) => paint_stacking_context(ctx, sub, builder),
                StackingChildContent::Generated(placed) => paint_generated_placement(ctx, placed, builder),
            }
        }

        // Step 10: outlines on top of borders & content, outside each box's own overflow clip.
        paint_scope_outlines(ctx, &plan.scope, builder, sc_replay_opacity);

        if clip_path_pushed {
            builder.pop_clip();
        }
        if isolated {
            builder.pop_layer();
        }
    });
}

fn paint_scope_contents(
    ctx: &mut PaintContext<'_, '_>,
    scope: &PaintScope,
    builder: &mut DrawListBuilder,
    root_opacity: f32,
    paint_root_box: bool,
) {
    if paint_root_box {
        paint_element_surfaces(ctx, &scope.root, builder, 1.0);
    }

    // Step 3: in-flow non-positioned blocks (surfaces only; direct text in Step 5).
    for block in &scope.blocks {
        match block {
            BlockEntry::Element(el) => paint_element_surfaces(ctx, el, builder, 1.0),
            BlockEntry::Generated(placed) => paint_generated_placement(ctx, placed, builder),
        }
    }

    // Step 4: non-positioned floats.
    for float_entry in &scope.floats {
        match float_entry {
            FloatEntry::Element(float_scope) => paint_scope_contents(ctx, float_scope, builder, 1.0, true),
            FloatEntry::Generated(placed) => paint_generated_placement(ctx, placed, builder),
        }
    }

    // Step 5: in-flow inline content, text, atomic inlines, and mounted sub-canvases.
    paint_inlines(ctx, &scope.inlines, builder, scope.root.idx, root_opacity);

    // Mounted sub-canvases attached to `scope.root` or in-flow blocks.
    paint_mounted_child_canvases(ctx, scope, builder);

    // Step 6: z-index auto positioned non-stacking & z-index 0 / non-positioned stacking contexts.
    for item in &scope.step6 {
        match item {
            Step6Entry::Positioned(sub) => paint_scope_contents(ctx, sub, builder, 1.0, true),
            Step6Entry::StackingContext(sub) => paint_stacking_context(ctx, sub, builder),
            Step6Entry::Generated(placed) => paint_generated_placement(ctx, placed, builder),
        }
    }

    // Scrollbars for containers in this scope (above scrolled content, under positive z-index).
    for block in &scope.blocks {
        if let BlockEntry::Element(el) = block {
            paint_placement_scrollbars(ctx, el, builder);
        }
    }
    paint_placement_scrollbars(ctx, &scope.root, builder);
}

fn paint_element_surfaces(
    ctx: &PaintContext<'_, '_>,
    placement: &NodePlacement,
    builder: &mut DrawListBuilder,
    opacity: f32,
) {
    let idx = placement.idx;
    if is_suppressed_text_child(ctx.view, idx) {
        return;
    }
    let style = ctx.view.style(idx);
    let hidden = style.visibility != Visibility::Visible;
    builder.with_clips(&placement.local_clips, |builder| {
        builder.set_transform(placement.coordinates.batch_transform());
        grow_placement_layers(ctx, placement, hidden, builder);
        if !hidden && let Some(geo) = ctx.cache.get(idx) {
            replay_box_surfaces_with_style(
                geo,
                Some((
                    style,
                    &placement.coordinates.border_box,
                    placement.coordinates.transform,
                )),
                builder,
                opacity,
            );
        }
    });
}

fn paint_inlines(
    ctx: &mut PaintContext<'_, '_>,
    inlines: &[InlineEntry],
    builder: &mut DrawListBuilder,
    scope_root_idx: u32,
    root_opacity: f32,
) {
    for entry in inlines {
        match entry {
            InlineEntry::OwnerDirectText(el) => {
                if is_suppressed_text_child(ctx.view, el.idx) {
                    continue;
                }
                let style = ctx.view.style(el.idx);
                if style.visibility != Visibility::Visible {
                    continue;
                }
                let op = if el.idx == scope_root_idx { root_opacity } else { 1.0 };
                if let Some(geo) = ctx.cache.get(el.idx) {
                    builder.with_clips(&el.content_clips, |builder| {
                        builder.set_transform(el.coordinates.batch_transform());
                        replay_box_text_with_opacity(geo, builder, op);
                    });
                }
            }
            InlineEntry::TextNode(el) => {
                if is_suppressed_text_child(ctx.view, el.idx) {
                    continue;
                }
                let style = ctx.view.style(el.idx);
                let hidden = style.visibility != Visibility::Visible;
                builder.with_clips(&el.content_clips, |builder| {
                    builder.set_transform(el.coordinates.batch_transform());
                    grow_placement_layers(ctx, el, hidden, builder);
                    if !hidden && let Some(geo) = ctx.cache.get(el.idx) {
                        replay_box_surfaces_with_style(
                            geo,
                            Some((style, &el.coordinates.border_box, el.coordinates.transform)),
                            builder,
                            1.0,
                        );
                        replay_box_text_with_opacity(geo, builder, 1.0);
                    }
                });
            }
            InlineEntry::InlineElement { node, children } => {
                paint_element_surfaces(ctx, node, builder, 1.0);
                paint_inlines(ctx, children, builder, scope_root_idx, root_opacity);
                let style = ctx.view.style(node.idx);
                if style.visibility == Visibility::Visible
                    && let Some(geo) = ctx.cache.get(node.idx)
                {
                    builder.with_clips(&node.content_clips, |builder| {
                        builder.set_transform(node.coordinates.batch_transform());
                        replay_box_text_with_opacity(geo, builder, 1.0);
                    });
                }
                paint_placement_mount(ctx, node, builder);
            }
            InlineEntry::AtomicInline(sub) => paint_scope_contents(ctx, sub, builder, 1.0, true),
            InlineEntry::Generated(placed) => paint_generated_placement(ctx, placed, builder),
        }
    }
}

fn paint_generated_placement(
    ctx: &PaintContext<'_, '_>,
    placed: &GeneratedBoxPlacement,
    builder: &mut DrawListBuilder,
) {
    let Some(generated_box) = ctx.generated.get(placed.owner, placed.slot) else {
        return;
    };
    let style = &generated_box.computed_style;
    if style.display == Display::None || style.visibility != Visibility::Visible || style.opacity <= 0.0 {
        return;
    }
    builder.with_clips(&placed.clips, |builder| {
        let coordinates = placed.coordinates;
        paint_backdrop(style, coordinates, style.opacity, builder);
        let cb_width = generated_containing_block_width(
            ctx.view,
            ctx.layout_tree,
            placed.owner,
            style,
            coordinates.border_box.width,
        );
        let mask_info = mask_placement(style, coordinates, cb_width, builder.base());
        let mask_gradient_size = mask_info.as_ref().map_or(
            [coordinates.border_box.width, coordinates.border_box.height],
            mask_gradient_tile_size,
        );
        let (reach, mut chain) = subtree_effects(style, mask_gradient_size, None);
        let effect_depends_on_alpha = chain.iter().any(|e| match e {
            UIEffect::DropShadow { .. } => true,
            UIEffect::ColorMatrix(matrix) => matrix.color != acacia_ui_paint::COLOR_IDENTITY,
            UIEffect::Blur(_)
            | UIEffect::Mask { .. }
            | UIEffect::Backdrop
            | UIEffect::Shader(_)
            | UIEffect::Blend(_) => false,
        });
        let has_bg = style.background_color.a > 0.0
            || style
                .background_image
                .iter()
                .any(|img| !matches!(img, BackgroundImage::None));
        let needs_group_opacity =
            style.opacity < 1.0 && (generated_box.shaped.is_some() && has_bg || effect_depends_on_alpha);
        let replay_opacity = if needs_group_opacity {
            push_opacity_before_blend(&mut chain, style.opacity);
            1.0
        } else {
            style.opacity
        };
        let isolated = !chain.is_empty();
        if isolated {
            let layer = builder.push_layer(reach, chain);
            if let Some(placement) = mask_info {
                builder.set_layer_mask_placement(layer, placement);
            }
        }
        builder.set_transform(coordinates.batch_transform());
        let clip_path_pushed = placed.clip_path.is_some();
        if let Some(shape) = &placed.clip_path {
            builder.push_clip_shape(shape.clone());
        }
        paint_generated_box(
            ctx.view,
            ctx.generated,
            ctx.layout_tree,
            placed.owner,
            placed.slot,
            coordinates,
            replay_opacity,
            builder,
        );
        if clip_path_pushed {
            builder.pop_clip();
        }
        if isolated {
            builder.pop_layer();
        }
    });
}

fn is_dom_ancestor(view: MountedDom<'_>, ancestor: u32, mut node: u32) -> bool {
    while let Some(parent) = view.parent(node) {
        if parent == ancestor {
            return true;
        }
        node = parent;
    }
    false
}

fn paint_mounted_child_canvases(ctx: &mut PaintContext<'_, '_>, scope: &PaintScope, builder: &mut DrawListBuilder) {
    let mut deferred: Vec<&NodePlacement> = Vec::new();
    for block in &scope.blocks {
        let BlockEntry::Element(el) = block else {
            continue;
        };
        while let Some(top) = deferred.last() {
            if is_dom_ancestor(ctx.view, top.idx, el.idx) {
                break;
            }
            let finished = deferred.pop().expect("deferred stack is non-empty");
            paint_placement_mount(ctx, finished, builder);
        }
        deferred.push(el);
    }
    while let Some(finished) = deferred.pop() {
        paint_placement_mount(ctx, finished, builder);
    }
    paint_placement_mount(ctx, &scope.root, builder);
}

fn paint_placement_mount(ctx: &mut PaintContext<'_, '_>, placement: &NodePlacement, builder: &mut DrawListBuilder) {
    let idx = placement.idx;
    if ctx.view.style(idx).visibility != Visibility::Visible {
        return;
    }
    let taffy_node = ctx.view.live_node(idx).and_then(|live| live.state().taffy_node);
    builder.with_clips(&placement.content_clips, |builder| {
        builder.set_transform(placement.coordinates.batch_transform());
        super::mount::paint_at(
            ctx.mounts,
            idx,
            ctx.layout_tree,
            taffy_node,
            placement.coordinates,
            builder,
        );
    });
}

fn paint_placement_scrollbars(ctx: &PaintContext<'_, '_>, placement: &NodePlacement, builder: &mut DrawListBuilder) {
    let idx = placement.idx;
    if is_suppressed_text_child(ctx.view, idx) {
        return;
    }
    let layout = placement.coordinates.border_box;
    builder.with_clips(&placement.content_clips, |builder| {
        builder.set_transform(placement.coordinates.batch_transform());
        acacia_ui_mount::systems::scroll::bar::paint(
            acacia_ui_mount::systems::scroll::ScrollView {
                dom: ctx.view,
                layout_tree: ctx.layout_tree,
                inline_layout: ctx.inline_layout,
            },
            idx,
            [layout.x, layout.y, layout.width, layout.height],
            |part| match part {
                acacia_ui_mount::systems::scroll::bar::BarPaint::Rect(mut rect) => {
                    rect.color = acacia_ui_paint::linear_to_srgb(rect.color);
                    builder.push_rect(rect);
                }
                acacia_ui_mount::systems::scroll::bar::BarPaint::Path(vertex) => {
                    builder.push_linear_path_vertex(vertex);
                }
            },
        );
    });
}

fn paint_scope_outlines(
    ctx: &PaintContext<'_, '_>,
    scope: &PaintScope,
    builder: &mut DrawListBuilder,
    root_opacity: f32,
) {
    paint_placement_outline(ctx, &scope.root, builder, root_opacity);
    for block in &scope.blocks {
        if let BlockEntry::Element(el) = block {
            paint_placement_outline(ctx, el, builder, 1.0);
        }
    }
    for float_entry in &scope.floats {
        if let FloatEntry::Element(float_scope) = float_entry {
            paint_scope_outlines(ctx, float_scope, builder, 1.0);
        }
    }
    for inline in &scope.inlines {
        paint_inline_outlines(ctx, inline, builder);
    }
    for item in &scope.step6 {
        if let Step6Entry::Positioned(sub) = item {
            paint_scope_outlines(ctx, sub, builder, 1.0);
        }
    }
}

fn paint_inline_outlines(ctx: &PaintContext<'_, '_>, entry: &InlineEntry, builder: &mut DrawListBuilder) {
    match entry {
        InlineEntry::OwnerDirectText(_) | InlineEntry::TextNode(_) | InlineEntry::Generated(_) => {}
        InlineEntry::InlineElement { node, children } => {
            paint_placement_outline(ctx, node, builder, 1.0);
            for child in children {
                paint_inline_outlines(ctx, child, builder);
            }
        }
        InlineEntry::AtomicInline(sub) => paint_scope_outlines(ctx, sub, builder, 1.0),
    }
}

fn paint_placement_outline(
    ctx: &PaintContext<'_, '_>,
    placement: &NodePlacement,
    builder: &mut DrawListBuilder,
    opacity: f32,
) {
    let idx = placement.idx;
    if is_suppressed_text_child(ctx.view, idx) {
        return;
    }
    if ctx.view.style(idx).visibility != Visibility::Visible {
        return;
    }
    if let Some(geo) = ctx.cache.get(idx)
        && !geo.outline_rects.is_empty()
    {
        builder.with_clips(&placement.local_clips, |builder| {
            builder.set_transform(placement.coordinates.batch_transform());
            replay_outline_with_opacity(geo, builder, opacity);
        });
    }
}

use super::*;

use crate::systems::controls::field_scroll;
use crate::systems::coordinates::NodeCoordinates;

/// What the node at `idx` presents as its own content.
///
/// A package's attached surface outranks an authored `src`: the element was
/// given that surface at runtime precisely to stand in for whatever it was
/// authored with.
fn replaced_image<'a>(view: MountedDom<'a>, idx: u32) -> ReplacedImage<'a> {
    if let Some(source) = view.image_source(idx) {
        return ReplacedImage::Package(source, view.image_placement(idx));
    }
    if view.node(idx).tag != "img" {
        return ReplacedImage::None;
    }
    match view.value(idx, "src") {
        Some(src) => ReplacedImage::Asset(src),
        None => ReplacedImage::None,
    }
}

/// What masks the subtree of a box carrying `style`, when one was authored.
///
/// `match-source` is answered here rather than in the cascade because it is a
/// question about the source rather than about the declaration: every mask
/// this engine can name is a raster image, and CSS reads a raster image's
/// alpha. The key names the image exactly as a background image's does, so one
/// image used as both is resolved and uploaded once.
fn mask_effect(style: &ComputedStyle) -> Option<UiLayerEffect> {
    if style.mask_image.is_empty() {
        return None;
    }
    let mode = match style.mask_mode {
        MaskMode::Luminance => UiMaskMode::Luminance,
        MaskMode::Alpha | MaskMode::MatchSource => UiMaskMode::Alpha,
    };
    Some(UiLayerEffect::Mask {
        source: UiImageSource::Asset(style.mask_image.clone()),
        mode,
    })
}

/// What filters the subtree of a box carrying `style`, and how far outside its
/// own boxes the result reaches, when one was authored.
///
/// The reach is asked of the style crate rather than worked out here, because
/// how far a blur reads is a fact about the operation and not about the walk:
/// paint is handed the distance already, and carries the radius only to blur
/// by it.
fn filter_effect(style: &ComputedStyle) -> Option<(f32, UiLayerEffect)> {
    if style.filter.is_none() {
        return None;
    }
    let ops = style.filter.ops().iter().copied().map(paint_filter_op);
    Some((style.filter.reach(), UiLayerEffect::Filter(ops.collect())))
}

/// The same operation in paint's own vocabulary.
fn paint_filter_op(op: FilterOp) -> UiFilterOp {
    match op {
        FilterOp::Blur(radius) => UiFilterOp::Blur(radius),
        FilterOp::Brightness(amount) => UiFilterOp::Brightness(amount),
        FilterOp::Contrast(amount) => UiFilterOp::Contrast(amount),
        FilterOp::Grayscale(amount) => UiFilterOp::Grayscale(amount),
        FilterOp::Opacity(amount) => UiFilterOp::Opacity(amount),
        FilterOp::Saturate(amount) => UiFilterOp::Saturate(amount),
    }
}

fn paint_backdrop(
    style: &ComputedStyle,
    coordinates: NodeCoordinates,
    opacity: f32,
    builder: &mut DrawListBuilder,
) {
    if style.backdrop_filter.is_none() || opacity <= 0.0 {
        return;
    }
    let layout = coordinates.border_box;
    let border = [layout.x, layout.y, layout.width, layout.height];
    builder.set_transform(coordinates.batch_transform());
    builder.push_clip_shape(ClipShape::rounded_rect(
        border,
        super::geometry::constrained_corner_radii(style, layout.width, layout.height)
            .map(|radius| [radius; 2]),
    ));
    let shape = clip_path_shape(style, border);
    let shape_pushed = shape.is_some();
    if let Some(shape) = shape {
        builder.push_clip_shape(shape);
    }
    builder.push_layer(
        style.backdrop_filter.reach(),
        UiLayerEffect::Backdrop {
            filters: style
                .backdrop_filter
                .ops()
                .iter()
                .copied()
                .map(paint_filter_op)
                .collect(),
            opacity,
        },
    );
    builder.grow_layers(coordinates.canvas_border_box());
    builder.pop_layer();
    if shape_pushed {
        builder.pop_clip();
    }
    builder.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn emit_cached_node_geometry(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &crate::canvas_state::InlineLayoutState,
    shaped_text: &HashMap<u32, ShapedText>,
    idx: u32,
    absolute_layout: &acacia_ui_layout::LayoutResult,
    opacity: f32,
    text_color: Option<Color>,
    selected: Option<&SelectedRun>,
    scroll: f32,
) -> NodeGeometry {
    let node = view.node(idx);
    let replaced = replaced_image(view, idx);
    let positioned = if inline_layout.manages(idx) || inline_layout.contexts.contains_key(&idx) {
        TextPositioning::Positioned
    } else {
        TextPositioning::Flow
    };
    let fragments = inline_layout.fragments(idx);
    if node.is_element() && inline_layout.manages(idx) && !fragments.is_empty() {
        let mut geometry = NodeGeometry::default();
        for fragment in fragments {
            let fragment_layout = acacia_ui_layout::LayoutResult {
                x: absolute_layout.x + fragment.x,
                y: absolute_layout.y + fragment.y,
                width: fragment.width,
                height: fragment.height,
            };
            geometry.append(emit_node_geometry_with_opacity(
                view.style(idx),
                &fragment_layout,
                None,
                opacity,
                TextPositioning::Flow,
                None,
                replaced,
                None,
            ));
        }
        if let Some(shaped) = shaped_text.get(&idx) {
            super::geometry::append_shaped_text(
                &mut geometry,
                view.style(idx),
                absolute_layout,
                shaped,
                opacity,
                positioned,
                text_color.unwrap_or(view.style(idx).color),
                selected,
            );
        }
        geometry
    } else {
        let own_text = crate::systems::controls::is_text_input(view, idx)
            || crate::systems::controls::select::is_select(view, idx);
        let shaped = shaped_text.get(&idx);
        let mut geometry = emit_node_geometry_with_opacity(
            view.style(idx),
            absolute_layout,
            if own_text { None } else { shaped },
            opacity,
            positioned,
            text_color,
            replaced,
            selected,
        );
        super::path::append_path(&mut geometry, view, idx, absolute_layout, opacity);
        if let (true, Some(shaped), Some(node)) =
            (own_text, shaped, view.nodes[idx as usize].taffy_node)
        {
            let content =
                crate::systems::coordinates::content_rect(layout_tree, node, *absolute_layout);
            let content = field_scroll::scrolled(&content, scroll);
            super::geometry::append_shaped_text(
                &mut geometry,
                view.style(idx),
                &content,
                shaped,
                opacity,
                positioned,
                text_color.unwrap_or(view.style(idx).color),
                selected,
            );
        }
        geometry
    }
}

/// Walk the DOM tree depth-first, using the geometry cache for incremental
/// paint updates. Dirty nodes re-emit their geometry and update the cache;
/// clean nodes replay their cached instances directly.
///
/// Nodes with an active compositor-promoted opacity transition replay cached
/// geometry with the alpha channel multiplied by the compositor opacity value,
/// avoiding style resolution, layout, and tessellation.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_node_cached(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &crate::canvas_state::InlineLayoutState,
    shaped_text: &HashMap<u32, ShapedText>,
    shaped_text_keys: &HashMap<u32, TextMeasureKey>,
    cache: &mut GeometryCache,
    compositor_opacity: &HashMap<u32, f32>,
    focused_node: Option<u32>,
    focused_field: Option<&TextFieldState>,
    caret_shown: bool,
    generated: &GeneratedBoxes,
    idx: u32,
    space: ChildSpace,
    builder: &mut DrawListBuilder,
) {
    let node = view.node(idx);
    // The text a preedit stands over is not on screen at all: the field paints
    // the composed display in its place, so its own text child paints nothing.
    if node.is_text()
        && node
            .parent
            .is_some_and(|parent| crate::systems::controls::is_text_input(view, parent))
    {
        return;
    }
    let style = view.style(idx);
    let direct_text = view.dom.direct_text_nodes(idx).next();
    // A placeholder is derived display text shaped under the control's own node
    // index, so the node's shape paints muted while the hint is showing.
    let placeholder = crate::systems::controls::placeholder_display_text(view, idx);
    let placeholder_color = placeholder.map(|_| crate::systems::controls::placeholder_color(style));
    let field = focused_field.filter(|_| focused_node == Some(idx));
    let selection = field.map_or_else(TextSelection::default, |field| field.selection());
    let active_composition = field.and_then(TextFieldState::composition);
    // A text input's display text is derived rather than authored, so the shape
    // under its own index is the one it paints: the preedit, the value, or the
    // hint. A hint is displayed rather than held, so a field showing one
    // measures its caret against no text at all. Every other element paints the
    // text child it was authored with.
    let control_shape_node = if !crate::systems::controls::is_text_input(view, idx) {
        direct_text
    } else if placeholder.is_none() && shaped_text.contains_key(&idx) {
        Some(idx)
    } else {
        None
    };
    let control_shaped = control_shape_node.and_then(|text_node| shaped_text.get(&text_node));
    let control_text = control_shape_node
        .and_then(|text_node| shaped_text_keys.get(&text_node))
        .map_or("", |key| key.text.as_str());
    // A preedit displays in place of the range the field has selected, so the
    // offsets an input method reports inside it start where that range does.
    let composed_from = selection.range().start;
    let mut control_caret = active_composition.map_or_else(
        || selection.caret(),
        |active| active.display_caret(composed_from),
    );
    // The committed text a preedit stands over is not displayed at all, so a
    // composing field highlights the clause the input method has selected
    // inside its own preedit instead, and paints the composition's caret.
    let mut control_selection = match active_composition {
        Some(active) => active
            .display_clause(composed_from)
            .unwrap_or(control_caret..control_caret),
        None => selection.range(),
    };
    let mut composition_range =
        active_composition.map(|active| active.display_range(composed_from));
    if crate::systems::controls::field_variant::is_password(view, idx) {
        let committed = view.direct_text_content(idx).unwrap_or_default();
        let source = active_composition.map_or_else(
            || committed.clone(),
            |active| active.display_text(&committed, selection.range()),
        );
        let mapped = |offset| acacia_ui_text::masked_offset(&source, offset);
        control_caret = mapped(control_caret);
        control_selection = mapped(control_selection.start)..mapped(control_selection.end);
        composition_range = composition_range.map(|range| mapped(range.start)..mapped(range.end));
    }
    // A `::selection` rule that declared a colour makes the selected run a
    // second run of text with a colour of its own. A rule that declared none
    // leaves one run, because the selected glyphs are already the right
    // colour, and an unfocused field has no selection to draw at all.
    let selected_run = view.nodes[idx as usize]
        .selection_style
        .and_then(|fragment| fragment.color)
        .filter(|_| {
            crate::systems::controls::is_text_input(view, idx)
                && focused_node == Some(idx)
                && !control_selection.is_empty()
        })
        .map(|color| SelectedRun {
            range: control_selection.clone(),
            color,
        });
    let text_input_paint = crate::systems::controls::TextInputPaintState {
        shaped: control_shaped,
        text: control_text,
        focused: focused_node == Some(idx),
        caret: control_caret,
        caret_shown,
        selection: control_selection,
        composition_range,
    };

    if style.display == Display::None {
        return;
    }
    let Some(coordinates) =
        crate::systems::coordinates::node_coordinates(view, layout_tree, inline_layout, idx, space)
    else {
        return;
    };
    let absolute_layout = coordinates.border_box;

    // What the compositor is carrying for this node, if it is carrying
    // anything. Geometry is emitted opacity-neutral while it does, so the
    // interpolated value multiplies in on replay without re-emitting anything.
    let promoted = compositor_opacity.get(&idx).copied();
    // `visibility: hidden` keeps the box in the layout tree (unlike
    // `display: none`) but paints nothing. It still emits empty geometry when
    // dirty so the cache stays consistent, and the recursion below still runs
    // so a `visibility: visible` descendant reveals itself. Because visibility
    // inherits, an inheriting-hidden child also lands here and paints nothing,
    // giving CSS subtree-hiding for free.
    let hidden = style.visibility == Visibility::Hidden;
    if view.nodes[idx as usize]
        .dirty
        .intersects(DirtyFlags::PAINT_DIRTY)
    {
        let geometry = if hidden {
            NodeGeometry::default()
        } else {
            let emitted_at = promoted.map_or(style.opacity, |_| 1.0);
            let text_layout = view.nodes[idx as usize]
                .taffy_node
                .map_or(absolute_layout, |node| {
                    crate::systems::coordinates::content_rect(layout_tree, node, absolute_layout)
                });
            // A focused field scrolls its text, caret and selection together.
            let scroll = field_scroll::paint_scroll(view, idx, &text_layout, &text_input_paint);
            let mut geometry = emit_cached_node_geometry(
                view,
                layout_tree,
                inline_layout,
                shaped_text,
                idx,
                &absolute_layout,
                emitted_at,
                placeholder_color,
                selected_run.as_ref(),
                scroll,
            );
            crate::systems::controls::append_control_parts(
                &mut geometry,
                view,
                idx,
                &absolute_layout,
                &field_scroll::scrolled(&text_layout, scroll),
                text_input_paint,
                emitted_at,
            );
            crate::systems::controls::split::append(
                view,
                layout_tree,
                idx,
                absolute_layout,
                emitted_at,
                &mut geometry,
            );
            geometry
        };
        cache.insert(idx, geometry);
    }
    let painted = if hidden { None } else { cache.get(idx) };
    let opacity = promoted.unwrap_or(1.0);
    if !hidden {
        paint_backdrop(
            style,
            coordinates,
            promoted.unwrap_or(style.opacity),
            builder,
        );
    }

    // A node wants a layer when something belongs to its subtree as a whole
    // rather than to each box in it: a mask, a filter, or the value a promoted
    // node's compositor is carrying. Isolating it records where the subtree
    // drew and what composites it -- which is what something applying the
    // value once, instead of once per instance as the replay below still does,
    // has to be handed.
    //
    // A box asking for both gets one layer each, nested. CSS filters what the
    // box drew and masks the filtered result, so the filter is the inner layer
    // and resolves first, and the mask reads what it produced. Promotion adds
    // nothing beyond them: an effect layer is already the isolation a carried
    // opacity needs.
    let mut effects: Vec<(f32, UiLayerEffect)> = Vec::new();
    if let Some(mask) = mask_effect(style) {
        effects.push((0.0, mask));
    }
    if let Some(filter) = filter_effect(style) {
        effects.push(filter);
    }
    if effects.is_empty() && promoted.is_some() {
        effects.push((0.0, UiLayerEffect::None));
    }
    let opened = effects.len();
    for (reach, effect) in effects {
        builder.push_layer(reach, effect);
    }

    // Everything this node draws -- its outline, its own geometry and both
    // derived boxes -- is emitted in the space the node was laid out in, so
    // what maps that space into the canvas travels with the batch. Children
    // set their own before they draw, which is why it is set again below.
    let node_transform = coordinates.batch_transform();
    builder.set_transform(node_transform);

    // A clip path cuts the box itself and not only what is inside it, so it is
    // stated before the box paints anything -- its outline included.
    let border_box = [
        absolute_layout.x,
        absolute_layout.y,
        absolute_layout.width,
        absolute_layout.height,
    ];
    // What this box covers in canvas space, which is the space a layer's
    // surface is sized in. Every open layer grows to hold it, so an isolated
    // subtree comes to the union of the boxes it drew.
    builder.grow_layers(coordinates.canvas_border_box());

    if let Some(bounds) = painted.and_then(|geometry| super::path::bounds(&geometry.path_vertices))
    {
        builder.grow_layers(coordinates.transform.map_rect(bounds));
    }
    let shape = clip_path_shape(style, border_box);
    let shape_pushed = shape.is_some();
    if let Some(shape) = shape {
        builder.push_clip_shape(shape);
    }

    // An outline is drawn outside the box, so the box's own overflow never cuts
    // it: it is batched against whatever clipped the box itself, before the box
    // states the clip its content and its descendants paint under.
    if let Some(geometry) = painted {
        replay_outline_with_opacity(geometry, builder, opacity);
    }

    // Clip management always runs regardless of dirty state so that the clip
    // the children paint under stays correct. The rectangle comes from the used
    // overflow of both axes, so a box that clips one axis alone leaves the
    // other unbounded. It is stated in the box's own space and then mapped into
    // the canvas, because the clip tree nests rectangles of the render target
    // however the boxes that asked for them are transformed.
    let clip = style
        .overflow()
        .clip_box(border_box)
        .map(|local| coordinates.transform.map_rect(local));
    let clip_pushed = clip.is_some();
    if let Some(rect) = clip {
        builder.push_clip(rect);
    }

    if let Some(geometry) = painted {
        replay_geometry_with_opacity(geometry, builder, opacity);
    }

    // A derived box is drawn where a child of its owner is drawn, in its
    // owner's clip and its owner's child space: `::before` ahead of the owner's
    // own children and `::after` behind them.
    paint_generated_box(
        generated,
        layout_tree,
        idx,
        PseudoElement::Before,
        coordinates,
        builder,
    );

    // Recurse into children. A child the layer is projecting is skipped here
    // and drawn once the whole document has been: a popup is over the boxes it
    // was written among, and outside the clips they impose, so drawing it in
    // its author's place would put it under and inside both.
    crate::systems::for_each_child_in_paint_order(view, idx, |child_idx| {
        if view.is_open_popup(child_idx) {
            return;
        }
        paint_node_cached(
            view,
            layout_tree,
            inline_layout,
            shaped_text,
            shaped_text_keys,
            cache,
            compositor_opacity,
            focused_node,
            focused_field,
            caret_shown,
            generated,
            child_idx,
            ChildSpace::from(coordinates),
            builder,
        );
    });

    builder.set_transform(node_transform);
    paint_generated_box(
        generated,
        layout_tree,
        idx,
        PseudoElement::After,
        coordinates,
        builder,
    );

    // A box's scrollbars are drawn over everything it holds, because what they
    // say about is the whole of it. They sit inside the border box, which is
    // the rectangle the box clips to, so they are drawn inside its own clip.
    let layout = coordinates.border_box;
    crate::systems::scroll::bar::paint(
        crate::systems::scroll::ScrollView {
            dom: view,
            layout_tree,
            inline_layout,
        },
        idx,
        [layout.x, layout.y, layout.width, layout.height],
        |part| match part {
            crate::systems::scroll::bar::BarPaint::Rect(rect) => builder.push_rect(rect),
            crate::systems::scroll::bar::BarPaint::Path(vertex) => builder.push_path_vertex(vertex),
        },
    );

    if clip_pushed {
        builder.pop_clip();
    }
    if shape_pushed {
        builder.pop_clip();
    }
    for _ in 0..opened {
        builder.pop_layer();
    }
}

/// Draw one derived box of `owner`, when the document derives one there.
///
/// Nothing about a derived box is cached: the geometry cache is keyed by node
/// index and a derived box has none, so it is emitted every time its owner is
/// drawn. It draws only itself -- a derived box holds no children.
fn paint_generated_box(
    generated: &GeneratedBoxes,
    layout_tree: &LayoutTree,
    owner: u32,
    slot: PseudoElement,
    coordinates: NodeCoordinates,
    builder: &mut DrawListBuilder,
) {
    let Some(generated_box) = generated.get(owner, slot) else {
        return;
    };
    let style = &generated_box.computed_style;
    if style.display == Display::None || style.visibility == Visibility::Hidden {
        return;
    }
    let layout = layout_tree.layout(generated_box.taffy_node);
    let [origin_x, origin_y] = coordinates.child_origin;
    let absolute = acacia_ui_layout::LayoutResult {
        x: origin_x + layout.x,
        y: origin_y + layout.y,
        width: layout.width,
        height: layout.height,
    };
    // A derived box is drawn in its owner's space, so it reaches the canvas
    // through its owner's transform, and a layer above it grows to hold it
    // exactly as it does for an authored box.
    builder.grow_layers(coordinates.transform.map_rect([
        absolute.x,
        absolute.y,
        absolute.width,
        absolute.height,
    ]));
    let geometry = emit_node_geometry_with_opacity(
        style,
        &absolute,
        None,
        style.opacity,
        TextPositioning::Flow,
        None,
        ReplacedImage::None,
        None,
    );
    // A derived box draws its own outline outside itself, in the clip it is
    // drawn in, exactly as its owner does.
    replay_outline_with_opacity(&geometry, builder, 1.0);
    replay_geometry_with_opacity(&geometry, builder, 1.0);

    // The box's own text, in the box's content box: a derived box holds text
    // rather than a text child, so there is no child taffy could have put
    // inside the padding.
    let Some(shaped) = generated_box.shaped.as_ref() else {
        return;
    };
    let (inset_x, inset_y) = layout_tree.content_origin(generated_box.taffy_node);
    let (content_width, content_height) = layout_tree.content_box(generated_box.taffy_node);
    let content = acacia_ui_layout::LayoutResult {
        x: absolute.x + inset_x,
        y: absolute.y + inset_y,
        width: content_width,
        height: content_height,
    };
    replay_geometry_with_opacity(
        &emit_own_text_geometry(style, &content, shaped, style.opacity),
        builder,
        1.0,
    );
}

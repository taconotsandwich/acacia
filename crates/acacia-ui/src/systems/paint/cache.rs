use super::*;

/// What the node at `idx` presents as its own content.
///
/// A package's attached surface outranks an authored `src`: the element was
/// given that surface at runtime precisely to stand in for whatever it was
/// authored with.
fn replaced_image<'a>(view: MountedDom<'a>, idx: u32) -> ReplacedImage<'a> {
    if let Some(id) = view.dynamic_image(idx) {
        return ReplacedImage::Dynamic(id);
    }
    if view.node(idx).tag != "img" {
        return ReplacedImage::None;
    }
    match view.value(idx, "src") {
        Some(src) => ReplacedImage::Asset(src),
        None => ReplacedImage::None,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_cached_node_geometry(
    view: MountedDom<'_>,
    inline_layout: &crate::canvas_state::InlineLayoutState,
    shaped_text: &HashMap<u32, ShapedText>,
    idx: u32,
    absolute_layout: &acacia_ui_layout::LayoutResult,
    opacity: f32,
    text_color: Option<Color>,
    selected: Option<&SelectedRun>,
) -> NodeGeometry {
    let node = view.node(idx);
    let replaced = replaced_image(view, idx);
    let positioned = if inline_layout.manages(idx) && node.is_text() {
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
        geometry
    } else {
        emit_node_geometry_with_opacity(
            view.style(idx),
            absolute_layout,
            shaped_text.get(&idx),
            opacity,
            positioned,
            text_color,
            replaced,
            selected,
        )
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
    composition: Option<&UiTextComposition>,
    focused_node: Option<u32>,
    selection: TextSelection,
    generated: &GeneratedBoxes,
    idx: u32,
    space: ChildSpace,
    painter: &mut UiPainter,
    builder: &mut DrawListBuilder,
) {
    let node = view.node(idx);
    if composition.is_some_and(|active| node.is_text() && node.parent == Some(active.control)) {
        return;
    }
    let style = view.style(idx);
    let direct_text = view.dom.direct_text_nodes(idx).next();
    // A placeholder is derived display text shaped under the control's own node
    // index, so the node's shape paints muted while the hint is showing.
    let placeholder = crate::systems::controls::placeholder_display_text(view, idx);
    let placeholder_color = placeholder.map(|_| crate::systems::controls::placeholder_color(style));
    let active_composition = composition.filter(|active| active.control == idx);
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
    let control_caret = active_composition.map_or_else(
        || selection.caret(),
        |active| active.display_caret(composed_from),
    );
    // The committed text a preedit stands over is not displayed at all, so a
    // composing field highlights the clause the input method has selected
    // inside its own preedit instead, and paints the composition's caret.
    let control_selection = match active_composition {
        Some(active) => active
            .display_clause(composed_from)
            .unwrap_or(control_caret..control_caret),
        None => selection.range(),
    };
    let composition_range = active_composition.map(|active| active.display_range(composed_from));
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

    // Clip management always runs regardless of dirty state so that the
    // scissor stack remains correct for child nodes. The rectangle comes from
    // the used overflow of both axes, so a box that clips one axis alone
    // leaves the other unbounded. It is stated in the box's own space and
    // then mapped into the canvas, because a scissor is a rectangle of the
    // render target however the box that asked for it is transformed.
    let clip = style
        .overflow()
        .clip_box([
            absolute_layout.x,
            absolute_layout.y,
            absolute_layout.width,
            absolute_layout.height,
        ])
        .map(|local| coordinates.transform.map_rect(local));
    let clip_pushed = clip.is_some();
    if let Some([x, y, width, height]) = clip {
        painter.push_clip(x, y, width, height);
        builder.set_scissor(painter.current_scissor());
    }

    // Everything this node draws -- its own geometry and both derived boxes --
    // is emitted in the space the node was laid out in, so what maps that
    // space into the canvas travels with the batch. Children set their own
    // before they draw, which is why it is set again below.
    let node_transform = coordinates.batch_transform();
    builder.set_transform(node_transform);

    if style.visibility == Visibility::Hidden {
        // `visibility: hidden` keeps the box in the layout tree (unlike
        // `display: none`) but paints nothing. Emit empty geometry when dirty
        // so the cache stays consistent; recursion below still runs so a
        // `visibility: visible` descendant reveals itself. Because visibility
        // inherits, an inheriting-hidden child also lands here and paints
        // nothing, giving CSS subtree-hiding for free.
        if view.nodes[idx as usize]
            .dirty
            .intersects(DirtyFlags::PAINT_DIRTY)
        {
            cache.insert(idx, NodeGeometry::default());
        }
    } else if view.nodes[idx as usize]
        .dirty
        .intersects(DirtyFlags::PAINT_DIRTY)
    {
        // Node is dirty: re-emit geometry and store in cache.
        if let Some(&opacity) = compositor_opacity.get(&idx) {
            // Compositor layer promotion: emit geometry at opacity=1.0 so the
            // cache stores opacity-neutral instances. Then replay with the
            // current interpolated opacity applied.
            let mut geo = emit_cached_node_geometry(
                view,
                inline_layout,
                shaped_text,
                idx,
                &absolute_layout,
                1.0,
                placeholder_color,
                selected_run.as_ref(),
            );
            crate::systems::controls::append_control_parts(
                &mut geo,
                view,
                idx,
                &absolute_layout,
                text_input_paint.clone(),
                1.0,
            );
            replay_geometry_with_opacity(&geo, builder, opacity);
            cache.insert(idx, geo);
        } else {
            let mut geo = emit_cached_node_geometry(
                view,
                inline_layout,
                shaped_text,
                idx,
                &absolute_layout,
                style.opacity,
                placeholder_color,
                selected_run.as_ref(),
            );
            crate::systems::controls::append_control_parts(
                &mut geo,
                view,
                idx,
                &absolute_layout,
                text_input_paint,
                style.opacity,
            );
            replay_geometry(&geo, builder);
            cache.insert(idx, geo);
        }
    } else if let Some(&opacity) = compositor_opacity.get(&idx) {
        // Compositor layer promotion: the node's geometry is clean but it has
        // an active opacity transition. Replay the cached geometry with the
        // interpolated opacity multiplied into the alpha channels.
        if let Some(geo) = cache.get(idx) {
            replay_geometry_with_opacity(geo, builder, opacity);
        }
    } else if let Some(geo) = cache.get(idx) {
        // Node is clean: replay cached instances.
        replay_geometry(geo, builder);
    }

    // A derived box is drawn where a child of its owner is drawn, in its
    // owner's clip and its owner's child space: `::before` ahead of the owner's
    // own children and `::after` behind them.
    paint_generated_box(
        generated,
        layout_tree,
        idx,
        PseudoElement::Before,
        coordinates.child_origin,
        builder,
    );

    // Recurse into children.
    crate::systems::for_each_child_in_paint_order(view, idx, |child_idx| {
        paint_node_cached(
            view,
            layout_tree,
            inline_layout,
            shaped_text,
            shaped_text_keys,
            cache,
            compositor_opacity,
            composition,
            focused_node,
            selection,
            generated,
            child_idx,
            ChildSpace::from(coordinates),
            painter,
            builder,
        );
    });

    builder.set_transform(node_transform);
    paint_generated_box(
        generated,
        layout_tree,
        idx,
        PseudoElement::After,
        coordinates.child_origin,
        builder,
    );

    if clip_pushed {
        painter.pop_clip();
        builder.set_scissor(painter.current_scissor());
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
    child_origin: [f32; 2],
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
    let absolute = acacia_ui_layout::LayoutResult {
        x: child_origin[0] + layout.x,
        y: child_origin[1] + layout.y,
        width: layout.width,
        height: layout.height,
    };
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
    replay_geometry(&geometry, builder);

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
    replay_geometry(
        &emit_own_text_geometry(style, &content, shaped, style.opacity),
        builder,
    );
}

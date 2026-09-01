use super::*;

/// Walk the DOM tree depth-first, using the geometry cache for incremental
/// paint updates. Dirty nodes re-emit their geometry and update the cache;
/// clean nodes replay their cached instances directly.
///
/// Nodes with an active compositor-promoted opacity transition replay cached
/// geometry with the alpha channel multiplied by the compositor opacity value,
/// avoiding style resolution, layout, and tessellation.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_node_cached(
    dom: &DomTree,
    layout_tree: &LayoutTree,
    shaped_text: &HashMap<u32, ShapedText>,
    cache: &mut GeometryCache,
    compositor_opacity: &HashMap<u32, f32>,
    focused_node: Option<u32>,
    caret: usize,
    idx: u32,
    origin_x: f32,
    origin_y: f32,
    painter: &mut UiPainter,
    builder: &mut DrawListBuilder,
) {
    let node = &dom.nodes[idx as usize];
    let style = &node.computed_style;
    let control_shaped = dom
        .direct_text_nodes(idx)
        .next()
        .and_then(|text_node| shaped_text.get(&text_node));

    if style.display == Display::None {
        return;
    }
    let Some(coordinates) =
        crate::systems::coordinates::node_coordinates(dom, layout_tree, idx, [origin_x, origin_y])
    else {
        return;
    };
    let absolute_layout = coordinates.border_box;

    // Clip management always runs regardless of dirty state so that the
    // scissor stack remains correct for child nodes.
    let clip_pushed = style.overflow != Overflow::Visible;
    if clip_pushed {
        painter.push_clip(
            absolute_layout.x,
            absolute_layout.y,
            absolute_layout.width,
            absolute_layout.height,
        );
        builder.set_scissor(painter.current_scissor());
    }

    if style.visibility == Visibility::Hidden {
        // `visibility: hidden` keeps the box in the layout tree (unlike
        // `display: none`) but paints nothing. Emit empty geometry when dirty
        // so the cache stays consistent; recursion below still runs so a
        // `visibility: visible` descendant reveals itself. Because visibility
        // inherits, an inheriting-hidden child also lands here and paints
        // nothing, giving CSS subtree-hiding for free.
        if node.dirty.intersects(DirtyFlags::PAINT_DIRTY) {
            cache.insert(idx, NodeGeometry::default());
        }
    } else if node.dirty.intersects(DirtyFlags::PAINT_DIRTY) {
        // Node is dirty: re-emit geometry and store in cache.
        if let Some(&opacity) = compositor_opacity.get(&idx) {
            // Compositor layer promotion: emit geometry at opacity=1.0 so the
            // cache stores opacity-neutral instances. Then replay with the
            // current interpolated opacity applied.
            let mut geo = emit_node_geometry_with_opacity(
                style,
                &absolute_layout,
                shaped_text.get(&idx),
                1.0,
            );
            crate::systems::controls::append_control_parts(
                &mut geo,
                node,
                &absolute_layout,
                control_shaped,
                focused_node == Some(idx),
                caret,
                1.0,
            );
            replay_geometry_with_opacity(&geo, builder, opacity);
            cache.insert(idx, geo);
        } else {
            let mut geo = emit_node_geometry(style, &absolute_layout, shaped_text.get(&idx));
            crate::systems::controls::append_control_parts(
                &mut geo,
                node,
                &absolute_layout,
                control_shaped,
                focused_node == Some(idx),
                caret,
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

    // Recurse into children.
    crate::systems::for_each_child_in_paint_order(dom, idx, |child_idx| {
        paint_node_cached(
            dom,
            layout_tree,
            shaped_text,
            cache,
            compositor_opacity,
            focused_node,
            caret,
            child_idx,
            coordinates.child_origin[0],
            coordinates.child_origin[1],
            painter,
            builder,
        );
    });

    if clip_pushed {
        painter.pop_clip();
        builder.set_scissor(painter.current_scissor());
    }
}

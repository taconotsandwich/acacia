use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::{
    BatchKind, NineSliceSource, UiBatch, UiCanvasDrawEntry, UiDrawList, UiImageInstance,
    UiOverlayDrawList, UiPainter, UiRectInstance, UiScreenCameraDrawList, UiShadowInstance,
    UiTextInstance, UiWorldSpaceDrawList,
};
use acacia_ui_style::{
    BorderImage, BorderImageSliceValue, BorderImageWidthValue, ComputedStyle, Display,
    LengthPercentage, Overflow, TextAlign, Visibility,
};
use acacia_ui_text::ShapedText;

use crate::canvas::CanvasScaleMode;
use crate::canvas_state::{UiDebugHighlight, UiDocumentStore};
use crate::dom::DomTree;
use crate::geometry_cache::{GeometryCache, NineSliceGeometry, NodeGeometry};

use super::{
    authoring_screen_camera_target, screen_camera_viewport_for_state, screen_space_rect,
    ui_frame_context_ptr,
};

// ---------------------------------------------------------------------------
// Paint: depth-first traversal with borders and overflow clipping
// ---------------------------------------------------------------------------

pub fn ui_paint_system(world: &mut World) {
    // Editor-only selection highlight. Read (and copy out) before any mutable
    // world borrow below; absent for shipped games, so this is a no-op for them.
    let selection_highlight = world
        .get_resource::<UiDebugHighlight>()
        .and_then(|highlight| {
            highlight
                .rect
                .map(|rect| (rect, highlight.color, highlight.thickness))
        });
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let mut overlay_list = world.remove_resource::<UiOverlayDrawList>();
    let mut camera_list = world.remove_resource::<UiScreenCameraDrawList>();
    let mut world_list = world.remove_resource::<UiWorldSpaceDrawList>();
    if let Some(list) = overlay_list.as_mut() {
        list.entries.clear();
    }
    if let Some(list) = camera_list.as_mut() {
        list.entries.clear();
    }
    if let Some(list) = world_list.as_mut() {
        list.entries.clear();
    }
    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        if let Some(list) = overlay_list {
            world.insert_resource(list);
        }
        if let Some(list) = camera_list {
            world.insert_resource(list);
        }
        if let Some(list) = world_list {
            world.insert_resource(list);
        }
        return;
    };
    let frame_context = unsafe { &*frame_context_ptr };

    let mut overlay_builder = DrawListBuilder::new();
    let mut next_view_index = 1u32;

    for (entity, state) in store.iter_mut() {
        overlay_builder.flush();
        let batch_start = overlay_builder.batch_len();

        let mut painter = UiPainter::new();
        let root = state.dom.root;
        let focused_node = state.focused_node;
        let caret = state.caret;
        paint_node_cached(
            &state.dom,
            &state.layout_tree,
            &state.shaped_text,
            &mut state.geometry_cache,
            &state.compositor_opacity,
            focused_node,
            caret,
            root,
            0.0,
            0.0,
            &mut painter,
            &mut overlay_builder,
        );
        overlay_builder.flush();
        // Editor-only: append the selection outline into this canvas's batch
        // range so the GPU renderer replays it under the same per-mode transform
        // as the canvas content. A preview world mounts exactly one canvas, and
        // shipped games never carry the resource, so this stays a no-op for them.
        if let Some((rect, color, thickness)) = selection_highlight {
            overlay_builder.set_scissor(None);
            push_selection_highlight(&mut overlay_builder, rect, color, thickness);
            overlay_builder.flush();
        }
        let batch_count = overlay_builder.batch_len() - batch_start;
        let layout_size = state
            .last_layout_size
            .unwrap_or_else(|| match state.render_mode {
                crate::canvas::RenderMode::WorldSpace => [
                    (state.world_size[0] * state.pixels_per_unit).max(1.0),
                    (state.world_size[1] * state.pixels_per_unit).max(1.0),
                ],
                crate::canvas::RenderMode::ScreenSpaceOverlay
                | crate::canvas::RenderMode::ScreenSpaceCamera => state.reference_resolution,
            });
        let needs_dedicated_view = state.render_mode == crate::canvas::RenderMode::WorldSpace
            || state.scale_mode == CanvasScaleMode::ScaleWithScreenSize;
        let view_index = if needs_dedicated_view {
            let index = next_view_index;
            next_view_index = next_view_index.saturating_add(1);
            index
        } else {
            0
        };

        let entry = UiCanvasDrawEntry {
            entity: *entity,
            target_window: state.target_window,
            sort_order: state.sort_order,
            target_camera: state.target_camera,
            world_placement: state.world_placement,
            view_index,
            layout_size,
            screen_rect: frame_context
                .window_sizes
                .get(&state.target_window)
                .copied()
                .and_then(|(vp_w, vp_h)| {
                    let scale_factor = frame_context
                        .window_scales
                        .get(&state.target_window)
                        .copied()
                        .unwrap_or(1.0);
                    let authoring_rect = authoring_screen_camera_target(
                        state,
                        frame_context.authoring_preview.as_ref(),
                    )
                    .map(|target| target.rect);
                    let runtime_viewport =
                        screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
                    screen_space_rect(
                        state,
                        vp_w,
                        vp_h,
                        scale_factor,
                        authoring_rect,
                        runtime_viewport,
                    )
                }),
            pixels_per_unit: state.pixels_per_unit,
            world_size: state.world_size,
            depth_test: state.depth_test,
            face_camera: state.face_camera,
            batch_start,
            batch_count,
        };
        match state.render_mode {
            crate::canvas::RenderMode::ScreenSpaceOverlay => {
                if let Some(list) = overlay_list.as_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::ScreenSpaceCamera => {
                if let Some(list) = camera_list.as_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::WorldSpace => {
                if let Some(list) = world_list.as_mut() {
                    list.entries.push(UiCanvasDrawEntry {
                        target_camera: None,
                        ..entry
                    });
                }
            }
        }

        for node in &mut state.dom.nodes {
            node.dirty.remove(DirtyFlags::PAINT_DIRTY);
        }
    }

    let draw_list = overlay_builder.finish();

    if let Some(existing) = world.get_resource_mut::<UiDrawList>() {
        *existing = draw_list;
    }

    if let Some(mut list) = overlay_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
    if let Some(mut list) = camera_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
    if let Some(mut list) = world_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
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
fn paint_node_cached(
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

    if style.display == Display::None {
        return;
    }
    let taffy_id = match node.taffy_node {
        Some(id) => id,
        None => return,
    };
    let layout = layout_tree.layout(taffy_id);
    let absolute_layout = acacia_ui_layout::LayoutResult {
        x: origin_x + layout.x,
        y: origin_y + layout.y,
        width: layout.width,
        height: layout.height,
    };

    // Clip management always runs regardless of dirty state so that the
    // scissor stack remains correct for child nodes.
    let clip_pushed = style.overflow == Overflow::Hidden;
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
            super::controls::append_control_parts(
                &mut geo,
                node,
                &absolute_layout,
                shaped_text.get(&idx),
                focused_node == Some(idx),
                caret,
                1.0,
            );
            replay_geometry_with_opacity(&geo, builder, opacity);
            cache.insert(idx, geo);
        } else {
            let mut geo = emit_node_geometry(style, &absolute_layout, shaped_text.get(&idx));
            super::controls::append_control_parts(
                &mut geo,
                node,
                &absolute_layout,
                shaped_text.get(&idx),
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
    super::for_each_child_in_paint_order(dom, idx, |child_idx| {
        paint_node_cached(
            dom,
            layout_tree,
            shaped_text,
            cache,
            compositor_opacity,
            focused_node,
            caret,
            child_idx,
            absolute_layout.x,
            absolute_layout.y,
            painter,
            builder,
        );
    });

    if clip_pushed {
        painter.pop_clip();
        builder.set_scissor(painter.current_scissor());
    }
}

/// Emit geometry for a single DOM node (not its children) and return it as a
/// [`NodeGeometry`] suitable for caching.
fn emit_node_geometry(
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    shaped: Option<&ShapedText>,
) -> NodeGeometry {
    emit_node_geometry_with_opacity(style, layout, shaped, style.opacity)
}

/// Emit geometry for a single DOM node with an explicit opacity override.
///
/// Used by compositor layer promotion to emit geometry at opacity=1.0 so the
/// cache stores opacity-neutral instances that can be cheaply adjusted each
/// frame.
fn emit_node_geometry_with_opacity(
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    shaped: Option<&ShapedText>,
    opacity: f32,
) -> NodeGeometry {
    let mut geo = NodeGeometry::default();
    // Per-corner radii (px), resolved and constrained by the CSS border-radius
    // overlap rule against the border box. Shared by the background fill and the
    // border stroke so both follow the same rounded contour.
    let corner_radii = constrained_corner_radii(style, layout.width, layout.height);
    // Box shadows keep a single uniform corner radius (the top-left corner),
    // matching the pre-per-corner behaviour.
    let shadow_corner_radius = corner_radii[0];

    // Outset box shadows (rendered behind the element)
    for shadow in &style.box_shadow {
        if shadow.inset {
            continue;
        }
        let sc = shadow.color;
        let expand = shadow.spread_radius + shadow.blur_radius;
        let sx = layout.x + shadow.offset_x - expand;
        let sy = layout.y + shadow.offset_y - expand;
        let sw = layout.width + 2.0 * expand;
        let sh = layout.height + 2.0 * expand;
        geo.shadows.push(UiShadowInstance {
            position: [sx, sy],
            size: [sw, sh],
            color: [sc.r, sc.g, sc.b, sc.a * opacity],
            corner_radius: shadow_corner_radius,
            blur_radius: shadow.blur_radius,
            inset: 0.0,
            _padding: 0.0,
        });
    }

    // Background
    let bg = style.background_color;
    if bg.a > 0.0 && layout.width > 0.0 && layout.height > 0.0 {
        geo.rects.push(UiRectInstance::fill(
            [layout.x, layout.y],
            [layout.width, layout.height],
            [bg.r, bg.g, bg.b, bg.a * opacity],
            corner_radii,
        ));
    }

    // Background image
    if !style.background_image.is_empty() && layout.width > 0.0 && layout.height > 0.0 {
        geo.images.push(UiImageInstance {
            key: style.background_image.clone(),
            instance: UiTextInstance {
                position: [layout.x, layout.y],
                size: [layout.width, layout.height],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color: [1.0, 1.0, 1.0, opacity],
            },
        });
    }

    // Borders
    emit_borders_to_geo(
        style,
        layout.x,
        layout.y,
        layout.width,
        layout.height,
        opacity,
        corner_radii,
        &mut geo.rects,
    );

    // Border image (nine-slice). Painted over the background and border, matching
    // CSS where a border image supplants the border-style border. The source UV
    // sub-rects are finalized at GPU upload from the descriptor + resolved atlas
    // rect, so the cached destination geometry stays load-independent.
    if !style.border_image.source.is_empty() && layout.width > 0.0 && layout.height > 0.0 {
        let ns = build_nine_slice(
            &style.border_image,
            style,
            layout.x,
            layout.y,
            layout.width,
            layout.height,
            opacity,
        );
        geo.nine_slices.push(ns);
    }

    // Inset box shadows (rendered inside the element, after background/borders)
    for shadow in &style.box_shadow {
        if !shadow.inset {
            continue;
        }
        let sc = shadow.color;
        let sx = layout.x + shadow.offset_x;
        let sy = layout.y + shadow.offset_y;
        let sw = layout.width;
        let sh = layout.height;
        geo.shadows.push(UiShadowInstance {
            position: [sx, sy],
            size: [sw, sh],
            color: [sc.r, sc.g, sc.b, sc.a * opacity],
            corner_radius: shadow_corner_radius,
            blur_radius: shadow.blur_radius,
            inset: 1.0,
            _padding: 0.0,
        });
    }

    // Text
    if let Some(shaped) = shaped {
        let c = style.color;
        for line in &shaped.lines {
            let text_offset_x =
                line_text_offset_x(style.text_align, layout.width, shaped_line_width(line));
            for glyph in &line.glyphs {
                if glyph.width > 0.0 && glyph.height > 0.0 {
                    geo.text.push(UiTextInstance {
                        position: [layout.x + text_offset_x + glyph.x, layout.y + glyph.y],
                        size: [glyph.width, glyph.height],
                        uv_min: glyph.uv_min,
                        uv_max: glyph.uv_max,
                        color: [c.r, c.g, c.b, c.a * opacity],
                    });
                }
            }
        }
    }

    geo
}

fn shaped_line_width(line: &acacia_ui_text::ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.x + glyph.width)
        .fold(0.0f32, f32::max)
}

pub(super) fn line_text_offset_x(text_align: TextAlign, layout_width: f32, line_width: f32) -> f32 {
    let remaining = (layout_width - line_width).max(0.0);
    match text_align {
        TextAlign::Center => remaining * 0.5,
        TextAlign::Right => remaining,
        TextAlign::Left | TextAlign::Justify => 0.0,
    }
}

/// Push all instances from a [`NodeGeometry`] into the draw-list builder.
fn replay_geometry(geo: &NodeGeometry, builder: &mut DrawListBuilder) {
    replay_geometry_with_opacity(geo, builder, 1.0);
}

/// Push all instances from a [`NodeGeometry`] into the draw-list builder,
/// multiplying every instance's alpha channel by `opacity`. When `opacity`
/// is 1.0 the multiplication is skipped, avoiding needless copies.
fn replay_geometry_with_opacity(geo: &NodeGeometry, builder: &mut DrawListBuilder, opacity: f32) {
    let apply = (opacity - 1.0).abs() > f32::EPSILON;
    for s in &geo.shadows {
        let mut s = *s;
        if apply {
            s.color[3] *= opacity;
        }
        builder.push_shadow(s);
    }
    for r in &geo.rects {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_rect(r);
    }
    for i in &geo.images {
        let mut i = i.clone();
        if apply {
            i.instance.color[3] *= opacity;
        }
        builder.push_image(i);
    }
    for ns in &geo.nine_slices {
        if apply {
            let mut quads = ns.quads;
            for q in &mut quads {
                q.color[3] *= opacity;
            }
            builder.push_nine_slice(&ns.key, ns.source, &quads);
        } else {
            builder.push_nine_slice(&ns.key, ns.source, &ns.quads);
        }
    }
    for r in &geo.control_rects {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_rect(r);
    }
    for t in &geo.text {
        let mut t = *t;
        if apply {
            t.color[3] *= opacity;
        }
        builder.push_text(t);
    }
}

/// Resolve the four corner radii to pixels and apply the CSS border-radius
/// overlap rule: if two corners sharing an edge have radii summing past that
/// edge's length, every radius is scaled by one factor `f <= 1` so none
/// overflow. Returns `[top_left, top_right, bottom_right, bottom_left]`.
///
/// Percentages resolve against the width (matching the historical single-radius
/// behaviour); the overlap constraint then folds in the height for the vertical
/// edges. The shader additionally clamps each radius to half the box, so the
/// output is always paint-safe.
fn constrained_corner_radii(style: &ComputedStyle, w: f32, h: f32) -> [f32; 4] {
    let tl = resolve_lp(&style.border_radius.top_left, w).max(0.0);
    let tr = resolve_lp(&style.border_radius.top_right, w).max(0.0);
    let br = resolve_lp(&style.border_radius.bottom_right, w).max(0.0);
    let bl = resolve_lp(&style.border_radius.bottom_left, w).max(0.0);

    let ratio = |sum: f32, len: f32| {
        if sum > len && sum > 0.0 {
            len / sum
        } else {
            1.0
        }
    };
    let f = 1.0f32
        .min(ratio(tl + tr, w)) // top edge
        .min(ratio(bl + br, w)) // bottom edge
        .min(ratio(tl + bl, h)) // left edge
        .min(ratio(tr + br, h)); // right edge

    [tl * f, tr * f, br * f, bl * f]
}

/// Emit border geometry into `rects`.
///
/// A rounded border (any non-zero corner radius) with a single colour across
/// all painting sides is emitted as one SDF border ring, so the stroke follows
/// the rounded contour with per-side widths honored. Everything else -- square
/// borders, and rounded borders whose sides differ in colour -- is emitted as
/// up to four per-side edge rects, each carrying its own colour. In the latter
/// mixed case the corners render squared (a documented v1 approximation).
///
/// `border-style` is always treated as solid (dashed/dotted are not parsed and
/// never reach here).
#[allow(clippy::too_many_arguments)]
fn emit_borders_to_geo(
    style: &ComputedStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
    corner_radii: [f32; 4],
    rects: &mut Vec<UiRectInstance>,
) {
    let top = resolve_lp(&style.border_width.top, h).max(0.0);
    let right = resolve_lp(&style.border_width.right, w).max(0.0);
    let bottom = resolve_lp(&style.border_width.bottom, h).max(0.0);
    let left = resolve_lp(&style.border_width.left, w).max(0.0);
    if top <= 0.0 && right <= 0.0 && bottom <= 0.0 && left <= 0.0 {
        return;
    }

    let bc = &style.border_color;
    let side_color = |c: acacia_ui_style::Color| [c.r, c.g, c.b, c.a * opacity];
    let ct = side_color(bc.top);
    let cr = side_color(bc.right);
    let cb = side_color(bc.bottom);
    let cl = side_color(bc.left);

    let has_radius = corner_radii.iter().any(|&r| r > 0.0);

    // Determine whether every painting side (visible width and colour) shares a
    // single colour -- the condition under which the single-colour ring can
    // represent the whole border.
    let painting = [
        (top > 0.0 && ct[3] > 0.0, ct),
        (right > 0.0 && cr[3] > 0.0, cr),
        (bottom > 0.0 && cb[3] > 0.0, cb),
        (left > 0.0 && cl[3] > 0.0, cl),
    ];
    let mut uniform_color: Option<[f32; 4]> = None;
    let mut uniform = true;
    for (present, color) in painting.iter() {
        if !present {
            continue;
        }
        match uniform_color {
            None => uniform_color = Some(*color),
            Some(existing) if existing == *color => {}
            Some(_) => {
                uniform = false;
                break;
            }
        }
    }

    if has_radius && uniform {
        if let Some(color) = uniform_color {
            let visible_widths = [
                if ct[3] > 0.0 { top } else { 0.0 },
                if cr[3] > 0.0 { right } else { 0.0 },
                if cb[3] > 0.0 { bottom } else { 0.0 },
                if cl[3] > 0.0 { left } else { 0.0 },
            ];
            rects.push(UiRectInstance::border_ring(
                [x, y],
                [w, h],
                color,
                corner_radii,
                visible_widths,
            ));
        }
        return;
    }

    // Square per-side path: top/bottom span the full width; left/right fill the
    // gap between them, so no corner is double-blended (the historical geometry).
    if top > 0.0 && ct[3] > 0.0 {
        rects.push(UiRectInstance::solid([x, y], [w, top], ct));
    }
    if bottom > 0.0 && cb[3] > 0.0 {
        rects.push(UiRectInstance::solid([x, y + h - bottom], [w, bottom], cb));
    }
    let inner_h = (h - top - bottom).max(0.0);
    if inner_h > 0.0 {
        if left > 0.0 && cl[3] > 0.0 {
            rects.push(UiRectInstance::solid([x, y + top], [left, inner_h], cl));
        }
        if right > 0.0 && cr[3] > 0.0 {
            rects.push(UiRectInstance::solid(
                [x + w - right, y + top],
                [right, inner_h],
                cr,
            ));
        }
    }
}

fn resolve_lp(lp: &LengthPercentage, reference: f32) -> f32 {
    match lp {
        LengthPercentage::Px(px) => *px,
        LengthPercentage::Percent(pct) => reference * pct / 100.0,
    }
}

/// Resolve a single `border-image-width` side to a destination length in pixels.
///
/// `auto` uses the slice's intrinsic size: pixel slices resolve to their pixel
/// value, while percent slices — whose intrinsic size needs the source image's
/// natural pixel size, unknown at paint time — fall back to the element's
/// `border-width` for that side.
fn resolve_border_image_width(
    width: BorderImageWidthValue,
    slice: BorderImageSliceValue,
    border_width: &LengthPercentage,
    axis_len: f32,
) -> f32 {
    let bw = resolve_lp(border_width, axis_len).max(0.0);
    match width {
        BorderImageWidthValue::Px(px) => px.max(0.0),
        BorderImageWidthValue::Number(n) => (n * bw).max(0.0),
        BorderImageWidthValue::Auto => match slice {
            BorderImageSliceValue::Number(px) => px.max(0.0),
            BorderImageSliceValue::Percent(_) => bw,
        },
    }
}

/// Shrink a pair of opposite edge widths so their sum does not exceed `len`,
/// scaling both by one factor (the CSS border-image-width reduction rule).
fn shrink_pair(a: f32, b: f32, len: f32) -> (f32, f32) {
    let a = a.max(0.0);
    let b = b.max(0.0);
    let sum = a + b;
    if sum > len && sum > 0.0 {
        let f = len / sum;
        (a * f, b * f)
    } else {
        (a, b)
    }
}

/// Build the nine destination quads and source descriptor for a border image.
///
/// The nine quads are emitted in row-major order (top-left … bottom-right) with
/// final destination rects; the center is zero-sized unless `fill` is set. UV
/// sub-rects are placeholders here and finalized at GPU upload.
pub(super) fn build_nine_slice(
    bi: &BorderImage,
    style: &ComputedStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
) -> NineSliceGeometry {
    // Destination edge widths (px), reduced so opposite edges never overlap.
    let dt = resolve_border_image_width(bi.width.top, bi.slice.top, &style.border_width.top, h);
    let dr =
        resolve_border_image_width(bi.width.right, bi.slice.right, &style.border_width.right, w);
    let db = resolve_border_image_width(
        bi.width.bottom,
        bi.slice.bottom,
        &style.border_width.bottom,
        h,
    );
    let dl = resolve_border_image_width(bi.width.left, bi.slice.left, &style.border_width.left, w);
    let (dt, db) = shrink_pair(dt, db, h);
    let (dl, dr) = shrink_pair(dl, dr, w);

    // Column/row boundaries in destination space.
    let xs = [x, x + dl, x + w - dr, x + w];
    let ys = [y, y + dt, y + h - db, y + h];
    let color = [1.0, 1.0, 1.0, opacity];

    let mut quads = [UiTextInstance {
        position: [0.0, 0.0],
        size: [0.0, 0.0],
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        color,
    }; 9];
    for row in 0..3 {
        for col in 0..3 {
            let i = row * 3 + col;
            let is_center = row == 1 && col == 1;
            let pw = (xs[col + 1] - xs[col]).max(0.0);
            let ph = (ys[row + 1] - ys[row]).max(0.0);
            let (sw, sh) = if is_center && !bi.fill {
                (0.0, 0.0)
            } else {
                (pw, ph)
            };
            quads[i] = UiTextInstance {
                position: [xs[col], ys[row]],
                size: [sw, sh],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color,
            };
        }
    }

    let slice_val = |s: BorderImageSliceValue| match s {
        BorderImageSliceValue::Number(px) => (px, false),
        BorderImageSliceValue::Percent(pct) => (pct, true),
    };
    let (t_v, t_p) = slice_val(bi.slice.top);
    let (r_v, r_p) = slice_val(bi.slice.right);
    let (b_v, b_p) = slice_val(bi.slice.bottom);
    let (l_v, l_p) = slice_val(bi.slice.left);

    NineSliceGeometry {
        key: bi.source.clone(),
        source: NineSliceSource {
            slices: [t_v, r_v, b_v, l_v],
            percent: [t_p, r_p, b_p, l_p],
        },
        quads,
    }
}

/// Append the editor-only selection outline as four thin edge rects around
/// `rect` (`[x, y, width, height]`, in canvas layout space). The left/right
/// edges sit between the top/bottom edges so no corner is double-blended, and
/// thickness is clamped to at most half the smaller side. Degenerate rects
/// (zero-size element, non-positive thickness) draw nothing.
fn push_selection_highlight(
    builder: &mut DrawListBuilder,
    rect: [f32; 4],
    color: [f32; 4],
    thickness: f32,
) {
    let [x, y, w, h] = rect;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let t = thickness.clamp(0.0, (w.min(h) * 0.5).max(0.0));
    if t <= 0.0 {
        return;
    }
    let edge =
        |px: f32, py: f32, pw: f32, ph: f32| UiRectInstance::solid([px, py], [pw, ph], color);
    builder.push_rect(edge(x, y, w, t));
    builder.push_rect(edge(x, y + h - t, w, t));
    if h > 2.0 * t {
        builder.push_rect(edge(x, y + t, t, h - 2.0 * t));
        builder.push_rect(edge(x + w - t, y + t, t, h - 2.0 * t));
    }
}

// ---------------------------------------------------------------------------
// Draw list builder: batches rects/text with per-region scissors
// ---------------------------------------------------------------------------

struct DrawListBuilder {
    draw_list: UiDrawList,
    current_scissor: Option<[u32; 4]>,
    current_batch_kind: Option<BatchKind>,
    shadow_batch_start: u32,
    rect_batch_start: u32,
    text_batch_start: u32,
    image_batch_start: u32,
    current_image_key: Option<String>,
}

impl DrawListBuilder {
    fn new() -> Self {
        Self {
            draw_list: UiDrawList::new(),
            current_scissor: None,
            current_batch_kind: None,
            shadow_batch_start: 0,
            rect_batch_start: 0,
            text_batch_start: 0,
            image_batch_start: 0,
            current_image_key: None,
        }
    }

    fn set_scissor(&mut self, scissor: Option<[u32; 4]>) {
        if scissor != self.current_scissor {
            self.flush_active();
            self.current_scissor = scissor;
        }
    }

    fn batch_len(&self) -> usize {
        self.draw_list.batches.len()
    }

    fn push_shadow(&mut self, shadow: UiShadowInstance) {
        self.ensure_batch(BatchKind::Shadow);
        self.draw_list.shadow_instances.push(shadow);
    }

    fn push_rect(&mut self, rect: UiRectInstance) {
        self.ensure_batch(BatchKind::Rect);
        self.draw_list.rect_instances.push(rect);
    }

    fn push_text(&mut self, text: UiTextInstance) {
        self.ensure_batch(BatchKind::Text);
        self.draw_list.text_instances.push(text);
    }

    fn push_image(&mut self, image: UiImageInstance) {
        self.ensure_image_batch(&image.key);
        self.draw_list.image_instances.push(image.instance);
    }

    /// Push a nine-slice group as its own dedicated image batch (never coalesced
    /// with adjacent images, so its per-batch source descriptor is unambiguous
    /// even when a neighbour uses the same image key). The nine instances are
    /// recorded against the batch index the following flush will create.
    fn push_nine_slice(&mut self, key: &str, source: NineSliceSource, quads: &[UiTextInstance]) {
        // Close any active batch; afterwards `image_batch_start` equals the
        // current image-instance count, so the dedicated batch starts cleanly.
        self.flush_active();
        self.current_batch_kind = Some(BatchKind::Image);
        self.current_image_key = Some(key.to_owned());
        self.image_batch_start = self.draw_list.image_instances.len() as u32;
        for q in quads {
            self.draw_list.image_instances.push(*q);
        }
        let batch_index = self.draw_list.batches.len();
        self.draw_list.nine_slice.insert(batch_index, source);
        self.flush_active();
    }

    fn flush(&mut self) {
        self.flush_active();
    }

    fn ensure_batch(&mut self, kind: BatchKind) {
        if self.current_batch_kind == Some(kind) {
            return;
        }
        self.flush_active();
        self.current_batch_kind = Some(kind);
        if kind != BatchKind::Image {
            self.current_image_key = None;
        }
    }

    fn ensure_image_batch(&mut self, image_key: &str) {
        if self.current_batch_kind == Some(BatchKind::Image)
            && self.current_image_key.as_deref() == Some(image_key)
        {
            return;
        }
        self.flush_active();
        self.current_batch_kind = Some(BatchKind::Image);
        self.current_image_key = Some(image_key.to_owned());
    }

    fn flush_active(&mut self) {
        let Some(kind) = self.current_batch_kind.take() else {
            return;
        };

        let (instance_start, instance_count, image_key) = match kind {
            BatchKind::Shadow => {
                let end = self.draw_list.shadow_instances.len() as u32;
                let count = end - self.shadow_batch_start;
                let start = self.shadow_batch_start;
                self.shadow_batch_start = end;
                (start, count, None)
            }
            BatchKind::Rect => {
                let end = self.draw_list.rect_instances.len() as u32;
                let count = end - self.rect_batch_start;
                let start = self.rect_batch_start;
                self.rect_batch_start = end;
                (start, count, None)
            }
            BatchKind::Text => {
                let end = self.draw_list.text_instances.len() as u32;
                let count = end - self.text_batch_start;
                let start = self.text_batch_start;
                self.text_batch_start = end;
                (start, count, None)
            }
            BatchKind::Image => {
                let end = self.draw_list.image_instances.len() as u32;
                let count = end - self.image_batch_start;
                let start = self.image_batch_start;
                self.image_batch_start = end;
                (start, count, self.current_image_key.take())
            }
        };

        if instance_count > 0 {
            self.draw_list.batches.push(UiBatch {
                kind,
                instance_start,
                instance_count,
                scissor: self.current_scissor,
                image_key,
            });
        }
    }

    fn finish(mut self) -> UiDrawList {
        self.flush_active();
        self.draw_list
    }
}

#[cfg(test)]
mod border_geometry_tests {
    use super::*;
    use acacia_ui_style::{Color, Corners, Sides};

    fn opaque(r: f32, g: f32, b: f32) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    fn px(v: f32) -> LengthPercentage {
        LengthPercentage::Px(v)
    }

    #[test]
    fn per_side_widths_and_colors_paint_as_four_squared_edges() {
        let style = ComputedStyle {
            border_width: Sides {
                top: px(1.0),
                right: px(2.0),
                bottom: px(3.0),
                left: px(4.0),
            },
            border_color: Sides {
                top: opaque(1.0, 0.0, 0.0),
                right: opaque(0.0, 1.0, 0.0),
                bottom: opaque(0.0, 0.0, 1.0),
                left: opaque(1.0, 1.0, 0.0),
            },
            ..Default::default()
        };

        let mut rects = Vec::new();
        emit_borders_to_geo(&style, 0.0, 0.0, 100.0, 50.0, 1.0, [0.0; 4], &mut rects);

        // No radius, differing colours -> four per-side edge rects (top, bottom,
        // left, right), each carrying its own colour and squared corners.
        assert_eq!(rects.len(), 4);

        let top = rects[0];
        assert_eq!(top.position, [0.0, 0.0]);
        assert_eq!(top.size, [100.0, 1.0]);
        assert_eq!(top.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(top.corner_radii, [0.0; 4]);
        assert_eq!(top.border_widths, [0.0; 4]);

        let bottom = rects[1];
        assert_eq!(bottom.position, [0.0, 47.0]);
        assert_eq!(bottom.size, [100.0, 3.0]);
        assert_eq!(bottom.color, [0.0, 0.0, 1.0, 1.0]);

        // Left/right fill the inner height (50 - 1 - 3 = 46) between top/bottom.
        let left = rects[2];
        assert_eq!(left.position, [0.0, 1.0]);
        assert_eq!(left.size, [4.0, 46.0]);
        assert_eq!(left.color, [1.0, 1.0, 0.0, 1.0]);

        let right = rects[3];
        assert_eq!(right.position, [98.0, 1.0]);
        assert_eq!(right.size, [2.0, 46.0]);
        assert_eq!(right.color, [0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn uniform_colour_rounded_border_is_one_ring_with_per_side_widths() {
        let style = ComputedStyle {
            border_width: Sides {
                top: px(2.0),
                right: px(4.0),
                bottom: px(6.0),
                left: px(8.0),
            },
            border_color: Sides::all(opaque(0.2, 0.4, 0.6)),
            ..Default::default()
        };

        let mut rects = Vec::new();
        let radii = [10.0, 12.0, 14.0, 16.0];
        emit_borders_to_geo(&style, 5.0, 7.0, 100.0, 80.0, 1.0, radii, &mut rects);

        assert_eq!(rects.len(), 1);
        let ring = rects[0];
        assert_eq!(ring.position, [5.0, 7.0]);
        assert_eq!(ring.size, [100.0, 80.0]);
        assert_eq!(ring.color, [0.2, 0.4, 0.6, 1.0]);
        // Outer radii preserved per corner; per-side widths reach the shader.
        assert_eq!(ring.corner_radii, radii);
        assert_eq!(ring.border_widths, [2.0, 4.0, 6.0, 8.0]);
    }

    #[test]
    fn rounded_ring_zeroes_transparent_side_widths() {
        let color = opaque(0.2, 0.4, 0.6);
        let mut transparent = color;
        transparent.a = 0.0;
        let style = ComputedStyle {
            border_width: Sides::all(px(4.0)),
            border_color: Sides {
                top: color,
                right: transparent,
                bottom: color,
                left: transparent,
            },
            ..Default::default()
        };

        let mut rects = Vec::new();
        emit_borders_to_geo(&style, 0.0, 0.0, 100.0, 50.0, 1.0, [8.0; 4], &mut rects);

        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].border_widths, [4.0, 0.0, 4.0, 0.0]);
    }

    #[test]
    fn mixed_colour_rounded_border_falls_back_to_squared_edges() {
        let style = ComputedStyle {
            border_width: Sides::all(px(2.0)),
            border_color: Sides {
                top: opaque(1.0, 0.0, 0.0),
                right: opaque(0.0, 1.0, 0.0),
                bottom: opaque(1.0, 0.0, 0.0),
                left: opaque(0.0, 1.0, 0.0),
            },
            ..Default::default()
        };

        let mut rects = Vec::new();
        emit_borders_to_geo(&style, 0.0, 0.0, 40.0, 40.0, 1.0, [8.0; 4], &mut rects);

        // Differing colours can't be a single ring; documented v1 approximation
        // renders squared per-side edges.
        assert_eq!(rects.len(), 4);
        assert!(rects.iter().all(|r| r.corner_radii == [0.0; 4]));
        assert!(rects.iter().all(|r| r.border_widths == [0.0; 4]));
    }

    #[test]
    fn opacity_scales_border_alpha() {
        let style = ComputedStyle {
            border_width: Sides::all(px(2.0)),
            border_color: Sides::all(opaque(1.0, 1.0, 1.0)),
            ..Default::default()
        };
        let mut rects = Vec::new();
        emit_borders_to_geo(&style, 0.0, 0.0, 20.0, 20.0, 0.5, [4.0; 4], &mut rects);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].color[3], 0.5);
    }

    #[test]
    fn zero_width_border_emits_nothing() {
        let style = ComputedStyle {
            border_width: Sides::all(px(0.0)),
            ..Default::default()
        };
        let mut rects = Vec::new();
        emit_borders_to_geo(&style, 0.0, 0.0, 20.0, 20.0, 1.0, [4.0; 4], &mut rects);
        assert!(rects.is_empty());
    }

    #[test]
    fn fully_transparent_border_colour_emits_nothing() {
        let style = ComputedStyle {
            border_width: Sides::all(px(2.0)),
            border_color: Sides::all(Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }),
            ..Default::default()
        };
        let mut rects = Vec::new();
        emit_borders_to_geo(&style, 0.0, 0.0, 20.0, 20.0, 1.0, [4.0; 4], &mut rects);
        assert!(rects.is_empty());
    }

    #[test]
    fn constrained_radii_within_box_are_unchanged() {
        let style = ComputedStyle {
            border_radius: Corners {
                top_left: px(4.0),
                top_right: px(6.0),
                bottom_right: px(8.0),
                bottom_left: px(10.0),
            },
            ..Default::default()
        };
        let radii = constrained_corner_radii(&style, 100.0, 100.0);
        assert_eq!(radii, [4.0, 6.0, 8.0, 10.0]);
    }

    #[test]
    fn constrained_radii_scale_by_single_factor_on_horizontal_overlap() {
        // Top edge: tl + tr = 120 > width 100 -> factor 100/120 applied to all.
        let style = ComputedStyle {
            border_radius: Corners::all(px(60.0)),
            ..Default::default()
        };
        let radii = constrained_corner_radii(&style, 100.0, 100.0);
        let expected = 60.0 * (100.0f32 / 120.0);
        for r in radii {
            assert!((r - expected).abs() < 1e-4, "got {r}, expected {expected}");
        }
    }

    #[test]
    fn constrained_radii_scale_uses_the_tightest_edge() {
        // No horizontal overflow (width 200) but height 40 forces the vertical
        // edges to scale: tl + bl = 60 > 40 -> factor 40/60.
        let style = ComputedStyle {
            border_radius: Corners::all(px(30.0)),
            ..Default::default()
        };
        let radii = constrained_corner_radii(&style, 200.0, 40.0);
        let expected = 30.0 * (40.0f32 / 60.0);
        for r in radii {
            assert!((r - expected).abs() < 1e-4, "got {r}, expected {expected}");
        }
    }

    #[test]
    fn constrained_radii_percent_resolves_against_width() {
        // 10% of width 200 = 20 per corner; box tall enough that none overflow.
        let style = ComputedStyle {
            border_radius: Corners::all(LengthPercentage::Percent(10.0)),
            ..Default::default()
        };
        let radii = constrained_corner_radii(&style, 200.0, 200.0);
        assert_eq!(radii, [20.0, 20.0, 20.0, 20.0]);
    }
}

#[cfg(test)]
mod selection_highlight_tests {
    use super::*;

    #[test]
    fn selection_highlight_emits_four_edge_rects_in_layout_space() {
        let mut builder = DrawListBuilder::new();
        let color = [1.0, 0.5, 0.25, 0.9];
        push_selection_highlight(&mut builder, [10.0, 20.0, 80.0, 48.0], color, 2.0);
        let list = builder.finish();

        assert_eq!(list.rect_instances.len(), 4);
        assert!(list.rect_instances.iter().all(|rect| rect.color == color));
        // Top and bottom span the full width; left and right fill the inner
        // height so no corner is double-blended.
        assert_eq!(list.rect_instances[0].position, [10.0, 20.0]);
        assert_eq!(list.rect_instances[0].size, [80.0, 2.0]);
        assert_eq!(list.rect_instances[1].position, [10.0, 66.0]);
        assert_eq!(list.rect_instances[1].size, [80.0, 2.0]);
        assert_eq!(list.rect_instances[2].position, [10.0, 22.0]);
        assert_eq!(list.rect_instances[2].size, [2.0, 44.0]);
        assert_eq!(list.rect_instances[3].position, [88.0, 22.0]);
        assert_eq!(list.rect_instances[3].size, [2.0, 44.0]);
    }

    #[test]
    fn selection_highlight_skips_degenerate_geometry() {
        let mut zero_width = DrawListBuilder::new();
        push_selection_highlight(&mut zero_width, [0.0, 0.0, 0.0, 10.0], [1.0; 4], 2.0);
        assert!(zero_width.finish().rect_instances.is_empty());

        let mut zero_thickness = DrawListBuilder::new();
        push_selection_highlight(&mut zero_thickness, [0.0, 0.0, 10.0, 10.0], [1.0; 4], 0.0);
        assert!(zero_thickness.finish().rect_instances.is_empty());
    }
}

use super::*;
use acacia_ui_mount::systems::geometry::clip_path::transform_clip_shape;

use acacia_ui_api::UIBlendMode;

use acacia_ui_mount::systems::controls::field_scroll;
use acacia_ui_mount::systems::coordinates::{NodeCoordinates, field_clip_rect, field_text_rect};

/// What the node at `idx` presents as its own content.
///
/// A package's attached surface outranks an authored `src`: the element was
/// given that surface at runtime precisely to stand in for whatever it was
/// authored with.
fn replaced_image<'a>(view: MountedDom<'a>, idx: u32) -> ReplacedImage<'a> {
    if let Some(source) = view.image_source(idx) {
        return ReplacedImage::Package(source, view.image_placement(idx));
    }
    // A `src` naming a vector image is filled as paths, never sampled.
    if view.node(idx).tag != "img"
        || view
            .live_node(idx)
            .is_some_and(|live| live.state().vector_image.is_some())
    {
        return ReplacedImage::None;
    }
    match view.value(idx, "src") {
        Some(src) => ReplacedImage::Asset(src),
        None => ReplacedImage::None,
    }
}

pub(super) fn mask_placement(
    style: &ComputedStyle,
    coordinates: NodeCoordinates,
    cb_width: f32,
    base: Option<acacia_ui_style::Transform>,
) -> Option<UIMaskPlacement> {
    match &style.mask_image {
        BackgroundImage::None => return None,
        BackgroundImage::Url(key) if key.is_empty() => return None,
        BackgroundImage::Url(_) | BackgroundImage::Gradient(_) => {}
    }
    let layout = &coordinates.border_box;
    let to_arr = |r: acacia_core::Rect| [r.x, r.y, r.width, r.height];
    let local_origin = to_arr(paint_box(style, style.mask_origin, layout, cb_width).rect);
    let local_clip = match style.mask_clip {
        MaskClip::BorderBox => Some(to_arr(*layout)),
        MaskClip::PaddingBox => Some(to_arr(padding_paint_box(style, layout, cb_width).rect)),
        MaskClip::ContentBox => Some(to_arr(content_paint_box(style, layout, cb_width).rect)),
        MaskClip::NoClip => None,
    };
    let total = match base {
        Some(base) => coordinates.transform.then(base),
        None => coordinates.transform,
    };
    let inverse = total.flattened().inverse()?;
    Some(UIMaskPlacement {
        local_origin,
        local_clip,
        canvas_to_local: inverse.matrix(),
        layout: ui_mask_image_layout(style),
    })
}

pub(super) fn mask_gradient_tile_size(placement: &UIMaskPlacement) -> [f32; 2] {
    let origin_size = [placement.local_origin[2], placement.local_origin[3]];
    placement.layout.tile_size(origin_size, origin_size)
}

/// What masks the subtree of a box carrying `style`, when one was authored.
///
/// `match-source` is answered here rather than in the cascade because it is a
/// question about the source rather than about the declaration: every mask
/// this engine can name is a raster image or a gradient, and CSS reads the
/// alpha of both. The key names the image exactly as a background image's
/// does, so one image used as both is resolved and uploaded once. A gradient
/// is rasterized at the concrete `mask-size` resolved against `mask-origin`.
fn mask_effect(style: &ComputedStyle, gradient_size: [f32; 2]) -> Option<UIEffect> {
    let source = match &style.mask_image {
        BackgroundImage::None => return None,
        BackgroundImage::Url(key) if key.is_empty() => return None,
        BackgroundImage::Url(key) => UIMaskSource::Image(UIImageSource::Asset(key.clone())),
        BackgroundImage::Gradient(gradient) => super::background::gradient_mask(gradient, gradient_size)?,
    };
    let mode = match style.mask_mode {
        MaskMode::Luminance => UIMaskMode::Luminance,
        MaskMode::Alpha | MaskMode::MatchSource => UIMaskMode::Alpha,
    };
    Some(UIEffect::Mask { source, mode })
}

/// What the subtree of a box carrying `style` is put through as a whole, and
/// how far outside its own boxes the result reaches.
///
/// CSS filters what the box drew, masks the filtered result and blends what
/// survives onto the backdrop, so the filter functions come first, the mask
/// reads what they produced, and the blend is last. The reach is
/// asked of the style crate rather than worked out here, because how far a
/// blur reads is a fact about the operation and not about the walk: paint is
/// handed the distance already, and carries the radius only to blur by it.
pub(super) fn material_effect(
    view: MountedDom<'_>,
    idx: u32,
    style: &ComputedStyle,
    element_rect: [f32; 4],
    opacity: f32,
) -> Option<UIEffect> {
    let material = match view.material_source(idx) {
        acacia_ui_style::MaterialSource::None => return None,
        acacia_ui_style::MaterialSource::Url(key) if key.is_empty() => return None,
        acacia_ui_style::MaterialSource::Url(key) => acacia_ui_paint::UIMaterialRef::Key(key),
        acacia_ui_style::MaterialSource::Asset(id) => acacia_ui_paint::UIMaterialRef::Asset(id),
    };
    let properties = style
        .material_properties
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    Some(UIEffect::Shader(acacia_ui_paint::UIShaderEffect {
        material,
        element_rect,
        opacity,
        properties,
    }))
}

pub(super) fn subtree_effects(
    style: &ComputedStyle,
    border_box: [f32; 2],
    material: Option<UIEffect>,
) -> (f32, Vec<UIEffect>) {
    let mut chain: Vec<UIEffect> = material.into_iter().collect();
    chain.extend(style.filter.ops().iter().map(|op| paint_filter_op(op, style.color)));
    chain.extend(mask_effect(style, border_box));
    chain.extend(blend_effect(style.mix_blend_mode));
    (style.filter.reach(), chain)
}

/// How the subtree is laid onto its backdrop, when that is anything but the
/// plain OVER every box gets unasked: a normal blend isolates nothing.
fn blend_effect(mode: UIBlendMode) -> Option<UIEffect> {
    (mode != UIBlendMode::Normal).then_some(UIEffect::Blend(mode))
}

/// The same operation in paint's own vocabulary, with `current` the colour the
/// element's text paints in.
///
/// A drop shadow's blur is a radius as a box shadow's is, so it is half the
/// deviation paint blurs by, and its colour crosses into linear here like
/// every other colour paint is handed.
pub(super) fn paint_filter_op(op: &FilterOp, current: Color) -> UIEffect {
    match *op {
        FilterOp::Blur(radius) => UIEffect::Blur(radius),
        FilterOp::Brightness(amount) => UIEffect::ColorMatrix(UIColorMatrix::brightness(amount)),
        FilterOp::Contrast(amount) => UIEffect::ColorMatrix(UIColorMatrix::contrast(amount)),
        FilterOp::Grayscale(amount) => UIEffect::ColorMatrix(UIColorMatrix::grayscale(amount)),
        FilterOp::Opacity(amount) => UIEffect::ColorMatrix(UIColorMatrix::opacity(amount)),
        FilterOp::Saturate(amount) => UIEffect::ColorMatrix(UIColorMatrix::saturate(amount)),
        FilterOp::Sepia(amount) => UIEffect::ColorMatrix(UIColorMatrix::sepia(amount)),
        FilterOp::Invert(amount) => UIEffect::ColorMatrix(UIColorMatrix::invert(amount)),
        FilterOp::HueRotate(angle) => UIEffect::ColorMatrix(UIColorMatrix::hue_rotate(angle.radians())),
        FilterOp::DropShadow(shadow) => UIEffect::DropShadow {
            offset: [shadow.offset_x, shadow.offset_y],
            deviation: shadow.deviation(),
            color: super::linear_rgba(shadow.color.resolve(current), 1.0),
        },
    }
}

pub(super) fn paint_backdrop(
    style: &ComputedStyle,
    coordinates: NodeCoordinates,
    opacity: f32,
    builder: &mut DrawListBuilder,
) {
    paint_backdrop_in_rect(style, coordinates.border_box, coordinates.transform, opacity, builder);
}

pub(super) fn paint_backdrop_in_rect(
    style: &ComputedStyle,
    layout: acacia_core::Rect,
    transform: acacia_ui_style::Transform,
    opacity: f32,
    builder: &mut DrawListBuilder,
) {
    if style.backdrop_filter.is_none() || opacity <= 0.0 {
        return;
    }
    let border = [layout.x, layout.y, layout.width, layout.height];
    builder.set_transform((!transform.is_identity()).then(|| transform.matrix()));
    builder.push_clip_shape(transform_clip_shape(
        ClipShape::rounded_rect(
            border,
            super::constrained_elliptical_corner_radii(style, layout.width, layout.height),
        ),
        transform,
    ));
    let shape = clip_path_shape(style, border).map(|shape| transform_clip_shape(shape, transform));
    let shape_pushed = shape.is_some();
    if let Some(shape) = shape {
        builder.push_clip_shape(shape);
    }
    // The backdrop is the chain's source, and the box's own opacity is the
    // last thing done to what the filters made of it.
    let mut chain = vec![UIEffect::Backdrop];
    chain.extend(
        style
            .backdrop_filter
            .ops()
            .iter()
            .map(|op| paint_filter_op(op, style.color)),
    );
    if opacity < 1.0 {
        chain.push(UIEffect::ColorMatrix(UIColorMatrix::opacity(opacity)));
    }
    builder.push_layer(style.backdrop_filter.reach(), chain);
    builder.grow_layers(transform.map_rect(border));
    builder.pop_layer();
    if shape_pushed {
        builder.pop_clip();
    }
    builder.pop_clip();
}

/// The style the fragment of an inline box on one of its lines is painted
/// with, when it differs from the box's: under `box-decoration-break:
/// slice` the box is drawn unbroken and cut at its line breaks, so only its
/// first fragment has its start edge and only its last its end edge (CSS
/// Fragmentation 3 §5.4).
fn sliced_fragment_style(
    style: &acacia_ui_style::ComputedStyle,
    first: bool,
    last: bool,
) -> Option<acacia_ui_style::ComputedStyle> {
    if style.box_decoration_break != acacia_ui_style::BoxDecorationBreak::Slice || (first && last) {
        return None;
    }
    let (keeps_left, keeps_right) = match style.direction {
        acacia_ui_style::Direction::Ltr => (first, last),
        acacia_ui_style::Direction::Rtl => (last, first),
    };
    let zero = acacia_ui_style::LengthPercentage::Px(0.0);
    let mut sliced = style.clone();
    if !keeps_left {
        sliced.border_width.left = zero;
        sliced.padding.left = zero;
        sliced.border_radius.top_left = zero;
        sliced.border_radius.bottom_left = zero;
        sliced.border_radius_y.top_left = zero;
        sliced.border_radius_y.bottom_left = zero;
    }
    if !keeps_right {
        sliced.border_width.right = zero;
        sliced.padding.right = zero;
        sliced.border_radius.top_right = zero;
        sliced.border_radius.bottom_right = zero;
        sliced.border_radius_y.top_right = zero;
        sliced.border_radius_y.bottom_right = zero;
    }
    Some(sliced)
}

/// Append the surfaces of the inline boxes the generated content of `idx`
/// forms in its lines: each fragment's background, border and shadow, cut
/// like any inline box's. Their text is part of `idx`'s own shape.
fn append_inline_generated_boxes(
    geometry: &mut NodeGeometry,
    inline_layout: &acacia_ui_mount::canvas_state::InlineLayoutState,
    idx: u32,
    absolute_layout: &acacia_core::Rect,
    cb_width: f32,
    opacity: f32,
) {
    for slot in PseudoElement::BOXES {
        let Some(style) = inline_layout.inline_pseudo_style(idx, slot) else {
            continue;
        };
        if style.visibility != Visibility::Visible {
            continue;
        }
        let fragments = inline_layout.generated_fragments(idx, slot);
        let last = fragments.len().saturating_sub(1);
        for (index, fragment) in fragments.iter().enumerate() {
            let fragment_layout = acacia_core::Rect {
                x: absolute_layout.x + fragment.x,
                y: absolute_layout.y + fragment.y,
                width: fragment.width,
                height: fragment.height,
            };
            let sliced = sliced_fragment_style(style, index == 0, index == last);
            geometry.append(emit_node_geometry_with_opacity(
                sliced.as_ref().unwrap_or(style),
                &fragment_layout,
                cb_width,
                None,
                opacity,
                TextPositioning::Flow,
                None,
                ReplacedImage::None,
                None,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_cached_node_geometry(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &acacia_ui_mount::canvas_state::InlineLayoutState,
    shaped_text: &HashMap<u32, ShapedText>,
    idx: u32,
    absolute_layout: &acacia_core::Rect,
    opacity: f32,
    text_color: Option<Color>,
    selected: Option<&SelectedRun>,
    scroll: [f32; 2],
) -> NodeGeometry {
    let node = view.node(idx);
    let replaced = replaced_image(view, idx);
    let positioned = if inline_layout.manages(idx) || inline_layout.contexts.contains_key(&idx) {
        TextPositioning::Positioned
    } else {
        TextPositioning::Flow
    };
    let cb_width = containing_block_width(view, layout_tree, idx, absolute_layout.width);
    let fragments = inline_layout.fragments(idx);
    if node.is_element() && inline_layout.manages(idx) && !fragments.is_empty() {
        let mut geometry = NodeGeometry {
            cb_width,
            ..NodeGeometry::default()
        };
        let style = view.style(idx);
        let last = fragments.len() - 1;
        for (index, fragment) in fragments.iter().enumerate() {
            let fragment_layout = acacia_core::Rect {
                x: absolute_layout.x + fragment.x,
                y: absolute_layout.y + fragment.y,
                width: fragment.width,
                height: fragment.height,
            };
            let sliced = sliced_fragment_style(style, index == 0, index == last);
            geometry.append(emit_node_geometry_with_opacity(
                sliced.as_ref().unwrap_or(style),
                &fragment_layout,
                cb_width,
                None,
                opacity,
                TextPositioning::Flow,
                None,
                replaced,
                None,
            ));
        }
        append_inline_generated_boxes(&mut geometry, inline_layout, idx, absolute_layout, cb_width, opacity);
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
        let own_text = acacia_ui_mount::systems::controls::is_text_input(view, idx)
            || acacia_ui_mount::systems::controls::select::is_select(view, idx);
        let shaped = shaped_text.get(&idx);
        let table = super::table::table_paint(view, layout_tree, idx, absolute_layout, opacity);
        let paint_style = table
            .as_ref()
            .and_then(|table| table.style.as_ref())
            .unwrap_or(view.style(idx));
        let paint_layout = table.as_ref().map_or(absolute_layout, |table| &table.layout);
        let mut geometry = emit_node_geometry_with_opacity(
            paint_style,
            paint_layout,
            cb_width,
            if own_text { None } else { shaped },
            opacity,
            positioned,
            text_color,
            replaced,
            selected,
        );
        if let Some(table) = table {
            for (segment, border) in table.segments {
                if let Some(border) = border {
                    geometry.rect_borders.insert(geometry.rects.len(), border);
                }
                geometry.rects.push(segment);
            }
        }
        append_inline_generated_boxes(&mut geometry, inline_layout, idx, absolute_layout, cb_width, opacity);
        super::path::append_path(&mut geometry, view, layout_tree, idx, absolute_layout, opacity);
        super::draw::append_draw_list(&mut geometry, view, idx, absolute_layout, opacity);
        super::vector::append_vector_image(&mut geometry, view, layout_tree, idx, absolute_layout, opacity);
        if let (true, Some(shaped), Some(node)) = (
            own_text,
            shaped,
            view.live_node(idx).and_then(|live| live.state().taffy_node),
        ) {
            let content = field_text_rect(view, layout_tree, idx, node, *absolute_layout);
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

/// Ensure the geometry cache holds up-to-date primitives for `idx`, emitting
/// at `1.0` opacity whenever compositor promotion, materials, or CSS opacity
/// could isolate or rescale the node on replay.
pub(super) fn prepare_node_geometry(
    ctx: &mut super::stacking::PaintContext<'_, '_>,
    idx: u32,
    absolute_layout: acacia_core::Rect,
    has_material: bool,
    promoted: Option<f32>,
    hidden: bool,
) {
    let cb_width = containing_block_width(ctx.view, ctx.layout_tree, idx, absolute_layout.width);
    let Some(live) = ctx.view.live_node(idx) else {
        return;
    };
    if !live.state().dirty.intersects(DirtyFlags::PAINT_DIRTY)
        && ctx
            .cache
            .get(idx)
            .is_some_and(|geo| (geo.cb_width - cb_width).abs() <= f32::EPSILON)
    {
        return;
    }
    let view = ctx.view;
    let layout_tree = ctx.layout_tree;
    let inline_layout = ctx.inline_layout;
    let shaped_text = ctx.shaped_text;
    let shaped_text_keys = ctx.shaped_text_keys;
    let style = view.style(idx);

    let geometry = if hidden {
        NodeGeometry::default()
    } else {
        let direct_text = view.direct_text_nodes(idx).next();
        let placeholder = acacia_ui_mount::systems::controls::placeholder_display_text(view, idx);
        let placeholder_color = placeholder
            .map(|_| acacia_ui_mount::systems::controls::placeholder_color(style, live.state().placeholder_color));
        let field = ctx.focused_field.filter(|_| ctx.focused_node == Some(idx));
        let selection = field.map_or_else(TextSelection::default, |field| field.selection());
        let active_composition = field.and_then(TextFieldState::composition);
        let control_shape_node = if !acacia_ui_mount::systems::controls::is_text_input(view, idx) {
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
        let composed_from = selection.range().start;
        let mut control_caret =
            active_composition.map_or_else(|| selection.caret(), |active| active.display_caret(composed_from));
        let mut control_selection = match active_composition {
            Some(active) => active
                .display_clause(composed_from)
                .unwrap_or(control_caret..control_caret),
            None => selection.range(),
        };
        let mut composition_range = active_composition.map(|active| active.display_range(composed_from));
        if acacia_ui_mount::systems::controls::field_variant::is_password(view, idx) {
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
        let selected_run = live
            .state()
            .selection_style
            .and_then(|fragment| fragment.color)
            .filter(|_| {
                acacia_ui_mount::systems::controls::is_text_input(view, idx)
                    && ctx.focused_node == Some(idx)
                    && !control_selection.is_empty()
            })
            .map(|color| SelectedRun {
                range: control_selection.clone(),
                color,
            });
        let text_input_paint = acacia_ui_mount::systems::controls::TextInputPaintState {
            shaped: control_shaped,
            display_shaped: shaped_text.get(&idx).or(control_shaped),
            text: control_text,
            focused: ctx.focused_node == Some(idx),
            caret: control_caret,
            caret_shown: ctx.caret_shown,
            selection: control_selection,
            composition_range,
            clip: live
                .state()
                .taffy_node
                .and_then(|node| field_clip_rect(view, layout_tree, idx, node, absolute_layout)),
        };

        let emitted_at = if has_material || promoted.is_some() || style.opacity < 1.0 {
            1.0
        } else {
            style.opacity
        };
        let text_layout = live.state().taffy_node.map_or(absolute_layout, |node| {
            field_text_rect(view, layout_tree, idx, node, absolute_layout)
        });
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
        acacia_ui_mount::systems::controls::append_control_parts(
            &mut geometry,
            view,
            idx,
            &absolute_layout,
            &field_scroll::scrolled(&text_layout, scroll),
            text_input_paint,
            emitted_at,
        );
        for part in acacia_ui_mount::systems::controls::control_part_boxes(
            view,
            idx,
            &absolute_layout,
            &text_layout,
            emitted_at,
        ) {
            let part_geo = emit_node_geometry_with_opacity(
                &part.style,
                &part.layout,
                text_layout.width,
                None,
                part.opacity,
                TextPositioning::Flow,
                None,
                ReplacedImage::None,
                None,
            );
            geometry.control_parts.push(ControlPartGeometry {
                style: Box::new(part.style),
                layout: part.layout,
                geometry: Box::new(part_geo),
            });
        }
        acacia_ui_mount::systems::controls::split::append(
            view,
            layout_tree,
            idx,
            absolute_layout,
            emitted_at,
            &mut geometry,
        );
        acacia_ui_mount::systems::controls::panels::append_details_content(
            view,
            layout_tree,
            idx,
            absolute_layout,
            emitted_at,
            &mut geometry,
        );
        geometry
    };
    ctx.cache.insert(idx, geometry);
}

/// Walk the document tree in CSS 2.1 Appendix E 7-step paint order, using the
/// geometry cache for incremental updates.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_node_cached(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &acacia_ui_mount::canvas_state::InlineLayoutState,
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
    mounts: &mut super::mount::Mounts<'_>,
    builder: &mut DrawListBuilder,
) {
    let mut ctx = super::stacking::PaintContext {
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
        mounts,
    };
    super::stacking::paint_root_stacking_context(&mut ctx, idx, space, builder);
}

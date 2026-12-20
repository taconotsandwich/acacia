use crate::canvas_state::TextMeasureKey;
use crate::mounted::generated::{GeneratedBox, GeneratedBoxes};
use crate::mounted::{MountedDom, MountedUIInstance, line_height_in};
use acacia_text::{
    BreakPolicy, ClassedRange, FontMetricsSource, FontSystem, InlineFragment, InlinePreparation, LineOverflow,
    ShapedText, TextAttributes, TextShaper, fitted_size, prepare_inline_fragments,
};
use acacia_text::{Direction, FontStyle, RangeClass};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ComputedStyle, Display, LengthPercentage, Overflow, TextFit, TextOverflow};
use std::collections::{HashMap, hash_map::Entry};

/// Round a candidate width to the nearest pixel for measure-cache keying.
/// 1px granularity keeps the cache small while staying visually exact (sub-pixel
/// wrap-width differences do not change line breaks).
pub fn width_bucket(width: f32) -> u32 {
    width.round().max(0.0) as u32
}

/// The key a shape of `text` at `width_bucket` is cached under.
///
/// `direction` and `overflow` are the block container's, not this node's: both
/// are decided by the box the lines are laid out in, which for an inline
/// formatting context is not the node the text sits on. `line_height` is the
/// style's, in pixels, measured in the font the text is shaped in.
pub fn text_measure_key(
    node_index: u32,
    width_bucket: u32,
    text: &str,
    style: &ComputedStyle,
    line_height: f32,
    direction: Direction,
    overflow: LineOverflow,
) -> TextMeasureKey {
    TextMeasureKey {
        node_index,
        width_bucket,
        text: text.to_string(),
        font_family: style.font_family.clone(),
        font_size_bits: style.font_size.to_bits(),
        font_weight: style.font_weight,
        font_style: font_style(style),
        line_height_bits: line_height.to_bits(),
        letter_spacing_bits: style.letter_spacing.resolve().to_bits(),
        word_spacing_bits: style.word_spacing.resolve().to_bits(),
        white_space: style.white_space,
        text_transform: style.text_transform,
        language: style.language.clone(),
        breaks: break_policy(style),
        direction,
        elide_bucket: elide_bucket(overflow),
        text_fit: match style.text_fit {
            TextFit::None => None,
            TextFit::Fit {
                method,
                consistent,
                limit_percent,
            } => Some((method, consistent, limit_percent.map(f32::to_bits))),
        },
        unicode_bidi: style.unicode_bidi,
        text_align: style.text_align,
        text_indent_bits: [
            style.text_indent.resolve(0.0).to_bits(),
            style.text_indent.resolve(100.0).to_bits(),
        ],
        text_underline_offset_bits: resolve_underline_offset(style, style.font_size).map(f32::to_bits),
        range_weights: Vec::new(),
    }
}

pub(in crate::systems) fn resolve_underline_offset(style: &ComputedStyle, font_size: f32) -> Option<f32> {
    style.text_underline_offset.resolve_definite(font_size)
}

pub(in crate::systems) fn resolve_text_indent(style: &ComputedStyle, box_width: f32) -> f32 {
    if box_width.is_finite() {
        style.text_indent.resolve(box_width)
    } else {
        match style.text_indent {
            LengthPercentage::Px(px) => px,
            _ => 0.0,
        }
    }
}

/// The bucket an elision's box width keys under, or `None` when the lines were
/// not cut at all.
fn elide_bucket(overflow: LineOverflow) -> Option<u32> {
    match overflow {
        LineOverflow::Clip => None,
        LineOverflow::Ellipsis { width } => Some(width_bucket(width)),
    }
}

/// How the lines of a box `box_width` wide end under `text_overflow` and `overflow_x`.
pub(in crate::systems) fn line_overflow(
    text_overflow: TextOverflow,
    overflow_x: Overflow,
    box_width: f32,
) -> LineOverflow {
    if overflow_x == Overflow::Visible {
        return LineOverflow::Clip;
    }
    match text_overflow {
        TextOverflow::Clip => LineOverflow::Clip,
        TextOverflow::Ellipsis => LineOverflow::Ellipsis {
            width: box_width.max(0.0),
        },
    }
}

/// The `text-overflow` and `overflow-x` in force on a node's block container.
fn block_text_overflow(view: MountedDom<'_>, node: u32) -> (TextOverflow, Overflow) {
    let mut cur = view.parent(node);
    while let Some(id) = cur {
        let style = view.style(id);
        if style.display != Display::Inline || view.parent(id).is_none() {
            return (style.text_overflow, style.overflow().x);
        }
        cur = view.parent(id);
    }
    let style = view.style(node);
    (style.text_overflow, style.overflow().x)
}

/// The break policy a computed style shapes under.
fn break_policy(style: &ComputedStyle) -> BreakPolicy {
    BreakPolicy::resolve(style.white_space, style.overflow_wrap, style.word_break)
}

/// The slant a computed style shapes under.
pub(in crate::systems) fn font_style(style: &ComputedStyle) -> FontStyle {
    style.font_style
}

/// The base direction a computed style shapes under.
pub fn text_direction(style: &ComputedStyle) -> Direction {
    style.direction
}

/// The width text actually shapes at. A `white-space` mode that does not wrap
/// shapes unbounded, so its lines break only where the source says and its
/// intrinsic width is the width of its longest line.
///
/// Both the measure-cache key and the shape derive from this, so a bucketed key
/// never stands for a shape taken at a different width.
pub(in crate::systems) fn shaping_width(style: &ComputedStyle, available: f32) -> f32 {
    if style.white_space.wraps() {
        available
    } else {
        f32::INFINITY
    }
}

/// The width that decides a node's shape in a box `box_width` wide, which is
/// what its measure key buckets: the width it shapes at, or the box width when
/// `text-fit` picks its size against the box, which decides the shape of text
/// that shapes unbounded too.
fn deciding_width(style: &ComputedStyle, box_width: f32) -> f32 {
    if style.text_fit.is_active() {
        box_width
    } else {
        shaping_width(style, box_width)
    }
}

/// taffy measure hook for a single leaf. Text leaves shape at the candidate
/// width and report their intrinsic size; everything else reports `ZERO` so
/// taffy uses the node's own style.
///
/// The candidate width is `known.width` if taffy has already resolved it,
/// otherwise the definite `available.width`, otherwise unbounded.
#[allow(clippy::too_many_arguments)]
pub(in crate::systems) fn measure_text_node(
    view: MountedDom<'_>,
    generated: &GeneratedBoxes,
    measure_cache: &mut HashMap<TextMeasureKey, ShapedText>,
    font_system: Option<&mut FontSystem>,
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
    id: taffy::NodeId,
    ctx: Option<&mut acacia_ui_layout::UINodeData>,
) -> taffy::Size<f32> {
    let Some(ctx) = ctx else {
        return taffy::Size::ZERO;
    };
    let idx = ctx.dom_index;
    // A derived box is a leaf holding the text its `content` names, and the
    // layout node is what says it is one: the context it carries is its
    // owner's index, which the owner's own node carries too.
    let derived = generated.at_layout_node(id);
    if derived.is_none()
        && let Some(size) = super::replaced::text_field_size(view, idx)
    {
        ctx.measured_baseline = None;
        return taffy::Size {
            width: known.width.unwrap_or(size.width),
            height: known.height.unwrap_or(size.height),
        };
    }
    let (Some(text), style) = (match derived {
        Some(derived) => (derived.computed_style.content.text(), &derived.computed_style),
        None => (view.text(idx), view.style(idx)),
    }) else {
        ctx.measured_baseline = None;
        if derived.is_none()
            && let Some(intrinsic) = view.live_node(idx).and_then(|live| live.state().last_replaced_size)
        {
            return super::replaced::measure_replaced_size(view.style(idx), intrinsic, known, available);
        }
        return taffy::Size::ZERO;
    };

    if derived.is_some() && text.is_empty() {
        ctx.measured_baseline = None;
        return taffy::Size::ZERO;
    }

    let font_size = style.font_size;
    let line_height = view.line_height(style, font_size);

    // Resolve the width taffy wants us to wrap at.
    let max_width = known.width.unwrap_or(match available.width {
        taffy::AvailableSpace::Definite(w) => w,
        taffy::AvailableSpace::MinContent => 0.0,
        taffy::AvailableSpace::MaxContent => f32::INFINITY,
    });

    // Font not available yet: report a placeholder (no width, one line tall)
    // so layout can still run. The node is re-measured once the font arrives.
    let Some(font_system) = font_system else {
        ctx.measured_baseline = Some(font_size * 0.8);
        return taffy::Size {
            width: 0.0,
            height: line_height,
        };
    };

    // Measuring never cuts: `text-overflow` states what a line that does not
    // fit its box looks like, not how wide the text wants to be, so the size
    // reported here is the size of the whole text either way.
    let key = text_measure_key(
        idx,
        width_bucket(deciding_width(style, max_width)),
        text,
        style,
        line_height,
        text_direction(style),
        LineOverflow::Clip,
    );
    let shaped = match measure_cache.entry(key) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => entry.insert(shape_node_text(
            font_system,
            style,
            text,
            max_width,
            LineOverflow::Clip,
            &[],
            view.device_ratio(),
        )),
    };
    ctx.measured_baseline = shaped.lines.first().map(|line| line.y);
    taffy::Size {
        width: shaped.width.max(0.0),
        height: shaped.height.max(0.0),
    }
}

/// Shape `text` for a node at `max_width`. Produces a raw shape (correct
/// `width`/`height` and per-glyph advances); glyph atlas regions and UVs are
/// resolved separately by [`ui_text_shaping_system`] on the final shape, so
/// this must not bake in atlas offsets. Shared by the measure hook and the
/// post-layout final-width reshape.
///
/// A node laid out on its own is the only fragment in its own inline formatting
/// context, so it prepares alone under its own `white-space`. Text inside a
/// shared inline formatting context is prepared there instead, where
/// neighbouring fragments decide how white space collapses.
///
/// `box_width` is the width of the box the text is laid out in; the width it
/// shapes at is resolved from it through [`shaping_width`]. `device_ratio` is
/// the device pixels per layout pixel a `normal` line height is rounded to.
///
/// Under `text-fit` the size is searched for on whole lines, never on lines
/// `text-overflow` has cut: a cut line always fits its box, which would pick
/// the largest size every time. A text that overflows even at the smallest
/// size is shaped at it, and only then cut.
fn shape_node_text(
    font_system: &mut FontSystem,
    style: &ComputedStyle,
    text: &str,
    box_width: f32,
    overflow: LineOverflow,
    ranges: &[ClassedRange],
    device_ratio: f32,
) -> ShapedText {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::Shape(u32::MAX));
    let max_width = shaping_width(style, box_width);
    let Some((min, max)) = style.text_fit.size_bounds(style.font_size, box_width) else {
        return shape_at(
            font_system,
            style,
            text,
            style.font_size,
            max_width,
            box_width,
            overflow,
            ranges,
            device_ratio,
        );
    };
    let (size, whole) = fitted_size(
        min,
        max,
        |shaped: &ShapedText| shaped.width <= box_width,
        |size| {
            shape_at(
                font_system,
                style,
                text,
                size,
                max_width,
                box_width,
                LineOverflow::Clip,
                ranges,
                device_ratio,
            )
        },
    );
    match overflow {
        LineOverflow::Clip => whole,
        LineOverflow::Ellipsis { .. } => shape_at(
            font_system,
            style,
            text,
            size,
            max_width,
            box_width,
            overflow,
            ranges,
            device_ratio,
        ),
    }
}

/// Shape `text` at `font_size`, with the line height resolved against that
/// size at `device_ratio`, at `max_width`, with the runs of it `ranges` put
/// classes on. Each line's baseline is where the line box built on whole
/// device pixels holds it, as in an inline formatting context.
#[allow(clippy::too_many_arguments)]
fn shape_at(
    font_system: &mut FontSystem,
    style: &ComputedStyle,
    text: &str,
    font_size: f32,
    max_width: f32,
    box_width: f32,
    overflow: LineOverflow,
    ranges: &[ClassedRange],
    device_ratio: f32,
) -> ShapedText {
    let line_height = line_height_in(&font_system.metrics_source(), style, font_size, device_ratio);
    let family = style.font_family.clone();
    let weight = style.font_weight;
    let mut shaper = TextShaper::new(font_system, font_size, line_height);
    let prepared = prepare_inline_fragments(
        &[InlineFragment {
            text,
            white_space: style.white_space,
            text_transform: style.text_transform,
            language: style.language.as_deref(),
        }],
        InlinePreparation::default(),
    )
    .pop()
    .expect("one fragment prepares to one text");
    let attributes = TextAttributes {
        family: Some(family.as_str()),
        weight: Some(weight),
        style: font_style(style),
        letter_spacing: style.letter_spacing.resolve(),
        word_spacing: style.word_spacing.resolve(),
        breaks: break_policy(style),
        direction: text_direction(style),
        overflow,
        ranges,
        unicode_bidi: style.unicode_bidi,
        text_align: style.text_align,
        text_indent: resolve_text_indent(style, box_width),
        text_underline_offset: resolve_underline_offset(style, font_size),
        ..Default::default()
    };
    let mut shaped = shaper.shape(font_system, &prepared, attributes, max_width);
    crate::systems::inline_layout::geometry::place_baselines_on_device_pixels(&mut shaped, device_ratio);
    shaped
}

/// After layout settles, reshape any text node whose final layout width differs
/// from the width it was last shaped at, so the stored (paint-facing) shape
/// wraps at the node's actual box width.
pub(super) fn reshape_text_at_final_widths(state: &mut MountedUIInstance, font_system: &mut FontSystem) {
    let mut cursor = 0u32;
    while let Some(idx) = state.next_live_index(cursor) {
        cursor = idx + 1;
        if state.inline_layout.manages(idx) || state.inline_layout.contexts.contains_key(&idx) {
            continue;
        }
        let Some(taffy_id) = state.view().live_node(idx).and_then(|n| n.state().taffy_node) else {
            continue;
        };
        let Some(text) = state.text_at(idx).map(str::to_owned) else {
            continue;
        };
        let box_width = state.layout_tree.layout(taffy_id).width;
        let (text_ov, ov_x) = block_text_overflow(state.view(), idx);
        let overflow = line_overflow(text_ov, ov_x, box_width);
        let key = {
            let style = state.style(idx);
            text_measure_key(
                idx,
                width_bucket(deciding_width(style, box_width)),
                &text,
                style,
                state.view().line_height(style, style.font_size),
                text_direction(style),
                overflow,
            )
        };
        if state.shaped_text_keys.get(&idx) == Some(&key) {
            continue;
        }
        if let Some(shaped) = state.measure_cache.get(&key).cloned() {
            // Already shaped at this width during measurement; reuse it.
            state.shaped_text_keys.insert(idx, key);
            state.shaped_text_atlas_keys.remove(&idx);
            state.shaped_text.insert(idx, shaped);
            if let Some(mut live) = state.live_node_mut(idx) {
                live.mark_local(DirtyFlags::PAINT_DIRTY);
            }
            continue;
        }
        let shaped = shape_node_text(
            font_system,
            state.style(idx),
            &text,
            box_width,
            overflow,
            &[],
            state.device_ratio,
        );
        state.measure_cache.insert(key.clone(), shaped.clone());
        state.shaped_text_keys.insert(idx, key);
        state.shaped_text_atlas_keys.remove(&idx);
        state.shaped_text.insert(idx, shaped);
        if let Some(mut live) = state.live_node_mut(idx) {
            live.mark_local(DirtyFlags::PAINT_DIRTY);
        }
    }
}

/// Shape the display text a text input derives instead of storing in the DOM:
/// the IME composition while composing, otherwise the placeholder of an empty
/// field. The shape is stored under the control's own node index -- the slot the
/// paint path already reads for a control -- so derived text stays out of the
/// document, the control value, and the text a script reads back.
///
/// A control that derives nothing this frame drops any shape left over from the
/// state it was in before, which is what makes a placeholder disappear the
/// moment a value or a preedit takes the field's display.
pub(super) fn reshape_control_display_text(state: &mut MountedUIInstance, font_system: &mut FontSystem) {
    let mut cursor = 0u32;
    while let Some(control) = state.next_live_index(cursor) {
        cursor = control + 1;
        if !crate::systems::controls::is_text_input(state.view(), control)
            && !crate::systems::controls::select::is_select(state.view(), control)
        {
            continue;
        }
        let Some(display) = crate::systems::controls::control_display_text(state, control) else {
            crate::systems::controls::remove_control_display_shape(state, control);
            continue;
        };
        let Some(taffy_id) = state.view().live_node(control).and_then(|n| n.state().taffy_node) else {
            continue;
        };
        let box_width = state.layout_tree.content_box(taffy_id).0;
        let mut field_style = state.style(control).clone();
        field_style.white_space = if crate::systems::controls::field_variant::is_multiline(state.view(), control) {
            acacia_text::WhiteSpace::PreWrap
        } else {
            acacia_text::WhiteSpace::Pre
        };
        let style = &field_style;
        // A control is the block container of the text it derives, so it states
        // its own `text-overflow` rather than reading a parent's.
        let overflow = line_overflow(style.text_overflow, style.overflow().x, box_width);
        let ranges = crate::systems::controls::control_display_ranges(state, control);
        let mut key = text_measure_key(
            control,
            width_bucket(deciding_width(style, box_width)),
            &display,
            style,
            state.view().line_height(style, style.font_size),
            text_direction(style),
            overflow,
        );
        key.range_weights = ranges
            .iter()
            .map(|range| (range.source.clone(), range.class.font_weight))
            .collect();
        // A range's colour and decoration are drawn rather than shaped, so a
        // class that changed only those keeps the shape and repaints it.
        let classes: Vec<RangeClass> = ranges.iter().map(|range| range.class).collect();
        if state.shaped_text_keys.get(&control) == Some(&key) {
            if let Some(shaped) = state.shaped_text.get_mut(&control)
                && shaped.ranges != classes
            {
                shaped.ranges = classes;
                if let Some(mut live) = state.live_node_mut(control) {
                    live.mark_dirty(DirtyFlags::PAINT_DIRTY);
                }
            }
            continue;
        }
        let mut shaped = state.measure_cache.get(&key).cloned().unwrap_or_else(|| {
            shape_node_text(
                font_system,
                style,
                &display,
                box_width,
                overflow,
                &ranges,
                state.device_ratio,
            )
        });
        shaped.ranges = classes;
        state.measure_cache.insert(key.clone(), shaped.clone());
        state.shaped_text_keys.insert(control, key);
        state.shaped_text_atlas_keys.remove(&control);
        state.shaped_text.insert(control, shaped);
        if let Some(mut live) = state.live_node_mut(control) {
            live.mark_dirty(DirtyFlags::PAINT_DIRTY);
        }
    }
}

/// What one derived box's text would be shaped from at `box_width`, or `None`
/// when the box holds no text to shape.
///
/// The box is the block container of its own content, so it answers for the
/// text with its own `text-overflow` and its own direction rather than reading
/// its owner's. The owner's index is what the key is filed under: a derived
/// box has no index of its own, and the key already carries the text and every
/// other thing that decides the shape, so two boxes that would shape alike
/// share one entry and two that would not never collide.
fn generated_shape_key(
    fonts: &FontMetricsSource,
    device_ratio: f32,
    owner: u32,
    derived: &GeneratedBox,
    box_width: f32,
) -> Option<TextMeasureKey> {
    let style = &derived.computed_style;
    let text = style.content.text()?;
    Some(text_measure_key(
        owner,
        width_bucket(deciding_width(style, box_width)),
        text,
        style,
        line_height_in(fonts, style, style.font_size, device_ratio),
        text_direction(style),
        line_overflow(style.text_overflow, style.overflow().x, box_width),
    ))
}

/// Shape the text every derived box holds, at the width the settled layout
/// gave the box.
///
/// A derived box is not a node, so its shape is kept on the box instead of in
/// the instance's shaped-text table, and the key it was shaped under is what
/// says whether it has to be shaped again. Nothing else about a box is
/// involved: a box whose text, font and width are all the ones it was last
/// shaped at keeps the glyphs it already has, atlas placement included.
pub(super) fn reshape_generated_content(state: &mut MountedUIInstance, font_system: &mut FontSystem) {
    let MountedUIInstance {
        generated,
        layout_tree,
        measure_cache,
        font_metrics,
        device_ratio,
        ..
    } = state;
    for (&(owner, _slot), derived) in generated.iter_mut() {
        // The width the measure hook was given, which is the box's content
        // box: shaping at the border box would wrap at a different width than
        // the size the layout was computed from.
        let box_width = layout_tree.content_box(derived.taffy_node).0;
        let key = generated_shape_key(font_metrics, *device_ratio, owner, derived, box_width);
        if derived.shape_key == key {
            continue;
        }
        let shaped = key.as_ref().map(|key| {
            measure_cache.get(key).cloned().unwrap_or_else(|| {
                let style = &derived.computed_style;
                let shaped = shape_node_text(
                    font_system,
                    style,
                    style.content.text().unwrap_or_default(),
                    box_width,
                    line_overflow(style.text_overflow, style.overflow().x, box_width),
                    &[],
                    *device_ratio,
                );
                measure_cache.insert(key.clone(), shaped.clone());
                shaped
            })
        });
        derived.shaped = shaped;
        derived.shape_key = key;
        // New glyphs have no regions in the atlas yet.
        derived.atlas_key = None;
    }
}

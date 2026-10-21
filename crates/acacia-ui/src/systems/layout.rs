use std::collections::{hash_map::Entry, HashMap};

use acacia_app::Time;
use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{
    ComputedStyle, Direction as AuthoredDirection, FontStyle as AuthoredFontStyle, TextOverflow,
};
use acacia_ui_text::{
    prepare_inline_fragments, BreakPolicy, Direction, FontStyle, FontSystem, InlineFragment,
    InlinePreparation, LineOverflow, ShapedText, TextAttributes, TextShaper,
};

use crate::canvas_state::TextMeasureKey;
use crate::containers;
use crate::mounted::generated::{GeneratedBox, GeneratedBoxes};
use crate::mounted::{MountedDom, MountedUiInstance, UiDocumentStore};

use super::style::{media_for_canvas, UiMediaPreferences};
use super::{mark_canvas_layout_dirty, ui_frame_context};

mod collections;
mod tables;
mod viewport;
mod visual_order;

pub(super) use viewport::{
    authoring_screen_camera_target, canvas_layout_size, canvas_size, canvas_window_placement,
    screen_camera_viewport_for_state, screen_camera_viewports_into, screen_space_rect,
    window_logical_sizes_into, window_safe_areas_into, window_scale_factors_into,
};
// The layout size is what this crate asks for; the viewport the canvas sits in
// is a step on the way to it, and only the tests read that step on its own.
#[cfg(test)]
pub(super) use viewport::canvas_viewport_size;

// ---------------------------------------------------------------------------
// Layout: run Taffy at the current viewport size
// ---------------------------------------------------------------------------

pub fn ui_layout_system(world: &mut World) {
    let frame_context = ui_frame_context(world);
    // A container query is answered between layout passes, which is a restyle,
    // so this system needs what a restyle needs: the surface the conditions
    // are asked on, and the clock a transition it starts is timed from.
    let time_secs = world.get_resource::<Time>().map_or(0.0, |t| t.total_secs());
    let preferences = world
        .get_resource::<UiMediaPreferences>()
        .map_or_else(UiMediaPreferences::default, |preferences| *preferences);

    // Text leaves shape themselves during layout via taffy's measure hook, so
    // the layout system borrows the FontSystem. It may be absent (e.g. before
    // the text subsystem is installed), in which case the measure closure
    // falls back to a font-less placeholder size.
    let resources = world.resources();
    let mut font_system = resources.borrow_mut::<FontSystem>();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    // A mounted canvas is laid out in a box its host lays out, so hosts go
    // first and each mounted canvas is placed just before it is laid out.
    for entity in super::mount::layout_order(&store) {
        super::mount::place(&mut store, entity, &frame_context, preferences, time_secs);
        let Some(state) = store.get_mut(entity) else {
            continue;
        };
        let Some((canvas_w, canvas_h)) = canvas_size(state, &frame_context) else {
            continue;
        };
        if layout_size_changed(state.last_layout_size, canvas_w, canvas_h) {
            mark_canvas_layout_dirty(state);
            state.last_layout_size = Some([canvas_w, canvas_h]);
        }
        if !state.any_dirty(DirtyFlags::LAYOUT_DIRTY) {
            continue;
        }
        super::scroll::invalidate_extents(state);

        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record_layout(state);

        // What each box that has scrolled is showing, measured against the
        // layout about to be replaced. Taken before the passes below move
        // anything, put back once they have stopped moving it.
        let anchors = state
            .pending_scroll_anchors
            .take()
            .unwrap_or_else(|| super::scroll::anchor::capture(state));

        // A `@container` rule reads a box this layout produces, so the two
        // settle against each other: lay the document out, let the boxes that
        // came out say which rules flipped, restyle what they reach, and lay
        // it out again until a pass changes no answer.
        let media = media_for_canvas(state, &frame_context, preferences);
        let mut history = Vec::new();
        loop {
            super::inline_layout::prepare_inline_layout_styles(
                state,
                font_system.as_deref_mut(),
                canvas_w,
            );
            visual_order::refresh_visual_order(state);
            collections::prepare(state);
            compute_canvas_layout(state, font_system.as_deref_mut(), canvas_w, canvas_h);
            if let Some(font_system) = font_system.as_deref_mut() {
                let max_passes = state.inline_layout.contexts.len() + 1;
                for _ in 0..max_passes {
                    let changed =
                        super::inline_layout::format_inline_layout(state, font_system, canvas_w);
                    if !changed {
                        break;
                    }
                    compute_canvas_layout(state, Some(font_system), canvas_w, canvas_h);
                }
            }
            let split_changed = super::controls::split::settle(state);
            let collection_changed = collections::settle(state);
            if split_changed || collection_changed {
                super::style::resolve_styles_for_canvas(state, media, time_secs);
                continue;
            }
            if !containers::settle(state, media, time_secs, &mut history) {
                break;
            }
        }

        // Once the document has stopped moving, every text node gets a shaped
        // result at its FINAL layout width (taffy may have probed a different
        // candidate width than the width the node ended up with).
        if let Some(font_system) = font_system.as_deref_mut() {
            reshape_text_at_final_widths(state, font_system);
            reshape_control_display_text(state, font_system);
            reshape_generated_content(state, font_system);
        }

        // Every box that had scrolled now holds the offset that keeps what it
        // was showing where it was, which is a different number whenever the
        // content above it changed size.
        super::scroll::anchor::restore(state, &anchors);

        state.geometry_cache.clear();
        // When the font system was unavailable, text leaves only got a
        // fallback size and controls derived no display shape at all. Keep
        // those nodes LAYOUT_DIRTY so layout + measure rerun once the font
        // resource arrives; everything else clears.
        let font_missing = font_system.is_none();
        for i in 0..state.node_count() {
            let keep_dirty = font_missing
                && (state.text_at(i as u32).is_some()
                    || crate::systems::controls::control_display_text(state, i as u32).is_some());
            let node = &mut state.nodes[i];
            if node.dirty.intersects(DirtyFlags::LAYOUT_DIRTY) && !keep_dirty {
                node.dirty.remove(DirtyFlags::LAYOUT_DIRTY);
            }
            node.mark(DirtyFlags::PAINT_DIRTY);
        }
    }
}

fn compute_canvas_layout(
    state: &mut MountedUiInstance,
    mut font_system: Option<&mut FontSystem>,
    canvas_w: f32,
    canvas_h: f32,
) {
    super::scroll::invalidate_extents(state);
    let MountedUiInstance {
        dom,
        nodes,
        layout_tree,
        measure_cache,
        visual_order,
        generated,
        popups,
        text_fields,
        ..
    } = state;
    let view = MountedDom {
        dom,
        nodes: &nodes[..],
        visual_order,
        popups,
        text_fields,
    };
    layout_tree.compute_with_measure(canvas_w, canvas_h, |known, available, id, ctx, _style| {
        measure_text_node(
            view,
            generated,
            measure_cache,
            font_system.as_deref_mut(),
            known,
            available,
            id,
            ctx,
        )
    });
}

pub(super) fn layout_size_changed(last: Option<[f32; 2]>, width: f32, height: f32) -> bool {
    match last {
        Some([last_width, last_height]) => {
            (last_width - width).abs() > f32::EPSILON || (last_height - height).abs() > f32::EPSILON
        }
        None => true,
    }
}

/// Round a candidate width to the nearest pixel for measure-cache keying.
/// 1px granularity keeps the cache small while staying visually exact (sub-pixel
/// wrap-width differences do not change line breaks).
pub(super) fn width_bucket(width: f32) -> u32 {
    width.round().max(0.0) as u32
}

/// The key a shape of `text` at `width_bucket` is cached under.
///
/// `direction` and `overflow` are the block container's, not this node's: both
/// are decided by the box the lines are laid out in, which for an inline
/// formatting context is not the node the text sits on.
pub(super) fn text_measure_key(
    node_index: u32,
    width_bucket: u32,
    text: &str,
    style: &ComputedStyle,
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
        line_height_bits: style.line_height.resolve(style.font_size).to_bits(),
        letter_spacing_bits: style.letter_spacing.resolve().to_bits(),
        word_spacing_bits: style.word_spacing.resolve().to_bits(),
        white_space: style.white_space,
        text_transform: style.text_transform,
        breaks: break_policy(style),
        direction,
        elide_bucket: elide_bucket(overflow),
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

/// How the lines of a box `box_width` wide end under `text_overflow`.
pub(super) fn line_overflow(text_overflow: TextOverflow, box_width: f32) -> LineOverflow {
    match text_overflow {
        TextOverflow::Clip => LineOverflow::Clip,
        TextOverflow::Ellipsis => LineOverflow::Ellipsis {
            width: box_width.max(0.0),
        },
    }
}

/// The `text-overflow` in force on a node's lines. How a line ends is the
/// block container's decision, and the property does not inherit, so a text
/// node reads it from the element it flows in rather than from its own
/// computed style.
fn block_text_overflow(view: MountedDom<'_>, node: u32) -> TextOverflow {
    match view.parent(node) {
        Some(parent) => view.style(parent).text_overflow,
        None => view.style(node).text_overflow,
    }
}

/// The break policy a computed style shapes under.
fn break_policy(style: &ComputedStyle) -> BreakPolicy {
    BreakPolicy::resolve(style.white_space, style.overflow_wrap, style.word_break)
}

/// The slant a computed style shapes under.
///
/// Every authored slant names a face to select, so the mapping is one to one;
/// which face a family actually answers with is the font system's decision, not
/// this one's.
pub(super) fn font_style(style: &ComputedStyle) -> FontStyle {
    match style.font_style {
        AuthoredFontStyle::Normal => FontStyle::Normal,
        AuthoredFontStyle::Italic => FontStyle::Italic,
        AuthoredFontStyle::Oblique => FontStyle::Oblique,
    }
}

/// The base direction a computed style shapes under.
///
/// The authored `auto` is the shaper's own reading of the text, which is what
/// the engine did before the property existed, so the mapping is one to one.
pub(super) fn text_direction(style: &ComputedStyle) -> Direction {
    match style.direction {
        AuthoredDirection::Auto => Direction::Auto,
        AuthoredDirection::Ltr => Direction::Ltr,
        AuthoredDirection::Rtl => Direction::Rtl,
    }
}

/// The width text actually shapes at. A `white-space` mode that does not wrap
/// shapes unbounded, so its lines break only where the source says and its
/// intrinsic width is the width of its longest line.
///
/// Both the measure-cache key and the shape derive from this, so a bucketed key
/// never stands for a shape taken at a different width.
pub(super) fn shaping_width(style: &ComputedStyle, available: f32) -> f32 {
    if style.white_space.wraps() {
        available
    } else {
        f32::INFINITY
    }
}

/// taffy measure hook for a single leaf. Text leaves shape at the candidate
/// width and report their intrinsic size; everything else reports `ZERO` so
/// taffy uses the node's own style.
///
/// The candidate width is `known.width` if taffy has already resolved it,
/// otherwise the definite `available.width`, otherwise unbounded.
#[allow(clippy::too_many_arguments)]
fn measure_text_node(
    view: MountedDom<'_>,
    generated: &GeneratedBoxes,
    measure_cache: &mut HashMap<TextMeasureKey, ShapedText>,
    font_system: Option<&mut FontSystem>,
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
    id: taffy::NodeId,
    ctx: Option<&mut acacia_ui_layout::UiNodeData>,
) -> taffy::Size<f32> {
    let Some(ctx) = ctx else {
        return taffy::Size::ZERO;
    };
    let idx = ctx.dom_index;
    // A derived box is a leaf holding the text its `content` names, and the
    // layout node is what says it is one: the context it carries is its
    // owner's index, which the owner's own node carries too.
    let derived = generated.at_layout_node(id);
    let (Some(text), style) = (match derived {
        Some(derived) => (
            derived.computed_style.content.text(),
            &derived.computed_style,
        ),
        None => (view.text(idx), view.style(idx)),
    }) else {
        return taffy::Size::ZERO;
    };

    let font_size = style.font_size;
    let line_height = style.line_height.resolve(font_size);

    // Resolve the width taffy wants us to wrap at.
    let max_width = known.width.unwrap_or(match available.width {
        taffy::AvailableSpace::Definite(w) => w,
        taffy::AvailableSpace::MinContent => 0.0,
        taffy::AvailableSpace::MaxContent => f32::INFINITY,
    });

    // Font not available yet: report a placeholder (no width, one line tall)
    // so layout can still run. The node is re-measured once the font arrives.
    let Some(font_system) = font_system else {
        return taffy::Size {
            width: 0.0,
            height: line_height,
        };
    };

    let shape_width = shaping_width(style, max_width);
    // Measuring never cuts: `text-overflow` states what a line that does not
    // fit its box looks like, not how wide the text wants to be, so the size
    // reported here is the size of the whole text either way.
    let key = text_measure_key(
        idx,
        width_bucket(shape_width),
        text,
        style,
        text_direction(style),
        LineOverflow::Clip,
    );
    let shaped = match measure_cache.entry(key) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => entry.insert(shape_node_text(
            font_system,
            style,
            text,
            shape_width,
            LineOverflow::Clip,
        )),
    };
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
/// `max_width` is the width to shape at, already resolved through
/// [`shaping_width`].
fn shape_node_text(
    font_system: &mut FontSystem,
    style: &ComputedStyle,
    text: &str,
    max_width: f32,
    overflow: LineOverflow,
) -> ShapedText {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::Shape(u32::MAX));
    let font_size = style.font_size;
    let line_height = style.line_height.resolve(font_size);
    let family = style.font_family.clone();
    let weight = style.font_weight;
    let mut shaper = TextShaper::new(font_system, font_size, line_height);
    let family_ref = if family == "sans-serif" {
        None
    } else {
        Some(family.as_str())
    };
    let prepared = prepare_inline_fragments(
        &[InlineFragment {
            text,
            white_space: style.white_space,
            text_transform: style.text_transform,
        }],
        InlinePreparation::default(),
    )
    .pop()
    .expect("one fragment prepares to one text");
    let attributes = TextAttributes {
        family: family_ref,
        weight: Some(weight),
        style: font_style(style),
        letter_spacing: style.letter_spacing.resolve(),
        word_spacing: style.word_spacing.resolve(),
        breaks: break_policy(style),
        direction: text_direction(style),
        overflow,
        ..Default::default()
    };
    shaper.shape(font_system, &prepared, attributes, max_width)
}

/// After layout settles, reshape any text node whose final layout width differs
/// from the width it was last shaped at, so the stored (paint-facing) shape
/// wraps at the node's actual box width.
fn reshape_text_at_final_widths(state: &mut MountedUiInstance, font_system: &mut FontSystem) {
    for i in 0..state.node_count() {
        let idx = i as u32;
        if state.inline_layout.manages(idx) || state.inline_layout.contexts.contains_key(&idx) {
            continue;
        }
        let Some(taffy_id) = state.nodes[i].taffy_node else {
            continue;
        };
        let Some(text) = state.text_at(idx).map(str::to_owned) else {
            continue;
        };
        let box_width = state.layout_tree.layout(taffy_id).width;
        let overflow = line_overflow(block_text_overflow(state.view(), idx), box_width);
        let style = &state.nodes[i].computed_style;
        let final_width = shaping_width(style, box_width);
        let key = text_measure_key(
            idx,
            width_bucket(final_width),
            &text,
            style,
            text_direction(style),
            overflow,
        );
        if state.shaped_text_keys.get(&idx) == Some(&key) {
            continue;
        }
        if let Some(shaped) = state.measure_cache.get(&key) {
            // Already shaped at this width during measurement; reuse it.
            state.shaped_text_keys.insert(idx, key);
            state.shaped_text_atlas_keys.remove(&idx);
            state.shaped_text.insert(idx, shaped.clone());
            continue;
        }
        let shaped = shape_node_text(
            font_system,
            &state.nodes[i].computed_style,
            &text,
            final_width,
            overflow,
        );
        state.measure_cache.insert(key.clone(), shaped.clone());
        state.shaped_text_keys.insert(idx, key);
        state.shaped_text_atlas_keys.remove(&idx);
        state.shaped_text.insert(idx, shaped);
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
fn reshape_control_display_text(state: &mut MountedUiInstance, font_system: &mut FontSystem) {
    for i in 0..state.node_count() {
        let control = i as u32;
        if !crate::systems::controls::is_text_input(state.view(), control)
            && !crate::systems::controls::select::is_select(state.view(), control)
        {
            continue;
        }
        let Some(display) = crate::systems::controls::control_display_text(state, control) else {
            crate::systems::controls::remove_control_display_shape(state, control);
            continue;
        };
        let Some(taffy_id) = state.nodes[i].taffy_node else {
            continue;
        };
        let box_width = state.layout_tree.content_box(taffy_id).0;
        let mut field_style = state.style(control).clone();
        field_style.white_space =
            if crate::systems::controls::field_variant::is_multiline(state.view(), control) {
                acacia_ui_style::WhiteSpace::PreWrap
            } else {
                acacia_ui_style::WhiteSpace::Pre
            };
        let style = &field_style;
        let final_width = shaping_width(style, box_width);
        // A control is the block container of the text it derives, so it states
        // its own `text-overflow` rather than reading a parent's.
        let overflow = line_overflow(style.text_overflow, box_width);
        let key = text_measure_key(
            control,
            width_bucket(final_width),
            &display,
            style,
            text_direction(style),
            overflow,
        );
        if state.shaped_text_keys.get(&control) == Some(&key) {
            continue;
        }
        let shaped = state.measure_cache.get(&key).cloned().unwrap_or_else(|| {
            shape_node_text(font_system, style, &display, final_width, overflow)
        });
        state.measure_cache.insert(key.clone(), shaped.clone());
        state.shaped_text_keys.insert(control, key);
        state.shaped_text_atlas_keys.remove(&control);
        state.shaped_text.insert(control, shaped);
        state.mark_dirty(control, DirtyFlags::PAINT_DIRTY);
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
    owner: u32,
    derived: &GeneratedBox,
    box_width: f32,
) -> Option<TextMeasureKey> {
    let style = &derived.computed_style;
    let text = style.content.text()?;
    Some(text_measure_key(
        owner,
        width_bucket(shaping_width(style, box_width)),
        text,
        style,
        text_direction(style),
        line_overflow(style.text_overflow, box_width),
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
fn reshape_generated_content(state: &mut MountedUiInstance, font_system: &mut FontSystem) {
    let MountedUiInstance {
        generated,
        layout_tree,
        measure_cache,
        ..
    } = state;
    for (&(owner, _slot), derived) in generated.iter_mut() {
        // The width the measure hook was given, which is the box's content
        // box: shaping at the border box would wrap at a different width than
        // the size the layout was computed from.
        let box_width = layout_tree.content_box(derived.taffy_node).0;
        let key = generated_shape_key(owner, derived, box_width);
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
                    shaping_width(style, box_width),
                    line_overflow(style.text_overflow, box_width),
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

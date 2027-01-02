use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::{
    BreakPolicy, ClassedRange, Direction, FontMetricsSource, FontStyle, FontSystem, InlineFragment, InlinePreparation,
    LineOverflow, RangeClass, ShapedText, TextShaper, prepare_inline_fragments,
};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ComputedStyle, Display, LengthPercentage, Overflow, TextOverflow};

use crate::canvas_state::TextMeasureKey;
use crate::components::UITextState;
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};
use crate::mounted::generated::{GeneratedBox, GeneratedBoxes};
use crate::mounted::{MountedUIInstance, line_height_in};

pub fn width_bucket(width: f32) -> u32 {
    width.round().max(0.0) as u32
}

pub fn text_measure_key(
    entity: Entity,
    width_bucket: u32,
    text: &str,
    style: &ComputedStyle,
    line_height: f32,
    direction: Direction,
    overflow: LineOverflow,
) -> TextMeasureKey {
    TextMeasureKey {
        entity,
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

fn elide_bucket(overflow: LineOverflow) -> Option<u32> {
    match overflow {
        LineOverflow::Clip => None,
        LineOverflow::Ellipsis { width } => Some(width_bucket(width)),
    }
}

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

fn block_text_overflow(view: UITreeView<'_, '_>, node: Entity) -> (TextOverflow, Overflow) {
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

fn break_policy(style: &ComputedStyle) -> BreakPolicy {
    BreakPolicy::resolve(style.white_space, style.overflow_wrap, style.word_break)
}

pub(in crate::systems) fn font_style(style: &ComputedStyle) -> FontStyle {
    style.font_style
}

pub fn text_direction(style: &ComputedStyle) -> Direction {
    style.direction
}

pub(in crate::systems) fn shaping_width(style: &ComputedStyle, available: f32) -> f32 {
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
pub(in crate::systems) fn measure_text_node(
    view: UITreeView<'_, '_>,
    generated: &GeneratedBoxes,
    measure_cache: &mut HashMap<TextMeasureKey, ShapedText>,
    measure_uses: &mut HashSet<TextMeasureKey>,
    font_system: Option<&mut FontSystem>,
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
    id: taffy::NodeId,
    ctx: Option<&mut acacia_ui_layout::UINodeData>,
) -> taffy::Size<f32> {
    let Some(ctx) = ctx else {
        return taffy::Size::ZERO;
    };
    let idx = ctx.entity;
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
            && let Some(intrinsic) = view.layout_component(idx).and_then(|l| l.last_replaced_size)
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

    let max_width = known.width.unwrap_or(match available.width {
        taffy::AvailableSpace::Definite(w) => w,
        taffy::AvailableSpace::MinContent => 0.0,
        taffy::AvailableSpace::MaxContent => f32::INFINITY,
    });

    let Some(font_system) = font_system else {
        ctx.measured_baseline = Some(font_size * 0.8);
        return taffy::Size {
            width: 0.0,
            height: line_height,
        };
    };

    let key = text_measure_key(
        idx,
        width_bucket(shaping_width(style, max_width)),
        text,
        style,
        line_height,
        text_direction(style),
        LineOverflow::Clip,
    );
    if !measure_cache.contains_key(&key) {
        let shaped = shape_node_text(
            font_system,
            style,
            text,
            max_width,
            LineOverflow::Clip,
            &[],
            view.device_ratio(),
        );
        measure_cache.insert(key.clone(), shaped);
    }
    let shaped = &measure_cache[&key];
    ctx.measured_baseline = shaped.lines.first().map(|line| line.y);
    let size = taffy::Size {
        width: shaped.width.max(0.0),
        height: shaped.height.max(0.0),
    };
    measure_uses.insert(key);
    size
}

/// Ends a layout pass's use of the measure cache. Each entity the pass measured
/// or shaped keeps only the entries the pass used: the others hold text, style
/// or widths the entity has moved on from, and taffy measures again at the
/// widths it needs. Entities the pass did not reach keep every entry.
pub(super) fn sweep_measure_cache(state: &mut MountedUIInstance) {
    let uses = std::mem::take(&mut state.measure_uses);
    let reached: HashSet<Entity> = uses.iter().map(|key| key.entity).collect();
    state
        .measure_cache
        .retain(|key, _| uses.contains(key) || !reached.contains(&key.entity));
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
    crate::test_support::record(crate::test_support::Work::Shape(
        <Entity as acacia_core::engine::EntityBits>::PLACEHOLDER,
    ));
    let max_width = shaping_width(style, box_width);
    shape_at(
        font_system,
        style,
        text,
        style.font_size,
        max_width,
        box_width,
        overflow,
        ranges,
        device_ratio,
    )
}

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
    let attributes = acacia_text::TextAttributes {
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

pub(super) fn reshape_text_at_final_widths(
    world: &mut World,
    state: &mut MountedUIInstance,
    font_system: &mut FontSystem,
) {
    let nodes = collect_pre_order(world, state.root());
    let outdated: Vec<(Entity, TextMeasureKey, String, ComputedStyle, f32, LineOverflow)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        nodes
            .into_iter()
            .filter(|&idx| !state.inline_layout.manages(idx) && !state.inline_layout.contexts.contains_key(&idx))
            .filter_map(|idx| {
                let taffy_id = view.taffy_node(idx)?;
                let text = view.text(idx)?;
                let box_width = state.layout_tree.layout(taffy_id).width();
                let (text_ov, ov_x) = block_text_overflow(view, idx);
                let overflow = line_overflow(text_ov, ov_x, box_width);
                let style = view.style(idx);
                let key = text_measure_key(
                    idx,
                    width_bucket(shaping_width(style, box_width)),
                    text,
                    style,
                    view.line_height(style, style.font_size),
                    text_direction(style),
                    overflow,
                );
                (view.shaped_text_key(idx) != Some(&key))
                    .then(|| (idx, key, text.to_owned(), style.clone(), box_width, overflow))
            })
            .collect()
    };
    for (idx, key, text, style, box_width, overflow) in outdated {
        let shaped = if let Some(cached) = state.measure_cache.get(&key).cloned() {
            cached
        } else {
            let shaped = shape_node_text(font_system, &style, &text, box_width, overflow, &[], state.device_ratio);
            state.measure_cache.insert(key.clone(), shaped.clone());
            shaped
        };
        state.measure_uses.insert(key.clone());
        if let Some(mut text_state) = world.get_component_mut::<UITextState>(idx) {
            text_state.measure_key = Some(key);
            text_state.atlas_key = None;
            text_state.shaped = Some(shaped);
        }
        state.mark_local(world, idx, DirtyFlags::PAINT_DIRTY);
    }
}

struct ControlReshape {
    key: TextMeasureKey,
    display: String,
    style: ComputedStyle,
    box_width: f32,
    overflow: LineOverflow,
    ranges: Vec<ClassedRange>,
    classes: Vec<RangeClass>,
}

/// What brings the text a control shows up to date.
enum ControlTextChange {
    Remove,
    UpdateRanges(Vec<RangeClass>),
    Reshape(Box<ControlReshape>),
}

fn control_text_change(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    control: Entity,
) -> Option<ControlTextChange> {
    if !crate::systems::controls::is_text_input(view, control)
        && !crate::systems::controls::select::is_select(view, control)
    {
        return None;
    }
    let Some(display) = crate::systems::controls::control_display_text(view, control) else {
        return Some(ControlTextChange::Remove);
    };
    let box_width = state.layout_tree.content_box(view.taffy_node(control)?).0;
    let mut style = view.style(control).clone();
    style.white_space = if crate::systems::controls::field_variant::is_multiline(view, control) {
        acacia_text::WhiteSpace::PreWrap
    } else {
        acacia_text::WhiteSpace::Pre
    };
    let overflow = line_overflow(style.text_overflow, style.overflow().x, box_width);
    let ranges = crate::systems::controls::control_display_ranges(view, control);
    let mut key = text_measure_key(
        control,
        width_bucket(shaping_width(&style, box_width)),
        &display,
        &style,
        view.line_height(&style, style.font_size),
        text_direction(&style),
        overflow,
    );
    key.range_weights = ranges
        .iter()
        .map(|range| (range.source.clone(), range.class.font_weight))
        .collect();
    let classes: Vec<RangeClass> = ranges.iter().map(|range| range.class).collect();
    if view.shaped_text_key(control) == Some(&key) {
        return view
            .shaped_text(control)
            .is_some_and(|shaped| shaped.ranges != classes)
            .then_some(ControlTextChange::UpdateRanges(classes));
    }
    Some(ControlTextChange::Reshape(Box::new(ControlReshape {
        key,
        display,
        style,
        box_width,
        overflow,
        ranges,
        classes,
    })))
}

pub(super) fn reshape_control_display_text(
    world: &mut World,
    state: &mut MountedUIInstance,
    font_system: &mut FontSystem,
) {
    let nodes = collect_pre_order(world, state.root());
    let changes: Vec<(Entity, ControlTextChange)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        nodes
            .into_iter()
            .filter_map(|control| Some((control, control_text_change(view, state, control)?)))
            .collect()
    };
    for (control, change) in changes {
        match change {
            ControlTextChange::Remove => {
                crate::systems::controls::remove_control_display_shape(world, state, control);
            }
            ControlTextChange::UpdateRanges(classes) => {
                if let Some(mut text_state) = world.get_component_mut::<UITextState>(control)
                    && let Some(shaped) = text_state.shaped.as_mut()
                {
                    shaped.ranges = classes;
                }
                state.mark_dirty_slot(world, control, DirtyFlags::PAINT_DIRTY);
            }
            ControlTextChange::Reshape(reshape) => {
                let ControlReshape {
                    key,
                    display,
                    style,
                    box_width,
                    overflow,
                    ranges,
                    classes,
                } = *reshape;
                let mut shaped = state.measure_cache.get(&key).cloned().unwrap_or_else(|| {
                    shape_node_text(
                        font_system,
                        &style,
                        &display,
                        box_width,
                        overflow,
                        &ranges,
                        state.device_ratio,
                    )
                });
                shaped.ranges = classes;
                state.measure_cache.insert(key.clone(), shaped.clone());
                state.measure_uses.insert(key.clone());
                if let Some(mut text_state) = world.get_component_mut::<UITextState>(control) {
                    text_state.measure_key = Some(key);
                    text_state.atlas_key = None;
                    text_state.shaped = Some(shaped);
                }
                state.mark_dirty_slot(world, control, DirtyFlags::PAINT_DIRTY);
            }
        }
    }
}

fn generated_shape_key(
    fonts: &FontMetricsSource,
    device_ratio: f32,
    owner: Entity,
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
        line_height_in(fonts, style, style.font_size, device_ratio),
        text_direction(style),
        line_overflow(style.text_overflow, style.overflow().x, box_width),
    ))
}

/// Shape again the text of every derived box that holds other text or has
/// another width than it was shaped for, and mark its owner for paint: a
/// derived box has no element of its own to carry the mark.
pub(super) fn reshape_generated_content(
    world: &mut World,
    state: &mut MountedUIInstance,
    font_system: &mut FontSystem,
) {
    let MountedUIInstance {
        generated,
        layout_tree,
        measure_cache,
        measure_uses,
        font_metrics,
        device_ratio,
        ..
    } = state;
    let mut reshaped: Vec<Entity> = Vec::new();
    for (&(owner, _slot), derived) in generated.iter_mut() {
        let box_width = layout_tree.content_box(derived.taffy_node).0;
        let key = generated_shape_key(font_metrics, *device_ratio, owner, derived, box_width);
        if derived.shape_key == key {
            continue;
        }
        reshaped.push(owner);
        let shaped = key.as_ref().map(|key| {
            measure_uses.insert(key.clone());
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
        derived.atlas_key = None;
    }
    for owner in reshaped {
        state.mark_local(world, owner, DirtyFlags::PAINT_DIRTY);
    }
}

use std::collections::{hash_map::Entry, HashMap};

use acacia_ecs::World;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiScreenCameraAuthoringPreview, UiScreenCameraAuthoringTarget};
use acacia_ui_style::{ComputedStyle, Direction as AuthoredDirection, TextOverflow};
use acacia_ui_text::{
    prepare_inline_fragments, BreakPolicy, Direction, FontSystem, InlineFragment,
    InlinePreparation, LineOverflow, ShapedText, TextAttributes, TextShaper,
};
use acacia_window::{WindowId, WindowState, Windows, PRIMARY_WINDOW_ID};

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};
use crate::canvas_state::{TextMeasureKey, UICanvasState, UiDocumentStore};
use crate::dom::DomTree;

use super::{mark_canvas_layout_dirty, ui_frame_context};

// ---------------------------------------------------------------------------
// Layout: run Taffy at the current viewport size
// ---------------------------------------------------------------------------

pub fn ui_layout_system(world: &mut World) {
    let frame_context = ui_frame_context(world);

    // Text leaves shape themselves during layout via taffy's measure hook, so
    // the layout system borrows the FontSystem. It may be absent (e.g. before
    // the text subsystem is installed), in which case the measure closure
    // falls back to a font-less placeholder size.
    let resources = world.resources();
    let mut font_system = resources.borrow_mut::<FontSystem>();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        let Some((vp_w, vp_h)) = canvas_viewport_size(
            state,
            &frame_context.window_sizes,
            frame_context.authoring_preview.as_ref(),
            &frame_context.camera_viewports,
        ) else {
            continue;
        };
        let (canvas_w, canvas_h) = canvas_layout_size(state, vp_w, vp_h);
        if layout_size_changed(state.last_layout_size, canvas_w, canvas_h) {
            mark_canvas_layout_dirty(state);
            state.last_layout_size = Some([canvas_w, canvas_h]);
        }
        let has_dirty = state
            .dom
            .nodes
            .iter()
            .any(|n| n.dirty.intersects(DirtyFlags::LAYOUT_DIRTY));
        if !has_dirty {
            continue;
        }

        super::inline_layout::prepare_inline_layout_styles(state);
        compute_canvas_layout(state, font_system.as_deref_mut(), canvas_w, canvas_h);

        // After layout settles, ensure every text node has a shaped result at
        // its FINAL layout width (taffy may have probed a different candidate
        // width than the width the node ended up with).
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
            reshape_text_at_final_widths(state, font_system);
            reshape_control_display_text(state, font_system);
        }

        state.geometry_cache.clear();
        // When the font system was unavailable, text leaves only got a
        // fallback size and controls derived no display shape at all. Keep
        // those nodes LAYOUT_DIRTY so layout + measure rerun once the font
        // resource arrives; everything else clears.
        let font_missing = font_system.is_none();
        for i in 0..state.dom.nodes.len() {
            let keep_dirty = font_missing
                && (state.dom.nodes[i].is_text()
                    || crate::systems::controls::control_display_text(state, i as u32).is_some());
            let node = &mut state.dom.nodes[i];
            if node.dirty.intersects(DirtyFlags::LAYOUT_DIRTY) && !keep_dirty {
                node.dirty.remove(DirtyFlags::LAYOUT_DIRTY);
            }
            node.dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
    }
}

fn compute_canvas_layout(
    state: &mut UICanvasState,
    mut font_system: Option<&mut FontSystem>,
    canvas_w: f32,
    canvas_h: f32,
) {
    let UICanvasState {
        dom,
        layout_tree,
        measure_cache,
        ..
    } = state;
    layout_tree.compute_with_measure(canvas_w, canvas_h, |known, available, _id, ctx, _style| {
        measure_text_node(
            dom,
            measure_cache,
            font_system.as_deref_mut(),
            known,
            available,
            ctx,
        )
    });
}

fn layout_size_changed(last: Option<[f32; 2]>, width: f32, height: f32) -> bool {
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
fn block_text_overflow(dom: &DomTree, node: u32) -> TextOverflow {
    let node = dom.node(node);
    match node.parent {
        Some(parent) => dom.node(parent).computed_style.text_overflow,
        None => node.computed_style.text_overflow,
    }
}

/// The break policy a computed style shapes under.
fn break_policy(style: &ComputedStyle) -> BreakPolicy {
    BreakPolicy::resolve(style.white_space, style.overflow_wrap, style.word_break)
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
    dom: &DomTree,
    measure_cache: &mut HashMap<TextMeasureKey, ShapedText>,
    font_system: Option<&mut FontSystem>,
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
    ctx: Option<&mut acacia_ui_layout::UiNodeData>,
) -> taffy::Size<f32> {
    let Some(ctx) = ctx else {
        return taffy::Size::ZERO;
    };
    let idx = ctx.dom_index;
    let node = &dom.nodes[idx as usize];
    let Some(text) = node.text() else {
        return taffy::Size::ZERO;
    };

    let font_size = node.computed_style.font_size;
    let line_height = node.computed_style.line_height.resolve(font_size);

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

    let shape_width = shaping_width(&node.computed_style, max_width);
    // Measuring never cuts: `text-overflow` states what a line that does not
    // fit its box looks like, not how wide the text wants to be, so the size
    // reported here is the size of the whole text either way.
    let key = text_measure_key(
        idx,
        width_bucket(shape_width),
        text,
        &node.computed_style,
        text_direction(&node.computed_style),
        LineOverflow::Clip,
    );
    let shaped = match measure_cache.entry(key) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => entry.insert(shape_node_text(
            font_system,
            &node.computed_style,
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
        letter_spacing: style.letter_spacing.resolve(),
        word_spacing: style.word_spacing.resolve(),
        breaks: break_policy(style),
        direction: text_direction(style),
        overflow,
    };
    shaper.shape(font_system, &prepared, attributes, max_width)
}

/// After layout settles, reshape any text node whose final layout width differs
/// from the width it was last shaped at, so the stored (paint-facing) shape
/// wraps at the node's actual box width.
fn reshape_text_at_final_widths(state: &mut UICanvasState, font_system: &mut FontSystem) {
    for i in 0..state.dom.nodes.len() {
        let idx = i as u32;
        if state.inline_layout.manages(idx) {
            continue;
        }
        let Some(taffy_id) = state.dom.nodes[i].taffy_node else {
            continue;
        };
        let Some(text) = state.dom.nodes[i].text().map(str::to_owned) else {
            continue;
        };
        let box_width = state.layout_tree.layout(taffy_id).width;
        let overflow = line_overflow(block_text_overflow(&state.dom, idx), box_width);
        let style = &state.dom.nodes[i].computed_style;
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
            &state.dom.nodes[i].computed_style,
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
fn reshape_control_display_text(state: &mut UICanvasState, font_system: &mut FontSystem) {
    for i in 0..state.dom.nodes.len() {
        if !crate::systems::controls::is_text_input(&state.dom.nodes[i]) {
            continue;
        }
        let control = i as u32;
        let Some(display) = crate::systems::controls::control_display_text(state, control) else {
            crate::systems::controls::remove_control_display_shape(state, control);
            continue;
        };
        let node = &state.dom.nodes[i];
        let Some(taffy_id) = node.taffy_node else {
            continue;
        };
        let box_width = state.layout_tree.layout(taffy_id).width;
        let final_width = shaping_width(&node.computed_style, box_width);
        // A control is the block container of the text it derives, so it states
        // its own `text-overflow` rather than reading a parent's.
        let overflow = line_overflow(node.computed_style.text_overflow, box_width);
        let key = text_measure_key(
            control,
            width_bucket(final_width),
            &display,
            &node.computed_style,
            text_direction(&node.computed_style),
            overflow,
        );
        if state.shaped_text_keys.get(&control) == Some(&key) {
            continue;
        }
        let shaped = state.measure_cache.get(&key).cloned().unwrap_or_else(|| {
            shape_node_text(
                font_system,
                &node.computed_style,
                &display,
                final_width,
                overflow,
            )
        });
        state.measure_cache.insert(key.clone(), shaped.clone());
        state.shaped_text_keys.insert(control, key);
        state.shaped_text_atlas_keys.remove(&control);
        state.shaped_text.insert(control, shaped);
    }
}

fn logical_size_from_window_state(ws: &WindowState) -> (f32, f32) {
    let scale = (ws.scale_factor as f32).max(0.0001);
    (
        (ws.width as f32 / scale).max(1.0),
        (ws.height as f32 / scale).max(1.0),
    )
}

pub(super) fn window_logical_sizes_into(world: &World, sizes: &mut HashMap<WindowId, (f32, f32)>) {
    sizes.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                sizes.insert(id, logical_size_from_window_state(state));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        sizes.insert(PRIMARY_WINDOW_ID, logical_size_from_window_state(&ws));
    }
    if sizes.is_empty() {
        sizes.insert(PRIMARY_WINDOW_ID, (1920.0, 1080.0));
    }
}

pub(super) fn window_scale_factors_into(world: &World, scales: &mut HashMap<WindowId, f32>) {
    scales.clear();
    if let Some(windows) = world.get_resource::<Windows>() {
        for id in windows.ids() {
            if let Some(state) = windows.get(id) {
                scales.insert(id, (state.scale_factor as f32).max(0.0001));
            }
        }
    }
    if let Some(ws) = world.get_resource::<WindowState>() {
        scales.insert(PRIMARY_WINDOW_ID, (ws.scale_factor as f32).max(0.0001));
    }
}

pub(super) fn authoring_screen_camera_target(
    state: &UICanvasState,
    preview: Option<&UiScreenCameraAuthoringPreview>,
) -> Option<UiScreenCameraAuthoringTarget> {
    match state.render_mode {
        crate::canvas::RenderMode::ScreenSpaceOverlay => {
            preview.and_then(|preview| preview.main_target)
        }
        crate::canvas::RenderMode::ScreenSpaceCamera => {
            preview.and_then(|preview| preview.target_for(state.target_camera))
        }
        crate::canvas::RenderMode::WorldSpace => None,
    }
}

pub(super) fn screen_camera_viewports_into(
    world: &World,
    viewports: &mut HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) {
    acacia_render::collect_camera_viewports(world, viewports);
}

fn camera_viewport_to_array(viewport: acacia_render::CameraViewport) -> [f32; 4] {
    let viewport = viewport.sanitized();
    [viewport.x, viewport.y, viewport.width, viewport.height]
}

pub(super) fn screen_camera_viewport_for_state(
    state: &UICanvasState,
    viewports: &HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) -> Option<[f32; 4]> {
    if state.render_mode != crate::canvas::RenderMode::ScreenSpaceCamera {
        return None;
    }
    state.target_camera.and_then(|target| {
        viewports
            .get(&target)
            .copied()
            .map(camera_viewport_to_array)
    })
}

pub(super) fn canvas_viewport_size(
    state: &UICanvasState,
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
    camera_viewports: &HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) -> Option<(f32, f32)> {
    if let Some(target) = authoring_screen_camera_target(state, preview) {
        return Some(target.logical_target_size());
    }
    let (width, height) = sizes.get(&state.target_window).copied()?;
    if let Some([_, _, vp_width, vp_height]) =
        screen_camera_viewport_for_state(state, camera_viewports)
    {
        return Some(((width * vp_width).max(1.0), (height * vp_height).max(1.0)));
    }
    Some((width, height))
}

pub(super) fn canvas_layout_size(
    state: &UICanvasState,
    viewport_width: f32,
    viewport_height: f32,
) -> (f32, f32) {
    match state.render_mode {
        crate::canvas::RenderMode::WorldSpace => (
            (state.world_size[0] * state.pixels_per_unit).max(1.0),
            (state.world_size[1] * state.pixels_per_unit).max(1.0),
        ),
        crate::canvas::RenderMode::ScreenSpaceOverlay
        | crate::canvas::RenderMode::ScreenSpaceCamera => match state.scale_mode {
            CanvasScaleMode::ConstantPixelSize => (viewport_width, viewport_height),
            CanvasScaleMode::ScaleWithScreenSize => {
                scale_with_screen_size_canvas_size(state, viewport_width, viewport_height)
            }
        },
    }
}

fn scale_with_screen_size_canvas_size(
    state: &UICanvasState,
    viewport_width: f32,
    viewport_height: f32,
) -> (f32, f32) {
    let reference_width = state.reference_resolution[0].max(1.0);
    let reference_height = state.reference_resolution[1].max(1.0);
    let width_scale = (viewport_width / reference_width).max(0.0001);
    let height_scale = (viewport_height / reference_height).max(0.0001);
    let scale = match state.screen_match_mode {
        CanvasScreenMatchMode::MatchWidthOrHeight => {
            let match_height = state.match_width_or_height.clamp(0.0, 1.0);
            let log_width = width_scale.ln();
            let log_height = height_scale.ln();
            ((1.0 - match_height) * log_width + match_height * log_height)
                .exp()
                .max(0.0001)
        }
        CanvasScreenMatchMode::Expand => width_scale.min(height_scale),
        CanvasScreenMatchMode::Shrink => width_scale.max(height_scale),
    };
    (
        (viewport_width / scale).max(1.0),
        (viewport_height / scale).max(1.0),
    )
}

pub(super) fn screen_space_rect(
    state: &UICanvasState,
    viewport_width: f32,
    viewport_height: f32,
    scale_factor: f32,
    authoring_rect: Option<[i32; 4]>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<[i32; 4]> {
    if let Some([x, y, width, height]) = authoring_rect {
        return (width > 0 && height > 0).then_some([x, y, width, height]);
    }
    if state.render_mode == crate::canvas::RenderMode::ScreenSpaceCamera {
        return runtime_viewport.map(|[x, y, width, height]| {
            [
                (x * viewport_width * scale_factor).round() as i32,
                (y * viewport_height * scale_factor).round() as i32,
                (width * viewport_width * scale_factor).round().max(1.0) as i32,
                (height * viewport_height * scale_factor).round().max(1.0) as i32,
            ]
        });
    }
    None
}

use super::*;

/// The caret's x offset from the text origin for a UTF-8 byte position.
pub(crate) fn caret_offset_x(shaped: Option<&ShapedText>, text: &str, caret: usize) -> f32 {
    let Some(line) = shaped.and_then(|shaped| shaped.lines.first()) else {
        return 0.0;
    };
    line.caret_offset_x(text, caret)
}

/// The caret a pointer at `position` names inside `control`, in that canvas's
/// coordinates.
///
/// The point is moved into the shape's own coordinates first -- past the
/// control's box and the alignment offset it painted the line at -- so the
/// caret lands on the cluster edge the click looked like it landed on. A field
/// with nothing shaped, empty or showing only its placeholder, has exactly one
/// caret position.
pub(crate) fn text_input_hit(
    state: &MountedUiInstance,
    control: u32,
    position: [f32; 2],
) -> Option<TextHit> {
    let (layout, transform) = text_input_layout(state, control)?;
    let layout =
        field_scroll::scrolled(&layout, field_scroll::field_scroll(state, control, &layout));
    let position = transform.inverse()?.apply(position);
    let Some((shaped, text)) = text_input_shape(state, control) else {
        return Some(TextHit {
            offset: 0,
            affinity: TextAffinity::Downstream,
        });
    };
    let origin_x = text_origin_x(
        &layout,
        state.style(control).text_align,
        shaped,
        position[1] - layout.y,
    );
    let mut hit = shaped.hit_test(text, [position[0] - origin_x, position[1] - layout.y]);
    if field_variant::is_password(state.view(), control) {
        hit.offset = acacia_ui_text::unmasked_offset(
            &field_variant::display_source(state, control),
            hit.offset,
        );
    }
    Some(hit)
}

/// The shape a text input's caret addresses and the source text it was shaped
/// from: the display text derived under the control's own node index, or `None`
/// while the field holds nothing the caret can address.
///
/// A placeholder is displayed rather than held, so a field showing one is shaped
/// but has no text to place a caret in.
pub(super) fn text_input_shape(
    state: &MountedUiInstance,
    control: u32,
) -> Option<(&ShapedText, &str)> {
    if placeholder_display_text(state.view(), control).is_some() {
        return None;
    }
    let shaped = state.shaped_text.get(&control)?;
    let key = state.shaped_text_keys.get(&control)?;
    Some((shaped, key.text.as_str()))
}

/// The line box a text input paints its text in, in the coordinates its own box
/// is laid out in.
pub(crate) struct TextInputLine {
    /// Where the shaped line starts: past the control's box and the offset its
    /// alignment painted the line at.
    pub(super) origin_x: f32,
    /// Top of the line box. The caret and the selection highlight stand in the
    /// box, not on the baseline the glyphs sit on.
    pub(super) top: f32,
    pub(super) height: f32,
    layout: LayoutResult,
    align: TextAlign,
}

pub(crate) fn text_origin_x(
    layout: &LayoutResult,
    align: TextAlign,
    shaped: &ShapedText,
    top: f32,
) -> f32 {
    let line = shaped
        .lines
        .iter()
        .rev()
        .find(|line| line.top <= top)
        .or_else(|| shaped.lines.first());
    layout.x
        + text_align_offset_x(
            align,
            layout.width,
            line.map(shaped_line_width).unwrap_or(0.0),
        )
}

pub(crate) fn text_input_line(
    layout: &LayoutResult,
    align: TextAlign,
    line_height: f32,
    shaped: Option<&ShapedText>,
) -> TextInputLine {
    let first = shaped.and_then(|shaped| shaped.lines.first());
    let line_width = first.map(shaped_line_width).unwrap_or(0.0);
    let origin_x = layout.x + text_align_offset_x(align, layout.width, line_width);
    match first {
        Some(line) => TextInputLine {
            layout: *layout,
            align,
            origin_x,
            top: layout.y + line.top,
            height: line.line_height.max(1.0),
        },
        // The content rectangle already places the first line, including
        // vertical centring for single-line controls.
        None => {
            let height = line_height.max(1.0);
            TextInputLine {
                layout: *layout,
                align,
                origin_x,
                top: layout.y,
                height,
            }
        }
    }
}

pub(crate) fn text_input_caret(
    line: &TextInputLine,
    shaped: Option<&ShapedText>,
    text: &str,
    caret: usize,
) -> LayoutResult {
    if let Some(rect) =
        shaped.and_then(|shape| shape.caret_rect(text, caret, TextAffinity::Downstream))
    {
        let first_top = shaped
            .and_then(|shape| shape.lines.first())
            .map_or(0.0, |line| line.top);
        return LayoutResult {
            x: shaped.map_or(line.origin_x, |shape| {
                text_origin_x(&line.layout, line.align, shape, rect.top)
            }) + rect.x,
            y: line.top - first_top + rect.top,
            width: CARET_WIDTH,
            height: rect.height.max(1.0),
        };
    }
    LayoutResult {
        x: line.origin_x + caret_offset_x(shaped, text, caret),
        y: line.top,
        width: CARET_WIDTH,
        height: line.height,
    }
}

/// The caret `control` paints right now, in that canvas's coordinates, or
/// `None` when it is not a laid out text input.
///
/// This is the same rectangle the field draws, so whatever is placed against it
/// -- the platform's candidate window among them -- stands where the caret the
/// user sees does. While an input method is composing, the caret it reports
/// inside its preedit is the one that counts.
pub(crate) fn text_input_caret_rect(
    state: &MountedUiInstance,
    control: u32,
) -> Option<LayoutResult> {
    if !is_text_input(state.view(), control) {
        return None;
    }
    let (layout, transform) = text_input_layout(state, control)?;
    let layout =
        field_scroll::scrolled(&layout, field_scroll::field_scroll(state, control, &layout));
    let style = state.style(control);
    let (shaped, text) = match text_input_shape(state, control) {
        Some((shaped, text)) => (Some(shaped), text),
        None => (None, ""),
    };
    let line = text_input_line(
        &layout,
        style.text_align,
        style.line_height.resolve(style.font_size),
        shaped,
    );
    let caret = text_input_caret(&line, shaped, text, display_caret(state, control));
    let [x, y, width, height] = transform.map_rect([caret.x, caret.y, caret.width, caret.height]);
    Some(LayoutResult {
        x,
        y,
        width,
        height,
    })
}

/// Where in its display text `control` shows its caret: the selection's caret,
/// the input method's caret inside its preedit while composing, and the masked
/// position in a password field.
pub(super) fn display_caret(state: &MountedUiInstance, control: u32) -> usize {
    let field = state.text_field(control);
    let selection = field.map_or_else(TextSelection::default, TextFieldState::selection);
    let caret = field.and_then(TextFieldState::composition).map_or_else(
        || selection.caret(),
        |active| active.display_caret(selection.range().start),
    );
    if field_variant::is_password(state.view(), control) {
        acacia_ui_text::masked_offset(&field_variant::display_source(state, control), caret)
    } else {
        caret
    }
}

pub(crate) fn vertical_text_hit(
    state: &MountedUiInstance,
    control: u32,
    down: bool,
) -> Option<TextHit> {
    let (shaped, text) = text_input_shape(state, control)?;
    let selection = state.text_field(control)?.selection();
    let rect = shaped.caret_rect(text, selection.caret(), selection.affinity())?;
    let (layout, _) = text_input_layout(state, control)?;
    let align = state.style(control).text_align;
    let top = rect.top + rect.height * if down { 1.5 } else { -0.5 };
    let x = text_origin_x(&layout, align, shaped, rect.top) + rect.x
        - text_origin_x(&layout, align, shaped, top);
    Some(shaped.hit_test(text, [x, top]))
}

// ---------------------------------------------------------------------------
// Derived control display text
// ---------------------------------------------------------------------------

/// Whether this node is a text input, the only control with display text that
/// is derived rather than stored as an ordered text child.
pub(crate) fn is_text_input(view: MountedDom<'_>, idx: u32) -> bool {
    control_kind(view, idx) == Some(ControlKind::TextInput)
}

/// The placeholder a text input displays right now, or `None` when it holds a
/// committed value, carries an IME preedit, or authored no `placeholder`.
///
/// This is derived per frame from state that already exists -- the ordered text
/// children that hold the committed value, and the uncommitted composition --
/// so the hint never enters the document, the control value, or the text a
/// script reads back through `direct_text_content`.
pub(crate) fn placeholder_display_text<'a>(view: MountedDom<'a>, idx: u32) -> Option<&'a str> {
    if !is_text_input(view, idx) {
        return None;
    }
    let value = view.direct_text_content(idx).unwrap_or_default();
    acacia_ui_text::placeholder_display(
        view.value(idx, "placeholder").unwrap_or_default(),
        &value,
        view.preedit(idx),
    )
}

/// The display text a text input derives instead of storing in the DOM: the IME
/// preedit while composing, the committed value once the field holds one, and
/// the placeholder only while it holds neither.
///
/// `<input>` is an empty element, so a field's value is never an authored text
/// run a parent paints for it -- it is written onto the element itself and has
/// to be derived here to be shaped at all. `None` means the element paints the
/// text children it was authored with, which is what every other element does.
pub(crate) fn control_display_text(state: &MountedUiInstance, idx: u32) -> Option<String> {
    let view = state.view();
    if super::select::is_select(view, idx) {
        return Some(super::select::display(view, idx));
    }
    if !is_text_input(view, idx) {
        return None;
    }
    let display = field_variant::display_source(state, idx);
    if !display.is_empty() {
        return Some(if field_variant::is_password(view, idx) {
            acacia_ui_text::mask_text(&display)
        } else {
            display
        });
    }
    placeholder_display_text(view, idx).map(str::to_owned)
}

/// The ranges a script put on a text field's value, moved onto the text the
/// field displays: past an input method's preedit, which stands in for the
/// selection the composition opened on. A field that displays anything but
/// its value -- a password's mask, or the placeholder of an empty field --
/// draws none.
pub(crate) fn control_display_ranges(
    state: &MountedUiInstance,
    idx: u32,
) -> Vec<acacia_ui_text::ClassedRange> {
    let ranges = &state.nodes[idx as usize].text_ranges;
    let view = state.view();
    if ranges.is_empty()
        || !is_text_input(view, idx)
        || field_variant::is_password(view, idx)
        || field_variant::display_source(state, idx).is_empty()
    {
        return Vec::new();
    }
    let Some((field, active)) = state
        .text_field(idx)
        .and_then(|field| Some((field, field.composition()?)))
    else {
        return ranges.clone();
    };
    let value = state.direct_text_content(idx).unwrap_or_default();
    let replaced = field.selection().range();
    let start = acacia_ui_text::clamp_grapheme_boundary(&value, replaced.start);
    let end = acacia_ui_text::clamp_grapheme_boundary(&value, replaced.end.max(start));
    let moved = |offset: usize| {
        if offset <= start {
            offset
        } else {
            offset.max(end) - end + start + active.preedit.len()
        }
    };
    ranges
        .iter()
        .map(|range| acacia_ui_text::ClassedRange {
            source: moved(range.source.start)..moved(range.source.end),
            class: range.class,
        })
        .collect()
}

/// Drop the derived shape stored under a control's own node index. Called when
/// the derived text disappears -- a composition commits or cancels, or a value
/// arrives and takes the field's display back from its placeholder.
pub(crate) fn remove_control_display_shape(state: &mut MountedUiInstance, control: u32) {
    state.shaped_text.remove(&control);
    state.shaped_text_keys.remove(&control);
    state.shaped_text_atlas_keys.remove(&control);
}

/// The colour a derived placeholder paints with: the authored
/// `placeholder-color`, or by default the field's own text colour at reduced
/// alpha, so an unstyled hint follows the authored palette.
pub(crate) fn placeholder_color(style: &ComputedStyle) -> Color {
    style.placeholder_color.authored().unwrap_or(Color {
        a: style.color.a * PLACEHOLDER_ALPHA,
        ..style.color
    })
}

fn text_input_layout(
    state: &MountedUiInstance,
    control: u32,
) -> Option<(LayoutResult, acacia_ui_style::Transform)> {
    let coordinates = crate::systems::coordinates::absolute_node_coordinates(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        control,
    )?;
    let node = state.nodes[control as usize].taffy_node?;
    let text = crate::systems::coordinates::field_text_rect(
        state.view(),
        &state.layout_tree,
        control,
        node,
        coordinates.border_box,
    );
    Some((text, coordinates.transform))
}

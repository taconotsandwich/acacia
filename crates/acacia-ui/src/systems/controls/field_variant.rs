use crate::mounted::{MountedDom, MountedUiInstance};

pub(crate) fn is_numeric(view: MountedDom<'_>, control: u32) -> bool {
    view.node(control).tag == "input" && view.value(control, "type") == Some("number")
}

pub(crate) fn is_multiline(view: MountedDom<'_>, control: u32) -> bool {
    view.node(control).tag == "textarea"
}

pub(crate) fn is_password(view: MountedDom<'_>, control: u32) -> bool {
    view.node(control).tag == "input" && view.value(control, "type") == Some("password")
}

pub(crate) fn is_search(view: MountedDom<'_>, control: u32) -> bool {
    view.node(control).tag == "input" && view.value(control, "type") == Some("search")
}

/// Source text the field displays before the password policy conceals it.
pub(crate) fn display_source(state: &MountedUiInstance, control: u32) -> String {
    let value = state.direct_text_content(control).unwrap_or_default();
    let Some(field) = state.text_field(control) else {
        return value;
    };
    field.composition().map_or_else(
        || value.clone(),
        |active| active.display_text(&value, field.selection().range()),
    )
}

/// Keep numeric value reads in step with a valid editor draft. An unfinished
/// sign or exponent remains an edit, and does not replace the last number.
pub(crate) fn accept_number(state: &mut MountedUiInstance, control: u32, text: &str) {
    if is_numeric(state.view(), control) {
        if let Some(value) = acacia_ui_controls::parse_value(text) {
            let (min, max) = super::control_range(state.view(), control);
            state.set_value_at(
                control,
                "value",
                &acacia_ui_controls::format_canonical(value.clamp(min, max)),
            );
        }
    }
}

/// Commit a numeric draft by parsing and clamping through the numeric writer.
pub(crate) fn finish_number(state: &mut MountedUiInstance, control: u32) -> Option<f32> {
    if !is_numeric(state.view(), control) || super::text_field_policy(state, control).read_only {
        return None;
    }
    let value = state
        .direct_text_content(control)
        .as_deref()
        .and_then(acacia_ui_controls::parse_value)
        .unwrap_or_else(|| super::control_value(state.view(), control));
    super::set_control_value(state, control, value)
}

pub(crate) fn step_number(state: &mut MountedUiInstance, control: u32, up: bool) -> Option<f32> {
    if !is_numeric(state.view(), control) || super::text_field_policy(state, control).read_only {
        return None;
    }
    let view = state.view();
    let current = view
        .direct_text_content(control)
        .as_deref()
        .and_then(acacia_ui_controls::parse_value)
        .unwrap_or_else(|| super::control_value(view, control));
    let step = view
        .value(control, "step")
        .and_then(acacia_ui_controls::parse_value)
        .filter(|step| *step > 0.0)
        .unwrap_or(1.0);
    let (min, max) = super::control_range(view, control);
    let next = (f64::from(current) + f64::from(step) * if up { 1.0 } else { -1.0 })
        .clamp(f64::from(min), f64::from(max)) as f32;
    let text = state.direct_text_content(control).unwrap_or_default();
    let formatted = acacia_ui_controls::format_canonical(next);
    if text != formatted {
        let policy = super::text_field_policy(state, control);
        let field = state.text_field_mut(control);
        field.apply(&text, policy, acacia_ui_text::TextFieldOp::SelectAll);
        field.apply(
            &text,
            policy,
            acacia_ui_text::TextFieldOp::Commit(&formatted),
        );
    }
    super::set_control_value(state, control, next)
}

pub(crate) fn search_clear_rect(
    view: MountedDom<'_>,
    control: u32,
    layout: &acacia_ui_layout::LayoutResult,
) -> Option<acacia_ui_layout::LayoutResult> {
    if !is_search(view, control)
        || view.style(control).appearance == acacia_ui_style::Appearance::None
        || view.is_disabled(control)
        || matches!(view.value(control, "readonly"), Some(value) if value != "false")
        || view
            .direct_text_content(control)
            .is_none_or(|text| text.is_empty())
    {
        return None;
    }
    let size = layout.height.min(24.0).min(layout.width).max(0.0);
    Some(acacia_ui_layout::LayoutResult {
        x: layout.x + layout.width - size,
        y: layout.y + (layout.height - size) * 0.5,
        width: size,
        height: size,
    })
}

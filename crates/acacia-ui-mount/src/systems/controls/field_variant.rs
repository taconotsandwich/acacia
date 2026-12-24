use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::TextFieldState;

use crate::components::UIControlState;
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;

pub fn is_numeric(view: UITreeView<'_, '_>, control: Entity) -> bool {
    view.tag(control) == "input" && view.value(control, "type") == Some("number")
}

pub fn is_multiline(view: UITreeView<'_, '_>, control: Entity) -> bool {
    view.tag(control) == "textarea"
}

pub fn is_password(view: UITreeView<'_, '_>, control: Entity) -> bool {
    view.tag(control) == "input" && view.value(control, "type") == Some("password")
}

pub fn is_search(view: UITreeView<'_, '_>, control: Entity) -> bool {
    view.tag(control) == "input" && view.value(control, "type") == Some("search")
}

/// Source text the field displays before the password policy conceals it.
pub(crate) fn display_source(view: UITreeView<'_, '_>, control: Entity) -> String {
    let value = view.direct_text_content(control).unwrap_or_default();
    let Some(field) = view.field(control) else {
        return value;
    };
    field.composition().map_or_else(
        || value.clone(),
        |active| active.display_text(&value, field.selection().range()),
    )
}

/// Keep numeric value reads in step with a valid editor draft. An unfinished
/// sign or exponent remains an edit, and does not replace the last number.
pub(crate) fn accept_number(world: &mut World, state: &mut MountedUIInstance, control: Entity, text: &str) {
    let formatted = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        if is_numeric(view, control)
            && let Some(value) = acacia_ui_controls::parse_value(text)
        {
            let (min, max) = super::control_range(view, control);
            Some(acacia_ui_controls::format_canonical(value.clamp(min, max)))
        } else {
            None
        }
    };
    if let Some(formatted) = formatted {
        state.set_value_slot(world, control, "value", &formatted);
    }
}

/// Commit a numeric draft by parsing and clamping through the numeric writer.
pub fn finish_number(world: &mut World, state: &mut MountedUIInstance, control: Entity) -> Option<f32> {
    let value = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        if !is_numeric(view, control) || super::text_field_policy(view, state, control).read_only {
            return None;
        }
        view.direct_text_content(control)
            .as_deref()
            .and_then(acacia_ui_controls::parse_value)
            .unwrap_or_else(|| super::control_value(view, control))
    };
    super::set_control_value(world, state, control, value)
}

pub fn step_number(world: &mut World, state: &mut MountedUIInstance, control: Entity, up: bool) -> Option<f32> {
    let (next, text, policy) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let policy = super::text_field_policy(view, state, control);
        if !is_numeric(view, control) || policy.read_only {
            return None;
        }
        let text = view.direct_text_content(control).unwrap_or_default();
        let current = acacia_ui_controls::parse_value(&text).unwrap_or_else(|| super::control_value(view, control));
        let step = view
            .value(control, "step")
            .and_then(acacia_ui_controls::parse_value)
            .filter(|step| *step > 0.0)
            .unwrap_or(1.0);
        let (min, max) = super::control_range(view, control);
        let next = (f64::from(current) + f64::from(step) * if up { 1.0 } else { -1.0 })
            .clamp(f64::from(min), f64::from(max)) as f32;
        (next, text, policy)
    };
    let formatted = acacia_ui_controls::format_canonical(next);
    if text != formatted
        && let Some(mut c) = world.get_component_mut::<UIControlState>(control)
    {
        let field = c.text_field.get_or_insert_with(TextFieldState::default);
        field.apply(&text, policy, acacia_text::TextFieldOp::SelectAll);
        field.apply(&text, policy, acacia_text::TextFieldOp::Commit(&formatted));
    }
    super::set_control_value(world, state, control, next)
}

pub fn search_clear_rect(
    view: UITreeView<'_, '_>,
    control: Entity,
    layout: &acacia_core::Rect,
) -> Option<acacia_core::Rect> {
    if !is_search(view, control)
        || view.style(control).appearance == acacia_ui_style::Appearance::None
        || view.is_disabled(control)
        || matches!(view.value(control, "readonly"), Some(value) if value != "false")
        || view.direct_text_content(control).is_none_or(|text| text.is_empty())
    {
        return None;
    }
    let size = layout.height.min(24.0).min(layout.width).max(0.0);
    Some(acacia_core::Rect {
        x: layout.x + layout.width - size,
        y: layout.y + (layout.height - size) * 0.5,
        width: size,
        height: size,
    })
}

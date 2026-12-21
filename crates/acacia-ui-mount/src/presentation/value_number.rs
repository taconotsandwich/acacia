//! An input's value as a number (HTML `valueAsNumber`).

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UICommandError, UIElementId};

use super::element_of;
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;
use crate::systems::controls::date_time::DateKind;
use crate::systems::controls::{
    ControlKind, control_kind, control_range, control_value, field_edit, field_variant, picker, set_control_value,
};

pub(crate) fn offers_value_as_number(view: UITreeView<'_, '_>, node: Entity) -> bool {
    DateKind::of(view, node).is_some()
        || field_variant::is_numeric(view, node)
        || control_kind(view, node) == Some(ControlKind::Slider)
}

fn value_as_number_at(view: UITreeView<'_, '_>, node: Entity) -> Option<f64> {
    if let Some(kind) = DateKind::of(view, node) {
        return kind.parse(picker::value(view, node));
    }
    if field_variant::is_numeric(view, node) {
        return view
            .direct_text_content(node)
            .and_then(|text| text.trim().parse::<f64>().ok())
            .filter(|number| number.is_finite());
    }
    Some(f64::from(control_value(view, node)))
}

pub(crate) fn set_value_as_number_at(
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
    number: Option<f64>,
) -> bool {
    let (date_kind, is_numeric, range) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        (
            DateKind::of(view, node),
            field_variant::is_numeric(view, node),
            control_range(view, node),
        )
    };
    if let Some(kind) = date_kind {
        let text = number.and_then(|number| kind.format(number)).unwrap_or_default();
        return picker::set_value(world, state, node, &text);
    }
    let (min, max) = range;
    let number = match number {
        Some(number) => number,
        None if is_numeric => {
            let changed = state.write_text_slot(world, node, "").unwrap_or(false);
            field_edit::sync_committed_baseline(world, state, node);
            return changed;
        }
        None => (f64::from(min) + f64::from(max)) * 0.5,
    };
    let number = number.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
    let changed = set_control_value(world, state, node, number).is_some();
    field_edit::sync_committed_baseline(world, state, node);
    changed
}

pub fn presentation_value_as_number(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Option<f64>, UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    if !offers_value_as_number(view, node) {
        return Err(UICommandError::WrongValueKind);
    }
    Ok(value_as_number_at(view, node))
}

pub fn set_presentation_value_as_number(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    number: Option<f64>,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let offers = {
        let views = UIWorldViews::new(world);
        offers_value_as_number(views.tree(state), node)
    };
    if !offers {
        return Err(UICommandError::PropertyNotWritable);
    }
    if number.is_some_and(|number| !number.is_finite()) {
        return Err(UICommandError::WrongValueKind);
    }
    Ok(set_value_as_number_at(world, state, node, number))
}

//! Forms (HTML §4.10.3, §4.10.21): which form a control belongs to, what a
//! button does to it, what Enter in one of its fields submits, and what
//! resetting it restores.

use acacia_core::Entity;
use acacia_ecs::World;

use crate::components::{UIElement, UIText};
use crate::ecs_dom::{UITreeView, UIWorldViews, ui_children};
use crate::mounted::MountedUIInstance;

use super::{ControlKind, control_kind, is_within_disabled_control};

/// The tag an author groups form controls with.
pub(crate) const FORM_TAG: &str = "form";

/// The attribute naming a control's form by id, wherever the control is.
pub(crate) const FORM_ATTRIBUTE: &str = "form";

/// The form `control` belongs to (HTML §4.10.18.3, reset the form owner).
/// A control with a `form` attribute belongs to the first element in tree
/// order whose id it names when that element is a `<form>`, and to no form
/// otherwise; a control without one belongs to the nearest `<form>` it is
/// written in, or to none.
pub fn owner(view: UITreeView<'_, '_>, control: Entity) -> Option<Entity> {
    if let Some(id) = view.value(control, FORM_ATTRIBUTE) {
        return tree_order(view)
            .find(|&idx| view.id(idx) == Some(id))
            .filter(|&idx| view.tag(idx) == FORM_TAG);
    }
    let mut current = view.parent(control);
    while let Some(idx) = current {
        if view.tag(idx) == FORM_TAG {
            return Some(idx);
        }
        current = view.parent(idx);
    }
    None
}

/// Every node of the document in tree order.
pub(crate) fn tree_order<'a, 'w>(view: UITreeView<'a, 'w>) -> impl Iterator<Item = Entity> + 'a {
    view.pre_order()
}

/// Whether `idx` is a submit button (HTML §4.10.6): a `<button>` whose `type`
/// is `submit`, missing or not a type HTML knows, or an `<input>` of type
/// `submit`.
pub fn is_submit_button(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    match view.tag(idx) {
        "button" => {
            control_kind(view, idx) == Some(ControlKind::Button)
                && !view
                    .value(idx, "type")
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("reset") || kind.eq_ignore_ascii_case("button"))
        }
        "input" => view
            .value(idx, "type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("submit")),
        _ => false,
    }
}

/// Whether `idx` is a reset button (HTML §4.10.6): a `<button>` or `<input>`
/// of type `reset`.
pub fn is_reset_button(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    matches!(view.tag(idx), "button" | "input")
        && control_kind(view, idx) == Some(ControlKind::Button)
        && view
            .value(idx, "type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("reset"))
}

/// What Enter in a form's field asks of the form (HTML §4.10.21.2, implicit
/// submission).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImplicitSubmission {
    /// Activate the form's default button, which submits it unless disabled.
    Activate(Entity),
    /// Submit the form itself: it has no submit button and this is the only
    /// field that would otherwise wait for one.
    Submit(Entity),
}

/// What Enter in the single-line field `field` submits, if anything. A form
/// with a submit button submits through the first one in tree order, its
/// default button, and does nothing when that one is disabled; a form with
/// none submits on its own only when it holds one field of the kinds that
/// block implicit submission.
pub fn implicit_submission(view: UITreeView<'_, '_>, field: Entity) -> Option<ImplicitSubmission> {
    let form = owner(view, field)?;
    let owned = owned_controls(view, form);
    if let Some(&button) = owned.iter().find(|&&idx| is_submit_button(view, idx)) {
        return (!is_within_disabled_control(view, button)).then_some(ImplicitSubmission::Activate(button));
    }
    let blocking = owned
        .iter()
        .filter(|&&idx| blocks_implicit_submission(view, idx))
        .count();
    (blocking == 1).then_some(ImplicitSubmission::Submit(form))
}

/// Whether `idx` is a field that blocks implicit submission (HTML §4.10.21.2):
/// an `<input>` whose type takes text, a number or a date.
fn blocks_implicit_submission(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    if view.tag(idx) != "input" {
        return false;
    }
    let kind = view.value(idx, "type").map(str::to_ascii_lowercase);
    matches!(
        kind.as_deref(),
        None | Some(
            "" | "text"
                | "search"
                | "url"
                | "tel"
                | "email"
                | "password"
                | "date"
                | "month"
                | "week"
                | "time"
                | "datetime-local"
                | "number"
        )
    )
}

/// The controls `form` owns, in tree order: those written in it and those
/// anywhere else whose `form` attribute names it.
fn owned_controls(view: UITreeView<'_, '_>, form: Entity) -> Vec<Entity> {
    tree_order(view)
        .filter(|&idx| control_kind(view, idx).is_some() && owner(view, idx) == Some(form))
        .collect()
}

/// Reset `form` (HTML §4.10.21.4): every checkbox and radio it owns goes back
/// to its written `checked`, every range input and text field to its written
/// `value`, every textarea to its written text, and every select to the
/// options carrying `selected`, a single select without one to its first
/// enabled option. Answers whether anything changed. A reset fires no `input`
/// or `change`, as in HTML.
pub fn reset(world: &mut World, state: &mut MountedUIInstance, form: Entity) -> bool {
    let owned = {
        let views = UIWorldViews::new(world);
        owned_controls(views.tree(state), form)
    };
    let written = |world: &World, control: Entity, name: &str| {
        world
            .get::<UIElement>(control)
            .and_then(|el| el.authored_attribute(name).map(str::to_owned))
    };
    let written_checked = |world: &World, control: Entity| {
        written(world, control, "checked").is_some_and(|checked| checked != "false" && checked != "mixed")
    };
    let mut changed = false;
    // Every box written unchecked goes off before any written checked goes on,
    // so turning a radio on is the last word its group hears.
    for wanted in [false, true] {
        for &control in &owned {
            let is_two_state = {
                let views = UIWorldViews::new(world);
                control_kind(views.tree(state), control).is_some_and(ControlKind::is_two_state)
            };
            if is_two_state && written_checked(world, control) == wanted {
                changed |= super::set_checked(world, state, control, wanted);
            }
        }
    }
    for control in owned {
        let kind = {
            let views = UIWorldViews::new(world);
            control_kind(views.tree(state), control)
        };
        match kind {
            Some(ControlKind::Slider) => {
                let (value, before) = {
                    let views = UIWorldViews::new(world);
                    let view = views.tree(state);
                    let value = written(world, control, "value")
                        .as_deref()
                        .and_then(acacia_ui_controls::parse_value)
                        .unwrap_or_else(|| {
                            let (min, max) = super::control_range(view, control);
                            ((f64::from(min) + f64::from(max)) * 0.5) as f32
                        });
                    (value, super::control_value(view, control))
                };
                changed |= super::set_control_value(world, state, control, value).is_some_and(|after| after != before);
            }
            Some(ControlKind::TextInput) => {
                let default = if world.get::<UIElement>(control).is_some_and(|el| el.tag == "textarea") {
                    ui_children(world, control)
                        .into_iter()
                        .filter_map(|child| world.get::<UIText>(child).map(|t| t.authored.clone()))
                        .collect::<String>()
                } else {
                    written(world, control, "value").unwrap_or_default()
                };
                changed |= state.write_text_slot(world, control, &default).unwrap_or(false);
                super::field_edit::sync_committed_baseline(world, state, control);
            }
            Some(ControlKind::Select) => changed |= super::select::initialize_one(world, state, control),
            Some(ControlKind::Color | ControlKind::DateTime | ControlKind::File) => {
                changed |= super::picker::reset(world, state, control)
            }
            _ => {}
        }
    }
    changed
}

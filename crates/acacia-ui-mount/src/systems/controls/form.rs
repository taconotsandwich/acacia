//! Forms (HTML §4.10.3, §4.10.21): which form a control belongs to, what a
//! button does to it, what Enter in one of its fields submits, and what
//! resetting it restores.

use crate::mounted::{MountedDom, MountedUiInstance};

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
pub fn owner(view: MountedDom<'_>, control: u32) -> Option<u32> {
    if let Some(id) = view.value(control, FORM_ATTRIBUTE) {
        return tree_order(view)
            .find(|&idx| view.node(idx).id.as_deref() == Some(id))
            .filter(|&idx| view.node(idx).tag == FORM_TAG);
    }
    let mut current = view.parent(control);
    while let Some(idx) = current {
        if view.node(idx).tag == FORM_TAG {
            return Some(idx);
        }
        current = view.parent(idx);
    }
    None
}

/// Every node of the document in tree order.
pub(crate) fn tree_order(view: MountedDom<'_>) -> impl Iterator<Item = u32> + '_ {
    let mut stack = vec![view.root()];
    std::iter::from_fn(move || {
        let idx = stack.pop()?;
        stack.extend(view.children(idx).iter().rev().copied());
        Some(idx)
    })
}

/// Whether `idx` is a submit button (HTML §4.10.6): a `<button>` whose `type`
/// is `submit`, missing or not a type HTML knows, or an `<input>` of type
/// `submit`.
pub fn is_submit_button(view: MountedDom<'_>, idx: u32) -> bool {
    match view.node(idx).tag.as_str() {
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
pub fn is_reset_button(view: MountedDom<'_>, idx: u32) -> bool {
    matches!(view.node(idx).tag.as_str(), "button" | "input")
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
    Activate(u32),
    /// Submit the form itself: it has no submit button and this is the only
    /// field that would otherwise wait for one.
    Submit(u32),
}

/// What Enter in the single-line field `field` submits, if anything. A form
/// with a submit button submits through the first one in tree order, its
/// default button, and does nothing when that one is disabled; a form with
/// none submits on its own only when it holds one field of the kinds that
/// block implicit submission.
pub fn implicit_submission(view: MountedDom<'_>, field: u32) -> Option<ImplicitSubmission> {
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
fn blocks_implicit_submission(view: MountedDom<'_>, idx: u32) -> bool {
    if view.node(idx).tag != "input" {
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
fn owned_controls(view: MountedDom<'_>, form: u32) -> Vec<u32> {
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
pub fn reset(state: &mut MountedUiInstance, form: u32) -> bool {
    let owned = owned_controls(state.view(), form);
    let written = |state: &MountedUiInstance, control: u32, name: &str| {
        state.dom().nodes[control as usize].attribute(name).map(str::to_owned)
    };
    let written_checked = |state: &MountedUiInstance, control: u32| {
        written(state, control, "checked").is_some_and(|checked| checked != "false" && checked != "mixed")
    };
    let mut changed = false;
    // Every box written unchecked goes off before any written checked goes on,
    // so turning a radio on is the last word its group hears.
    for wanted in [false, true] {
        for &control in &owned {
            if control_kind(state.view(), control).is_some_and(ControlKind::is_two_state)
                && written_checked(state, control) == wanted
            {
                changed |= super::set_checked(state, control, wanted);
            }
        }
    }
    for control in owned {
        match control_kind(state.view(), control) {
            Some(ControlKind::Slider) => {
                let value = written(state, control, "value")
                    .as_deref()
                    .and_then(acacia_ui_controls::parse_value)
                    .unwrap_or_else(|| {
                        let (min, max) = super::control_range(state.view(), control);
                        ((f64::from(min) + f64::from(max)) * 0.5) as f32
                    });
                let before = super::control_value(state.view(), control);
                changed |= super::set_control_value(state, control, value).is_some_and(|after| after != before);
            }
            Some(ControlKind::TextInput) => {
                let default = if state.view().node(control).tag == "textarea" {
                    let dom = state.dom();
                    dom.direct_text_nodes(control)
                        .filter_map(|text| dom.nodes[text as usize].text())
                        .collect::<String>()
                } else {
                    written(state, control, "value").unwrap_or_default()
                };
                if let Some(mut live) = state.live_node_mut(control) {
                    changed |= live.write_text(&default).unwrap_or(false);
                }
                super::field_edit::sync_committed_baseline(state, control);
            }
            Some(ControlKind::Select) => changed |= super::select::initialize_one(state, control),
            Some(ControlKind::Color | ControlKind::DateTime | ControlKind::File) => {
                changed |= super::picker::reset(state, control)
            }
            _ => {}
        }
    }
    changed
}

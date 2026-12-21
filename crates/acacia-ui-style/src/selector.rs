mod atoms;
mod authored;
mod canonical;
mod direction;
mod language;
mod matching;
mod state_name;

use crate::pseudo::PseudoState;
use crate::specified::Declaration;
use acacia_core::Entity;
use acacia_text::Direction;
use acacia_ui_api::UIStateId;
pub use atoms::{AcaciaSelector, AtomIdent, AtomNs, AttrValue};
pub use authored::{PseudoClass, PseudoElement, SelectorParser};
pub use canonical::{CanonicalSelector, Specificity};
pub(crate) use canonical::{SelectorKey, parse_selectors};
use cssparser::Parser;
pub use direction::participates_in_auto_directionality;
pub(crate) use language::{LANG_ATTRIBUTE, stated_language};
pub use matching::StateReach;

/// Trait providing read-only DOM tree access for CSS selector matching.
///
/// Implementations supply per-node metadata (tag, id, classes, pseudo state)
/// and structural information (parent, children) so that the `selectors` crate
/// can evaluate descendant, child, and sibling combinators.
pub trait DomAccess {
    fn tag(&self, idx: Entity) -> &str;
    fn id(&self, idx: Entity) -> Option<&str>;
    fn classes(&self, idx: Entity) -> &[String];
    fn pseudo_state(&self, idx: Entity) -> PseudoState;
    fn parent_idx(&self, idx: Entity) -> Option<Entity>;
    /// Number of element children. Text nodes are deliberately excluded from
    /// selector sibling and structural-pseudo calculations.
    fn child_count(&self, idx: Entity) -> usize;
    /// Element child at `position`, excluding intervening text nodes.
    fn child_at(&self, idx: Entity, position: usize) -> Option<Entity>;

    /// Previous element sibling of `idx` under its parent, if any.
    fn prev_element_sibling(&self, idx: Entity) -> Option<Entity> {
        let parent = self.parent_idx(idx)?;
        let count = self.child_count(parent);
        let pos = (0..count).find(|&i| self.child_at(parent, i) == Some(idx))?;
        (0..pos).rev().find_map(|i| self.child_at(parent, i))
    }

    /// Next element sibling of `idx` under its parent, if any.
    fn next_element_sibling(&self, idx: Entity) -> Option<Entity> {
        let parent = self.parent_idx(idx)?;
        let count = self.child_count(parent);
        let pos = (0..count).find(|&i| self.child_at(parent, i) == Some(idx))?;
        (pos + 1..count).find_map(|i| self.child_at(parent, i))
    }

    /// First element child of `idx`, if any.
    fn first_element_child(&self, idx: Entity) -> Option<Entity> {
        (0..self.child_count(idx)).find_map(|i| self.child_at(idx, i))
    }

    /// Last element child of `idx`, if any.
    fn last_element_child(&self, idx: Entity) -> Option<Entity> {
        (0..self.child_count(idx)).rev().find_map(|i| self.child_at(idx, i))
    }

    /// Whether the node has any element or text content. This is distinct from
    /// `child_count` because CSS `:empty` treats text as content even though
    /// text does not participate in element sibling selectors.
    fn has_content(&self, idx: Entity) -> bool {
        self.child_count(idx) != 0
    }

    fn attribute(&self, _idx: Entity, _name: &str) -> Option<&str> {
        None
    }

    /// The value the document gave this attribute, ignoring anything a runtime
    /// surface has written over it.
    ///
    /// This is what `content: attr(name)` reads. Keeping it separate from
    /// [`Self::attribute`] is what stops a derived box from becoming a channel
    /// for arbitrary runtime writes: a selector asks what an element is now,
    /// while a box's content is settled by the document that derived it.
    /// Defaults to nothing, so a tree that carries no authored attributes
    /// resolves every `attr()` to the empty string.
    fn authored_attribute(&self, _idx: Entity, _name: &str) -> Option<&str> {
        None
    }

    /// The element's `style` attribute, already parsed. A compiled document
    /// carries declarations, never the authored text, so nothing downstream of
    /// the compiler parses an inline style again.
    fn inline_declarations(&self, _idx: Entity) -> &[Declaration] {
        &[]
    }

    /// Whether the node's runtime control state is checked, surfacing the
    /// `DomNode::is_checked` accessor to the `:checked` selector. Defaults to
    /// `false` for nodes that carry no checkable control state.
    fn is_checked(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether the node's control is disabled, surfacing `DomNode::is_disabled`
    /// and the inheritance [`is_control_disabled`] applies (an ancestor
    /// `<fieldset disabled>`, an option's parent `<optgroup disabled>`) to the
    /// `:disabled` selector. Defaults to `false`.
    fn is_disabled(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether the node is a control that can be disabled and is currently
    /// enabled, answering `:enabled`. Defaults to `false`.
    fn is_enabled(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether the node is editable by the user, answering `:read-write`.
    /// Defaults to `false`.
    fn is_read_write(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether the node cannot be edited by the user, answering `:read-only`.
    /// By CSS/HTML rules this is the exact complement of `:read-write`.
    fn is_read_only(&self, idx: Entity) -> bool {
        !self.is_read_write(idx)
    }

    /// Whether a range-limited control's current value lies within its bounds,
    /// answering `:in-range`. Defaults to `false`.
    fn is_in_range(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether a range-limited control's current value lies outside its bounds,
    /// answering `:out-of-range`. Defaults to `false`.
    fn is_out_of_range(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether the control is the initially checked or selected control in its
    /// group, answering `:default`. Defaults to `false`.
    fn is_default(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether `details`, `dialog`, or `select` is in its open state, answering
    /// `:open`. Defaults to `false`.
    fn is_open(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether a `[popover]` element is open in the top layer, answering
    /// `:popover-open`. Defaults to `false`.
    fn is_popover_open(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether a `dialog` is currently shown modally, answering `:modal`.
    /// Defaults to `false`.
    fn is_modal(&self, _idx: Entity) -> bool {
        false
    }

    /// The `select` whose picker the node is, which `::picker(select)` rules
    /// are matched against when the picker is styled. Defaults to `None`.
    fn select_picker_owner(&self, _idx: Entity) -> Option<Entity> {
        None
    }

    /// Whether one custom presentation state is set on the node, answering the
    /// `:state()` selector. The state is the identifier
    /// [`crate::custom_state::intern_custom_state`] handed out for the name the
    /// author wrote, which is the same identifier the surface that set the
    /// state was given. Defaults to `false` for a tree that carries no
    /// runtime state.
    fn has_custom_state(&self, _idx: Entity, _state: UIStateId) -> bool {
        false
    }

    /// Whether the node's control is neither on nor off, answering
    /// `:indeterminate`. A checkbox left in the mixed state is not checked and
    /// is not unchecked, so it is the one control state `:checked` and its
    /// negation both refuse. Defaults to `false`.
    fn is_indeterminate(&self, _idx: Entity) -> bool {
        false
    }

    /// Whether the field is showing its placeholder rather than text it holds,
    /// answering `:placeholder-shown`. The hint is derived per frame and never
    /// enters the document, so nothing but the runtime can answer this.
    /// Defaults to `false`.
    fn is_placeholder_shown(&self, _idx: Entity) -> bool {
        false
    }

    /// The resolved `display` of an ancestor when available, used to skip
    /// `display: contents` wrappers during CSS Display 3 §2.7 blockification.
    fn computed_display(&self, _idx: Entity) -> Option<crate::property::Display> {
        None
    }

    /// The direction the node's own text gives it when its direction is
    /// automatic (HTML "auto directionality"), for `dir=auto` and `bdi`: a
    /// text control's value, or else the text inside the node in tree order,
    /// leaving out the elements [`participates_in_auto_directionality`]
    /// refuses. The first strong character decides, by the Unicode
    /// bidirectional algorithm's rules P2 and P3. `None` when no character is
    /// strong; that is also the default, for a tree that holds no text.
    fn auto_directionality(&self, _idx: Entity) -> Option<Direction> {
        None
    }
}

/// Whether `tag` names an element that participates in `:enabled` / `:disabled`.
pub fn can_be_disabled(tag: &str) -> bool {
    matches!(
        tag,
        "button"
            | "input"
            | "select"
            | "textarea"
            | "optgroup"
            | "option"
            | "fieldset"
            | "acacia-tabs"
            | "acacia-tab"
            | "acacia-split-view"
    )
}

fn attribute_is_enabled_flag(value: Option<&str>) -> bool {
    matches!(value, Some(v) if v != "false")
}

/// Evaluate HTML disabled inheritance (`disabled` attribute, `<fieldset disabled>`
/// exempting descendants of its first `<legend>` element child, and
/// `<acacia-tabs>` on `<acacia-tab>`). An option only inherits disabled state
/// from its parent `<optgroup>`.
pub fn is_control_disabled<D: DomAccess + ?Sized>(
    dom: &D,
    idx: Entity,
    own_disabled: impl Fn(&D, Entity) -> bool,
) -> bool {
    let tag = dom.tag(idx);
    if !can_be_disabled(tag) {
        return false;
    }
    if own_disabled(dom, idx) {
        return true;
    }
    if tag == "option" {
        return dom
            .parent_idx(idx)
            .is_some_and(|parent| dom.tag(parent) == "optgroup" && own_disabled(dom, parent));
    }
    let mut child = idx;
    let mut current = dom.parent_idx(idx);
    while let Some(parent) = current {
        let parent_tag = dom.tag(parent);
        if parent_tag == "fieldset" && own_disabled(dom, parent) {
            let first_legend = (0..dom.child_count(parent))
                .filter_map(|position| dom.child_at(parent, position))
                .find(|&candidate| dom.tag(candidate) == "legend");
            if first_legend != Some(child) {
                return true;
            }
        }
        if tag == "acacia-tab" && parent_tag == "acacia-tabs" && own_disabled(dom, parent) {
            return true;
        }
        child = parent;
        current = dom.parent_idx(parent);
    }
    false
}

/// Shared `:enabled` rule: a disableable control that is not disabled.
pub fn is_control_enabled<D: DomAccess + ?Sized>(dom: &D, idx: Entity) -> bool {
    can_be_disabled(dom.tag(idx)) && !dom.is_disabled(idx)
}

/// Whether `(tag, type)` accepts user-editable text for `:read-write`.
pub fn is_editable_text_control(tag: &str, input_type: Option<&str>) -> bool {
    match tag {
        "textarea" => true,
        "input" => !input_type.is_some_and(|kind| {
            matches!(
                kind.to_ascii_lowercase().as_str(),
                "checkbox" | "radio" | "range" | "hidden" | "button" | "submit" | "reset" | "image" | "file" | "color"
            )
        }),
        _ => false,
    }
}

/// Shared `:read-write` rule combining editability, writable slot availability,
/// `readonly`, and disabled state.
pub fn is_control_read_write<D: DomAccess + ?Sized>(dom: &D, idx: Entity, has_text_slot: bool) -> bool {
    has_text_slot
        && is_editable_text_control(dom.tag(idx), dom.attribute(idx, "type"))
        && !attribute_is_enabled_flag(dom.attribute(idx, "readonly"))
        && !dom.is_disabled(idx)
}

fn parse_finite_f32(raw: Option<&str>) -> Option<f32> {
    raw?.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

/// Returns `Some(true)` if the element has range bounds and its value is within
/// them, `Some(false)` if out of bounds, or `None` if not range-limited.
pub fn control_range_status(
    tag: &str,
    input_type: Option<&str>,
    min: Option<&str>,
    max: Option<&str>,
    raw_value: Option<&str>,
) -> Option<bool> {
    if tag != "input" {
        return None;
    }
    let kind = input_type?;
    if kind.eq_ignore_ascii_case("range") {
        // HTML range inputs clamp their value into `[min, max]`.
        return Some(true);
    }
    if !kind.eq_ignore_ascii_case("number") {
        return None;
    }
    let min_bound = parse_finite_f32(min);
    let max_bound = parse_finite_f32(max);
    if min_bound.is_none() && max_bound.is_none() {
        return None;
    }
    let Some(value_str) = raw_value else {
        return Some(true);
    };
    if value_str.trim().is_empty() {
        return Some(true);
    }
    let Some(value) = parse_finite_f32(Some(value_str)) else {
        return Some(true);
    };
    Some(min_bound.is_none_or(|lo| value >= lo) && max_bound.is_none_or(|hi| value <= hi))
}

/// Shared `:default` rule over static authored `checked` / `selected` attributes.
pub fn is_default_control<D: DomAccess + ?Sized>(dom: &D, idx: Entity) -> bool {
    match dom.tag(idx) {
        "input" => {
            let checkable = dom
                .attribute(idx, "type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox") || kind.eq_ignore_ascii_case("radio"));
            checkable
                && matches!(
                    dom.authored_attribute(idx, "checked"),
                    Some(value) if value != "false" && value != "mixed"
                )
        }
        "option" => attribute_is_enabled_flag(dom.authored_attribute(idx, "selected")),
        _ => false,
    }
}

/// Shared static `:open` check for `details` and `dialog` from the `open` attribute.
pub fn has_open_attribute<D: DomAccess + ?Sized>(dom: &D, idx: Entity) -> bool {
    matches!(dom.tag(idx), "details" | "dialog") && dom.attribute(idx, "open").is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectorMatch {
    pub specificity: Specificity,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unsupported selector `{selector}`")]
pub struct SelectorMatchError {
    selector: String,
}

pub fn parse_selector_list(selector_text: &str) -> Result<Vec<CanonicalSelector>, SelectorMatchError> {
    let mut parser = Parser::new(selector_text);
    let selectors = parse_selectors(&mut parser).map_err(|_| SelectorMatchError {
        selector: selector_text.to_owned(),
    })?;
    parser.expect_exhausted().map_err(|_| SelectorMatchError {
        selector: selector_text.to_owned(),
    })?;
    Ok(selectors)
}

pub fn match_selector_text(
    dom: &dyn DomAccess,
    node_index: Entity,
    selector_text: &str,
) -> Result<Option<SelectorMatch>, SelectorMatchError> {
    Ok(parse_selector_list(selector_text)?
        .iter()
        .filter(|selector| selector.matches(dom, node_index))
        .map(CanonicalSelector::specificity)
        .max()
        .map(|specificity| SelectorMatch { specificity }))
}

#[cfg(test)]
#[path = "tests/selector/dir_lang.rs"]
mod tests;

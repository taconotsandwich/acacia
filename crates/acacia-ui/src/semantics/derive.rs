//! Deriving the semantic tree from one mounted document.
//!
//! Every fact is read from the mounted instance: the role from what the element
//! is, the name and description from what the author wrote and what the element
//! says, the value and state from the mounted control state the input path
//! already drives, and the bounds from the layout the player sees. Nothing is
//! stored twice, and nothing here writes.

use super::tree::parents as tree_parents;
use acacia_ui_api::UiElementId;
use acacia_ui_controls::ProgressDisplay;
use acacia_ui_style::{Display, Visibility};

use super::{
    UiSemanticActions, UiSemanticNode, UiSemanticRole, UiSemanticState, UiSemanticTree,
    UiSemanticValue, DESCRIPTION_ATTRIBUTE, LABEL_ATTRIBUTE, ROLE_ATTRIBUTE, VALUE_ATTRIBUTE,
};
use crate::mounted::{MountedDom, MountedUiInstance};
use crate::systems::controls::{
    control_kind, control_range, control_value, is_within_disabled_control, progress, ControlKind,
};

impl MountedUiInstance {
    /// What this mount means, derived from its nodes and the state on them.
    pub fn derive_semantics(&self) -> UiSemanticTree {
        let mut nodes = Vec::new();
        visit(self, self.root(), None, &mut nodes);
        tree_parents(self, &mut nodes);
        let included: Vec<_> = nodes.iter().map(|node| node.id).collect();
        for node in &mut nodes {
            node.active_descendant = node.active_descendant.filter(|id| included.contains(id));
        }
        let root = nodes.first().map(|node| node.id);
        let focus = self
            .focused_node
            .map(|node| self.identify(node))
            .filter(|id| nodes.iter().any(|node| node.id == *id));
        UiSemanticTree { root, focus, nodes }
    }
}

/// Walk one node and everything under it, appending what is perceivable.
///
/// `parent` is the position in `out` of the nearest included ancestor. An
/// element hidden by `visibility` contributes nothing itself but keeps that
/// ancestor for its children, so a descendant that resolves back to visible
/// reappears in the tree exactly where a reader would expect it.
fn visit(
    instance: &MountedUiInstance,
    index: u32,
    parent: Option<usize>,
    out: &mut Vec<UiSemanticNode>,
) {
    let view = instance.view();
    if !view.node(index).is_element() {
        return;
    }
    let style = view.style(index);
    if style.display == Display::None || !crate::systems::controls::split::shown(view, index) {
        // Out of layout, paint and hit testing, and out of semantics with them.
        return;
    }
    let included = if style.visibility == Visibility::Hidden {
        parent
    } else {
        let position = out.len();
        let parent_id = parent.map(|slot| out[slot].id);
        out.push(node_for(instance, index, parent_id));
        if let Some(slot) = parent {
            let id = out[position].id;
            out[slot].children.push(id);
        }
        Some(position)
    };
    for &child in view.children(index) {
        visit(instance, child, included, out);
    }
}

/// One included element.
fn node_for(
    instance: &MountedUiInstance,
    index: u32,
    parent: Option<UiElementId>,
) -> UiSemanticNode {
    let view = instance.view();
    let role = role_of(instance, index);
    let state = state_of(instance, index, role);
    UiSemanticNode {
        table: super::table::info(instance, index),
        level: instance.nodes[index as usize]
            .item_depth
            .map(|depth| depth + 1),
        id: instance.identify(index),
        node: index,
        role,
        name: name_of(view, index, role),
        description: authored(view, index, DESCRIPTION_ATTRIBUTE),
        value: value_of(instance, index, role),
        state,
        bounds: instance
            .layout_rect(index)
            .map(|rect| [rect.x, rect.y, rect.width, rect.height])
            .unwrap_or_default(),
        parent,
        children: Vec::new(),
        active_descendant: if role == UiSemanticRole::ComboBox {
            crate::systems::controls::select::options(view, index)
                .into_iter()
                .find(|&option| crate::systems::controls::select::is_active(view, option))
                .map(|option| instance.identify(option))
        } else {
            None
        },
        actions: {
            let mut actions = actions_of(role, state);
            if instance
                .collection_focus_at(index)
                .is_some_and(|focus| focus.local == 0)
                && !state.disabled
            {
                actions.focus = true;
                actions.invoke = true;
            }
            if role == UiSemanticRole::ColumnHeader && !state.disabled {
                let sortable = instance
                    .table_column(index)
                    .is_some_and(|(table, column)| instance.tables[table].columns[column].sortable);
                actions.focus = sortable;
                actions.invoke = sortable;
            }
            if !state.disabled && crate::systems::controls::field_variant::is_numeric(view, index) {
                actions.set_value = true;
            }
            if state.read_only {
                actions.set_value = false;
                actions.set_text = false;
            }
            actions
        },
    }
}

/// One authored or written attribute, when it says something.
fn authored(view: MountedDom<'_>, index: u32, name: &str) -> Option<String> {
    view.value(index, name)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// The role an author named, or the one the element derives from what it is.
fn role_of(instance: &MountedUiInstance, index: u32) -> UiSemanticRole {
    let view = instance.view();
    if let Some(named) = view
        .value(index, ROLE_ATTRIBUTE)
        .and_then(UiSemanticRole::from_authored)
    {
        return named;
    }
    if index == instance.root() {
        return UiSemanticRole::Document;
    }
    if instance.nodes[index as usize].item_depth.is_some() {
        return UiSemanticRole::TreeItem;
    }
    if view.node(index).tag == "list-view" {
        return UiSemanticRole::ListBox;
    }
    if instance.nodes[index as usize].item_key.is_some()
        && view
            .parent(index)
            .is_some_and(|parent| view.node(parent).tag == "list-view")
    {
        return UiSemanticRole::Option;
    }
    if view.node(index).tag == "tree-view" {
        return UiSemanticRole::Tree;
    }
    if let Some(role) = super::table::role(instance, index) {
        return role;
    }
    match control_kind(view, index) {
        Some(ControlKind::Button) => return UiSemanticRole::Button,
        Some(ControlKind::Toggle) => return UiSemanticRole::CheckBox,
        Some(ControlKind::Radio) => return UiSemanticRole::Radio,
        Some(ControlKind::Slider) => return UiSemanticRole::Slider,
        Some(ControlKind::TextInput) => return UiSemanticRole::TextInput,
        Some(ControlKind::Select) => return UiSemanticRole::ComboBox,
        Some(ControlKind::Option) => return UiSemanticRole::Option,
        Some(ControlKind::Tab) => return UiSemanticRole::Tab,
        Some(ControlKind::FoldoutHeader) => return UiSemanticRole::Disclosure,
        Some(ControlKind::SplitView) => return UiSemanticRole::Splitter,
        None => {}
    }
    // A progress bar is not a control kind -- nothing presses one -- but it is
    // still what it is to a reader.
    if crate::systems::controls::select::popup_owner(view, index).is_some() {
        return UiSemanticRole::ListBox;
    }
    if view.node(index).tag == "tabs" {
        return UiSemanticRole::TabList;
    }
    if crate::systems::controls::panels::tabs_owner(view, index).is_some() {
        return UiSemanticRole::TabPanel;
    }
    if progress::is_progress(view, index) {
        return UiSemanticRole::Progress;
    }
    if view.node(index).tag == "img" {
        return UiSemanticRole::Image;
    }
    // Text an element carries itself is what a reader announces; a box that
    // only arranges other elements is announced as the group it is.
    let carries_text = view
        .children(index)
        .iter()
        .all(|child| !view.node(*child).is_element())
        && view
            .direct_text_content(index)
            .is_some_and(|text| !text.trim().is_empty());
    if carries_text {
        UiSemanticRole::Label
    } else {
        UiSemanticRole::Group
    }
}

/// What the element is called.
///
/// An authored `accessibility-label` always wins. An image falls back to its
/// `alt` text, and everything but a text input -- whose text is its value, not
/// its name -- falls back to the text it carries.
fn name_of(view: MountedDom<'_>, index: u32, role: UiSemanticRole) -> Option<String> {
    if let Some(label) = authored(view, index, LABEL_ATTRIBUTE) {
        return Some(label);
    }
    if crate::systems::controls::field_variant::is_password(view, index) {
        return None;
    }
    if role == UiSemanticRole::Image {
        return authored(view, index, "alt");
    }
    if role == UiSemanticRole::TextInput {
        return None;
    }
    view.direct_text_content(index)
        .filter(|text| !text.trim().is_empty())
}

/// The value the element holds.
fn value_of(instance: &MountedUiInstance, index: u32, role: UiSemanticRole) -> UiSemanticValue {
    let view = instance.view();
    if crate::systems::controls::field_variant::is_numeric(view, index) {
        return number(view, index);
    }
    if crate::systems::controls::field_variant::is_password(view, index) {
        return UiSemanticValue::Text(acacia_ui_text::mask_text(
            &view.direct_text_content(index).unwrap_or_default(),
        ));
    }
    if let Some(authored) = authored(view, index, VALUE_ATTRIBUTE) {
        return UiSemanticValue::Text(authored);
    }
    match role {
        UiSemanticRole::CheckBox | UiSemanticRole::Radio => {
            UiSemanticValue::Toggle(view.is_checked(index))
        }
        UiSemanticRole::Slider => number(view, index),
        UiSemanticRole::ComboBox => {
            UiSemanticValue::Text(crate::systems::controls::select::display(view, index))
        }
        UiSemanticRole::Splitter => {
            let (min, max) = crate::systems::controls::split::range(instance, index);
            UiSemanticValue::Number {
                value: control_value(view, index),
                min,
                max,
            }
        }
        UiSemanticRole::TextInput => {
            UiSemanticValue::Text(view.direct_text_content(index).unwrap_or_default())
        }
        // Work that cannot say how far along it is holds no number to report.
        // The state says so; a number nobody believes would not.
        UiSemanticRole::Progress => match progress::display(view, index) {
            Some(ProgressDisplay::Determinate(_)) => number(view, index),
            _ => UiSemanticValue::None,
        },
        _ => UiSemanticValue::None,
    }
}

/// The number an element holds, and the range it moves in.
fn number(view: MountedDom<'_>, index: u32) -> UiSemanticValue {
    let (min, max) = control_range(view, index);
    UiSemanticValue::Number {
        value: control_value(view, index),
        min,
        max,
    }
}

/// What is true of the element right now.
fn state_of(instance: &MountedUiInstance, index: u32, role: UiSemanticRole) -> UiSemanticState {
    let view = instance.view();
    let two_state = matches!(role, UiSemanticRole::CheckBox | UiSemanticRole::Radio);
    UiSemanticState {
        disabled: is_within_disabled_control(view, index) || view.is_disabled(index),
        read_only: control_kind(view, index) == Some(ControlKind::TextInput)
            && crate::systems::controls::text_field_policy(instance, index).read_only,
        selected: view.is_selected(index),
        orientation: matches!(role, UiSemanticRole::Splitter | UiSemanticRole::TabList).then(
            || {
                if view.value(index, "orientation") == Some("vertical") {
                    acacia_window::WindowAccessibilityOrientation::Vertical
                } else {
                    acacia_window::WindowAccessibilityOrientation::Horizontal
                }
            },
        ),
        expanded: view.nodes[index as usize]
            .item_expanded
            .or_else(|| {
                crate::systems::controls::panels::foldout_owner(view, index)
                    .filter(|_| view.node(index).tag == "header")
                    .map(|owner| crate::systems::controls::panels::expanded(view, owner))
            })
            .or_else(|| {
                (role == UiSemanticRole::ComboBox).then(|| {
                    crate::systems::controls::select::popup(view, index)
                        .is_some_and(|popup| view.is_open_popup(popup))
                })
            })
            .or_else(|| {
                (role == UiSemanticRole::Splitter)
                    .then(|| crate::systems::controls::split::expanded(view, index))
            }),
        focused: instance.focused_node == Some(index),
        checked: two_state && view.is_checked(index),
        indeterminate: (two_state || role == UiSemanticRole::Progress)
            && view.is_indeterminate(index),
    }
}

/// What the runtime can actually carry out for this element.
///
/// A disabled control offers nothing, and focus is offered only where the
/// ordinary focus path already seats it, so no action here is a promise the
/// pointer and keyboard paths cannot keep.
fn actions_of(role: UiSemanticRole, state: UiSemanticState) -> UiSemanticActions {
    if state.disabled {
        return UiSemanticActions::default();
    }
    match role {
        UiSemanticRole::Button
        | UiSemanticRole::CheckBox
        | UiSemanticRole::Radio
        | UiSemanticRole::Option
        | UiSemanticRole::Tab
        | UiSemanticRole::Disclosure => UiSemanticActions {
            invoke: true,
            ..UiSemanticActions::default()
        },
        UiSemanticRole::ComboBox => UiSemanticActions {
            focus: true,
            invoke: true,
            ..UiSemanticActions::default()
        },
        UiSemanticRole::Splitter => UiSemanticActions {
            focus: true,
            set_value: true,
            invoke: true,
            ..UiSemanticActions::default()
        },
        UiSemanticRole::TreeItem => UiSemanticActions {
            focus: true,
            invoke: state.expanded.is_some(),
            ..UiSemanticActions::default()
        },
        UiSemanticRole::Slider => UiSemanticActions {
            focus: true,
            set_value: true,
            ..UiSemanticActions::default()
        },
        UiSemanticRole::TextInput => UiSemanticActions {
            focus: true,
            set_text: true,
            ..UiSemanticActions::default()
        },
        _ => UiSemanticActions::default(),
    }
}

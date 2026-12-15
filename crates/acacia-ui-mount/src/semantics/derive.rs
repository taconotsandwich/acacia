//! Deriving the semantic tree from one mounted document.
//!
//! Every fact is read from the mounted instance: the role from what the element
//! is, the name and description from what the author wrote and what the element
//! says, the value and state from the mounted control state the input path
//! already drives, and the bounds from the layout the player sees. Nothing is
//! stored twice, and nothing here writes.

use super::tree::parents as tree_parents;
use acacia_ui_api::UIElementId;
use acacia_ui_controls::ProgressDisplay;
use acacia_ui_style::{Display, Visibility};

use super::{
    DESCRIPTION_ATTRIBUTE, LABEL_ATTRIBUTE, ROLE_ATTRIBUTE, UISemanticActions, UISemanticNode, UISemanticRole,
    UISemanticState, UISemanticTree, UISemanticValue, VALUE_ATTRIBUTE,
};
use crate::mounted::{MountedDom, MountedUIInstance};
use crate::systems::controls::{
    ControlKind, control_kind, control_range, control_value, is_within_disabled_control, progress,
};
use crate::systems::inert::written_inert;

impl MountedUIInstance {
    /// What this mount means, derived from its nodes and the state on them.
    pub fn derive_semantics(&self) -> UISemanticTree {
        let mut nodes = Vec::new();
        let view = self.view();
        // HTML makes everything outside a modal dialog inert, and inert nodes
        // leave the accessibility tree: an open modal popup is the whole tree,
        // unless an ancestor hides it or makes it inert.
        let root = crate::systems::focus::modal_popup(view).unwrap_or_else(|| self.root());
        if !std::iter::successors(view.parent(root), |&node| view.parent(node))
            .any(|node| is_aria_hidden(view, node) || written_inert(view, node))
        {
            visit(self, root, None, &mut nodes);
        }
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
        UISemanticTree { root, focus, nodes }
    }
}

/// Walk one node and everything under it, appending what is perceivable.
///
/// `parent` is the position in `out` of the nearest included ancestor. An
/// element hidden by `visibility` contributes nothing itself but keeps that
/// ancestor for its children, so a descendant that resolves back to visible
/// reappears in the tree exactly where a reader would expect it.
fn visit(instance: &MountedUIInstance, index: u32, parent: Option<usize>, out: &mut Vec<UISemanticNode>) {
    let view = instance.view();
    if !view.node(index).is_element() {
        return;
    }
    let style = view.style(index);
    if style.display == Display::None
        || !crate::systems::controls::split::shown(view, index)
        || is_aria_hidden(view, index)
        || written_inert(view, index)
    {
        // Out of layout, paint, hit testing, explicitly aria-hidden, or inert.
        return;
    }
    let included = if style.visibility != Visibility::Visible {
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
fn node_for(instance: &MountedUIInstance, index: u32, parent: Option<UIElementId>) -> UISemanticNode {
    let view = instance.view();
    let role = role_of(instance, index);
    let state = state_of(instance, index, role);
    let item_depth = view.live_node(index).and_then(|live| live.state().item_depth);
    let level = if role == UISemanticRole::Heading {
        heading_level(view.node(index).tag.as_str()).or_else(|| item_depth.map(|depth| depth + 1))
    } else {
        item_depth.map(|depth| depth + 1)
    };
    UISemanticNode {
        table: super::table::info(instance, index),
        level,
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
        active_descendant: if role == UISemanticRole::ComboBox {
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
            if role == UISemanticRole::ColumnHeader && !state.disabled {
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
fn role_of(instance: &MountedUIInstance, index: u32) -> UISemanticRole {
    let view = instance.view();
    if let Some(named) = view
        .value(index, ROLE_ATTRIBUTE)
        .and_then(UISemanticRole::from_authored)
    {
        return named;
    }
    if index == instance.root() {
        return UISemanticRole::Document;
    }
    if view
        .live_node(index)
        .is_some_and(|live| live.state().item_depth.is_some())
    {
        return UISemanticRole::TreeItem;
    }
    if view.node(index).tag == "acacia-list-view" {
        return UISemanticRole::ListBox;
    }
    if view
        .live_node(index)
        .is_some_and(|live| live.state().item_key.is_some())
        && view
            .parent(index)
            .is_some_and(|parent| view.node(parent).tag == "acacia-list-view")
    {
        return UISemanticRole::Option;
    }
    if view.node(index).tag == "acacia-tree-view" {
        return UISemanticRole::Tree;
    }
    if let Some(role) = super::table::role(instance, index) {
        return role;
    }
    match control_kind(view, index) {
        Some(ControlKind::Button | ControlKind::Color | ControlKind::File) => return UISemanticRole::Button,
        Some(ControlKind::Toggle) => return UISemanticRole::CheckBox,
        Some(ControlKind::Radio) => return UISemanticRole::Radio,
        Some(ControlKind::Slider) => return UISemanticRole::Slider,
        Some(ControlKind::TextInput | ControlKind::DateTime) => return UISemanticRole::TextInput,
        Some(ControlKind::Select) => return UISemanticRole::ComboBox,
        Some(ControlKind::Option) => return UISemanticRole::Option,
        Some(ControlKind::Tab) => return UISemanticRole::Tab,
        Some(ControlKind::Disclosure) => return UISemanticRole::Disclosure,
        Some(ControlKind::SplitView) => return UISemanticRole::Splitter,
        None => {}
    }
    // A progress bar is not a control kind -- nothing presses one -- but it is
    // still what it is to a reader.
    if crate::systems::controls::select::popup_owner(view, index).is_some() {
        return UISemanticRole::ListBox;
    }
    if view.node(index).tag == "acacia-tabs" {
        return UISemanticRole::TabList;
    }
    if crate::systems::controls::panels::tabs_owner(view, index).is_some() {
        return UISemanticRole::TabPanel;
    }
    if progress::is_progress(view, index) {
        return UISemanticRole::Progress;
    }
    if view.node(index).tag == "img" {
        return UISemanticRole::Image;
    }
    if let Some(role) = html_semantic_role(view, index) {
        return role;
    }
    // Text an element carries itself is what a reader announces; a box that
    // only arranges other elements is announced as the group it is.
    let carries_text = view.children(index).iter().all(|child| !view.node(*child).is_element())
        && view
            .direct_text_content(index)
            .is_some_and(|text| !text.trim().is_empty());
    if carries_text {
        UISemanticRole::Label
    } else {
        UISemanticRole::Group
    }
}

fn html_semantic_role(view: MountedDom<'_>, index: u32) -> Option<UISemanticRole> {
    match view.node(index).tag.as_str() {
        "dialog" => Some(UISemanticRole::Dialog),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(UISemanticRole::Heading),
        "a" if view.value(index, "href").is_some() => Some(UISemanticRole::Link),
        "nav" => Some(UISemanticRole::Navigation),
        "main" => Some(UISemanticRole::Main),
        "header" => Some(UISemanticRole::Banner),
        "footer" => Some(UISemanticRole::ContentInfo),
        "aside" => Some(UISemanticRole::Complementary),
        "section" => Some(UISemanticRole::Region),
        _ => None,
    }
}

fn heading_level(tag: &str) -> Option<u32> {
    match tag {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn is_aria_hidden(view: MountedDom<'_>, index: u32) -> bool {
    aria_bool(view, index, "aria-hidden") == Some(true)
}

fn aria_bool(view: MountedDom<'_>, index: u32, name: &str) -> Option<bool> {
    let raw = view.value(index, name)?.trim();
    if raw.eq_ignore_ascii_case("true") {
        Some(true)
    } else if raw.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// What the element is called.
///
/// An authored `aria-label` always wins, followed by associated `<label>`
/// text for labelable controls. An image falls back to its `alt` text, a
/// table to its first `<caption>`'s text (HTML-AAM), and roles that support
/// naming from content gather subtree text (never exposing a
/// text input's or password's typed value as its name).
fn name_of(view: MountedDom<'_>, index: u32, role: UISemanticRole) -> Option<String> {
    if let Some(label) = authored(view, index, LABEL_ATTRIBUTE) {
        return Some(label);
    }
    let associated_labels = crate::systems::controls::label::labels_for_control(view, index);
    if !associated_labels.is_empty() {
        let combined = associated_labels
            .into_iter()
            .filter_map(|label| accessible_subtree_text(view, label, Some(index)))
            .collect::<Vec<_>>()
            .join(" ");
        let collapsed = collapse_whitespace(&combined);
        if !collapsed.is_empty() {
            return Some(collapsed);
        }
    }
    if crate::systems::controls::field_variant::is_password(view, index) {
        return None;
    }
    if role == UISemanticRole::Image {
        return authored(view, index, "alt");
    }
    if role == UISemanticRole::Table
        && let Some(&caption) = view
            .children(index)
            .iter()
            .find(|&&child| view.node(child).tag == "caption")
    {
        return accessible_subtree_text(view, caption, None);
    }
    if matches!(view.node(index).tag.as_str(), "optgroup" | "option")
        && let Some(label) = authored(view, index, "label")
    {
        return Some(label);
    }
    if role == UISemanticRole::TextInput {
        return None;
    }
    if let Some(label) = crate::systems::controls::input_button_label(view, index) {
        return Some(label.to_owned());
    }
    role.supports_name_from_content()
        .then(|| accessible_subtree_text(view, index, None))
        .flatten()
}

fn accessible_subtree_text(view: MountedDom<'_>, index: u32, excluding: Option<u32>) -> Option<String> {
    let mut out = String::new();
    let mut need_space = false;
    collect_accessible_text(view, index, false, excluding, &mut out, &mut need_space);
    let collapsed = collapse_whitespace(&out);
    (!collapsed.is_empty()).then_some(collapsed)
}

fn collect_accessible_text(
    view: MountedDom<'_>,
    node: u32,
    is_descendant: bool,
    excluding: Option<u32>,
    out: &mut String,
    need_space: &mut bool,
) {
    if Some(node) == excluding {
        return;
    }
    if view.node(node).is_text() {
        if let Some(text) = view.text(node)
            && !text.is_empty()
        {
            push_inline_text(out, text, need_space);
        }
        return;
    }
    let style = view.style(node);
    if style.display == Display::None
        || !crate::systems::controls::split::shown(view, node)
        || is_aria_hidden(view, node)
    {
        return;
    }
    let visible = style.visibility == Visibility::Visible;
    if visible {
        if is_descendant && let Some(label) = authored(view, node, LABEL_ATTRIBUTE) {
            push_atomic_text(out, &label, need_space);
            return;
        }
        if view.node(node).tag == "img" {
            if let Some(alt) = authored(view, node, "alt") {
                push_atomic_text(out, &alt, need_space);
            }
            return;
        }
        if !matches!(view.node(node).tag.as_str(), "input" | "textarea")
            && let Some(live) = view.live_node(node)
            && let Some(text) = live.state().text.as_deref()
        {
            if !text.is_empty() {
                push_inline_text(out, text, need_space);
            }
            return;
        }
    }
    for &child in view.children(node) {
        collect_accessible_text(view, child, true, excluding, out, need_space);
    }
}

fn push_inline_text(out: &mut String, text: &str, need_space: &mut bool) {
    if *need_space && !text.starts_with(char::is_whitespace) && !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    *need_space = false;
    out.push_str(text);
}

fn push_atomic_text(out: &mut String, text: &str, need_space: &mut bool) {
    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    out.push_str(text);
    *need_space = true;
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The value the element holds.
fn value_of(instance: &MountedUIInstance, index: u32, role: UISemanticRole) -> UISemanticValue {
    let view = instance.view();
    if crate::systems::controls::field_variant::is_numeric(view, index) {
        return number(view, index);
    }
    if crate::systems::controls::field_variant::is_password(view, index) {
        return UISemanticValue::Text(acacia_ui_text::mask_text(
            &view.direct_text_content(index).unwrap_or_default(),
        ));
    }
    if let Some(authored) = authored(view, index, VALUE_ATTRIBUTE) {
        return UISemanticValue::Text(authored);
    }
    match role {
        UISemanticRole::CheckBox | UISemanticRole::Radio => UISemanticValue::Toggle(view.is_checked(index)),
        UISemanticRole::Slider => number(view, index),
        UISemanticRole::ComboBox => UISemanticValue::Text(crate::systems::controls::select::display(view, index)),
        UISemanticRole::Splitter => {
            let (min, max) = crate::systems::controls::split::range(instance, index);
            UISemanticValue::Number {
                value: control_value(view, index),
                min,
                max,
            }
        }
        UISemanticRole::TextInput => UISemanticValue::Text(view.direct_text_content(index).unwrap_or_default()),
        // Work that cannot say how far along it is holds no number to report.
        // The state says so; a number nobody believes would not.
        UISemanticRole::Progress => match progress::display(view, index) {
            Some(ProgressDisplay::Determinate(_)) => number(view, index),
            _ => UISemanticValue::None,
        },
        _ => UISemanticValue::None,
    }
}

/// The number an element holds, and the range it moves in.
fn number(view: MountedDom<'_>, index: u32) -> UISemanticValue {
    let (min, max) = control_range(view, index);
    UISemanticValue::Number {
        value: control_value(view, index),
        min,
        max,
    }
}

/// What is true of the element right now.
fn state_of(instance: &MountedUIInstance, index: u32, role: UISemanticRole) -> UISemanticState {
    let view = instance.view();
    let two_state = matches!(role, UISemanticRole::CheckBox | UISemanticRole::Radio);
    let aria_checked = view.value(index, "aria-checked").map(str::trim);
    let checked = match aria_checked {
        Some(value) if value.eq_ignore_ascii_case("true") => true,
        Some(value) if value.eq_ignore_ascii_case("false") || value.eq_ignore_ascii_case("mixed") => false,
        _ => two_state && view.is_checked(index),
    };
    let indeterminate = match aria_checked {
        Some(value) if value.eq_ignore_ascii_case("mixed") => true,
        Some(value) if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false") => false,
        _ => (two_state || role == UISemanticRole::Progress) && view.is_indeterminate(index),
    };
    UISemanticState {
        disabled: is_within_disabled_control(view, index)
            || view.is_disabled(index)
            || aria_bool(view, index, "aria-disabled") == Some(true),
        read_only: control_kind(view, index) == Some(ControlKind::TextInput)
            && crate::systems::controls::text_field_policy(instance, index).read_only,
        selected: aria_bool(view, index, "aria-selected").unwrap_or_else(|| view.is_selected(index)),
        orientation: matches!(role, UISemanticRole::Splitter | UISemanticRole::TabList).then(|| {
            if view.value(index, "aria-orientation") == Some("vertical") {
                acacia_window::WindowAccessibilityOrientation::Vertical
            } else {
                acacia_window::WindowAccessibilityOrientation::Horizontal
            }
        }),
        expanded: aria_bool(view, index, "aria-expanded")
            .or_else(|| view.live_node(index).and_then(|live| live.state().item_expanded))
            .or_else(|| {
                crate::systems::controls::panels::details_owner(view, index)
                    .filter(|_| view.node(index).tag == "summary")
                    .map(|owner| crate::systems::controls::panels::expanded(view, owner))
            })
            .or_else(|| {
                (role == UISemanticRole::ComboBox).then(|| {
                    crate::systems::controls::select::popup(view, index).is_some_and(|popup| view.is_open_popup(popup))
                })
            })
            .or_else(|| {
                (role == UISemanticRole::Splitter).then(|| crate::systems::controls::split::expanded(view, index))
            }),
        focused: instance.focused_node == Some(index),
        checked,
        indeterminate,
    }
}

/// What the runtime can actually carry out for this element.
///
/// A disabled control offers nothing, and focus is offered only where the
/// ordinary focus path already seats it, so no action here is a promise the
/// pointer and keyboard paths cannot keep.
fn actions_of(role: UISemanticRole, state: UISemanticState) -> UISemanticActions {
    if state.disabled {
        return UISemanticActions::default();
    }
    match role {
        UISemanticRole::Button
        | UISemanticRole::CheckBox
        | UISemanticRole::Radio
        | UISemanticRole::Option
        | UISemanticRole::Tab
        | UISemanticRole::Disclosure => UISemanticActions {
            invoke: true,
            ..UISemanticActions::default()
        },
        UISemanticRole::ComboBox => UISemanticActions {
            focus: true,
            invoke: true,
            ..UISemanticActions::default()
        },
        UISemanticRole::Splitter => UISemanticActions {
            focus: true,
            set_value: true,
            invoke: true,
            ..UISemanticActions::default()
        },
        UISemanticRole::TreeItem => UISemanticActions {
            focus: true,
            invoke: state.expanded.is_some(),
            ..UISemanticActions::default()
        },
        UISemanticRole::Slider => UISemanticActions {
            focus: true,
            set_value: true,
            ..UISemanticActions::default()
        },
        UISemanticRole::TextInput => UISemanticActions {
            focus: true,
            set_text: true,
            ..UISemanticActions::default()
        },
        _ => UISemanticActions::default(),
    }
}

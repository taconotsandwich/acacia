//! The platform side of the window accessibility exchange.
//!
//! AccessKit speaks to the screen reader of whatever desktop this build runs
//! on, and this is the only place its vocabulary appears. Nothing here decides
//! what anything means: it carries what a window states into what AccessKit
//! sends, and what a platform client asks back into what a window understands.

use acacia_window::{
    WindowAccessibilityNode, WindowAccessibilityNodeId, WindowAccessibilityRequest, WindowAccessibilityRole,
    WindowAccessibilityTextDirection, WindowAccessibilityTextPosition, WindowAccessibilityTextSelection,
    WindowAccessibilityUpdate, WindowAccessibilityValue,
};
use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Rect, Role, TextDirection, TextPosition, TextSelection, Toggled,
    TreeId, TreeInfo, TreeUpdate,
};

/// The tree change one published update makes, or `None` for a window that has
/// stated nothing: a platform tree must have a root.
///
/// What a window removed is not carried. AccessKit drops a node the moment
/// nothing lists it as a child, and a parent that lost one is itself a node
/// that changed, so the removal is already in what is sent.
pub(crate) fn tree_update(update: &WindowAccessibilityUpdate) -> Option<TreeUpdate> {
    let root = NodeId(update.root?.0);
    Some(TreeUpdate {
        nodes: update
            .changed
            .iter()
            .map(|node| (NodeId(node.id.0), platform_node(node)))
            .collect(),
        tree: Some(TreeInfo::new(root)),
        tree_id: TreeId::ROOT,
        // AccessKit always names a focused node. A window whose focus is
        // nowhere in particular focuses its root.
        focus: update.focus.map_or(root, |focus| NodeId(focus.0)),
    })
}

/// What a platform client asked, in the window's own terms.
///
/// `None` for anything the engine did not offer: an action nobody advertised is
/// refused rather than approximated with the nearest one that exists.
pub(crate) fn window_request(
    request: &ActionRequest,
) -> Option<(WindowAccessibilityNodeId, WindowAccessibilityRequest)> {
    if request.target_tree != TreeId::ROOT {
        return None;
    }
    let asked = match (request.action, request.data.as_ref()) {
        (Action::Focus, _) => WindowAccessibilityRequest::Focus,
        (Action::Click, _) => WindowAccessibilityRequest::Invoke,
        (Action::SetValue, Some(ActionData::NumericValue(value))) => WindowAccessibilityRequest::SetValue(*value),
        (Action::SetValue, Some(ActionData::Value(text))) => WindowAccessibilityRequest::SetText(text.to_string()),
        (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
            WindowAccessibilityRequest::SetTextSelection(WindowAccessibilityTextSelection {
                anchor: WindowAccessibilityTextPosition {
                    node: WindowAccessibilityNodeId(selection.anchor.node.0),
                    character_index: selection.anchor.character_index,
                },
                focus: WindowAccessibilityTextPosition {
                    node: WindowAccessibilityNodeId(selection.focus.node.0),
                    character_index: selection.focus.character_index,
                },
            })
        }
        (Action::ReplaceSelectedText, Some(ActionData::Value(text))) => {
            WindowAccessibilityRequest::ReplaceSelectedText(text.to_string())
        }
        _ => return None,
    };
    Some((WindowAccessibilityNodeId(request.target_node.0), asked))
}

fn platform_node(node: &WindowAccessibilityNode) -> Node {
    let mut out = Node::new(platform_role(node.role));
    if let Some(name) = &node.name {
        // AccessKit reads a label's own text as its value, and everything
        // else's name as the label a client announces beside it.
        if node.role == WindowAccessibilityRole::Label {
            out.set_value(name.clone());
        } else {
            out.set_label(name.clone());
        }
    }
    if let Some(description) = &node.description {
        out.set_description(description.clone());
    }
    match &node.value {
        WindowAccessibilityValue::None => {}
        WindowAccessibilityValue::Text(text) => out.set_value(text.clone()),
        WindowAccessibilityValue::Toggle(on) => out.set_toggled(Toggled::from(*on)),
        WindowAccessibilityValue::Number { value, min, max } => {
            out.set_numeric_value(*value);
            out.set_min_numeric_value(*min);
            out.set_max_numeric_value(*max);
        }
    }
    // AccessKit reads a box by its corners, in the physical window pixels the
    // window contract already states its bounds in.
    out.set_bounds(Rect {
        x0: f64::from(node.bounds[0]),
        y0: f64::from(node.bounds[1]),
        x1: f64::from(node.bounds[0] + node.bounds[2]),
        y1: f64::from(node.bounds[1] + node.bounds[3]),
    });
    if !node.children.is_empty() {
        out.set_children(node.children.iter().map(|child| NodeId(child.0)).collect::<Vec<_>>());
    }
    if matches!(
        node.role,
        WindowAccessibilityRole::Tab
            | WindowAccessibilityRole::Option
            | WindowAccessibilityRole::TreeItem
            | WindowAccessibilityRole::Row
    ) {
        out.set_selected(node.selected);
    }
    if let Some(table) = node.table {
        if let Some(value) = table.row_index {
            out.set_row_index(value as usize);
        }
        if let Some(value) = table.column_index {
            out.set_column_index(value as usize);
        }
        if let Some(value) = table.row_count {
            out.set_row_count(value as usize);
        }
        if let Some(value) = table.column_count {
            out.set_column_count(value as usize);
        }
        if let Some(value) = table.row_span {
            out.set_row_span(value as usize);
        }
        if let Some(value) = table.column_span {
            out.set_column_span(value as usize);
        }
        if let Some(ascending) = table.sort_ascending {
            out.set_sort_direction(if ascending {
                accesskit::SortDirection::Ascending
            } else {
                accesskit::SortDirection::Descending
            });
        }
    }
    if let Some(level) = node.level {
        out.set_level(level as usize);
    }
    if let Some(active) = node.active_descendant {
        out.set_active_descendant(NodeId(active.0));
    }
    if let Some(expanded) = node.expanded {
        out.set_expanded(expanded);
    }
    if let Some(orientation) = node.orientation {
        out.set_orientation(match orientation {
            acacia_window::WindowAccessibilityOrientation::Horizontal => accesskit::Orientation::Horizontal,
            acacia_window::WindowAccessibilityOrientation::Vertical => accesskit::Orientation::Vertical,
        });
    }
    if let Some(run) = &node.text_run {
        out.set_text_direction(match run.direction {
            WindowAccessibilityTextDirection::LeftToRight => TextDirection::LeftToRight,
            WindowAccessibilityTextDirection::RightToLeft => TextDirection::RightToLeft,
        });
        out.set_character_lengths(run.character_lengths.clone());
        if run.character_positions.len() == run.character_lengths.len() {
            out.set_character_positions(run.character_positions.clone());
        }
        if run.character_widths.len() == run.character_lengths.len() {
            out.set_character_widths(run.character_widths.clone());
        }
    }
    if let Some(selection) = node.text_selection {
        out.set_text_selection(TextSelection {
            anchor: TextPosition {
                node: NodeId(selection.anchor.node.0),
                character_index: selection.anchor.character_index,
            },
            focus: TextPosition {
                node: NodeId(selection.focus.node.0),
                character_index: selection.focus.character_index,
            },
        });
    }
    if node.modal {
        out.set_modal();
    }
    if node.disabled {
        out.set_disabled();
    }
    if node.read_only {
        out.set_read_only();
    }
    if node.actions.focus {
        out.add_action(Action::Focus);
    }
    if node.actions.invoke {
        out.add_action(Action::Click);
    }
    // AccessKit names one action for setting a value, and the data the client
    // sends with it says whether that value is a number or text.
    if node.actions.set_value || node.actions.set_text {
        out.add_action(Action::SetValue);
    }
    if node.actions.set_text_selection {
        out.add_action(Action::SetTextSelection);
    }
    if node.actions.replace_selected_text {
        out.add_action(Action::ReplaceSelectedText);
    }
    out
}

fn platform_role(role: WindowAccessibilityRole) -> Role {
    match role {
        WindowAccessibilityRole::Window => Role::Window,
        WindowAccessibilityRole::Group => Role::Group,
        WindowAccessibilityRole::Dialog => Role::Dialog,
        WindowAccessibilityRole::Label => Role::Label,
        WindowAccessibilityRole::Image => Role::Image,
        WindowAccessibilityRole::Button => Role::Button,
        WindowAccessibilityRole::CheckBox => Role::CheckBox,
        WindowAccessibilityRole::Radio => Role::RadioButton,
        WindowAccessibilityRole::Slider => Role::Slider,
        WindowAccessibilityRole::TextInput => Role::TextInput,
        WindowAccessibilityRole::MultilineTextInput => Role::MultilineTextInput,
        WindowAccessibilityRole::TextRun => Role::TextRun,
        WindowAccessibilityRole::Progress => Role::ProgressIndicator,
        WindowAccessibilityRole::ComboBox => Role::ComboBox,
        WindowAccessibilityRole::ListBox => Role::ListBox,
        WindowAccessibilityRole::Option => Role::ListBoxOption,
        WindowAccessibilityRole::Tab => Role::Tab,
        WindowAccessibilityRole::TabList => Role::TabList,
        WindowAccessibilityRole::TabPanel => Role::TabPanel,
        WindowAccessibilityRole::Disclosure => Role::DisclosureTriangle,
        WindowAccessibilityRole::Splitter => Role::Splitter,
        WindowAccessibilityRole::Tree => Role::Tree,
        WindowAccessibilityRole::TreeItem => Role::TreeItem,
        WindowAccessibilityRole::Table => Role::Table,
        WindowAccessibilityRole::Row => Role::Row,
        WindowAccessibilityRole::Cell => Role::Cell,
        WindowAccessibilityRole::ColumnHeader => Role::ColumnHeader,
        WindowAccessibilityRole::RowHeader => Role::RowHeader,
        WindowAccessibilityRole::Heading => Role::Heading,
        WindowAccessibilityRole::Link => Role::Link,
        WindowAccessibilityRole::Navigation => Role::Navigation,
        WindowAccessibilityRole::Main => Role::Main,
        WindowAccessibilityRole::Banner => Role::Banner,
        WindowAccessibilityRole::ContentInfo => Role::ContentInfo,
        WindowAccessibilityRole::Complementary => Role::Complementary,
        WindowAccessibilityRole::Region => Role::Region,
    }
}

#[cfg(test)]
#[path = "tests/accessibility/mod.rs"]
mod tests;

//! Telling the platform what each window means.
//!
//! One window is one tree. Its canvases hang under a window root, carrying the
//! semantic tree acacia-ui already derived for each of them: nothing is derived
//! a second time here and no fact is decided here. What this pass does own is
//! placement -- a canvas states its boxes in its own layout space, and the
//! platform measures in physical window pixels -- so every node is mapped
//! through the same placement the pointer path maps a click back through.
//!
//! A canvas that is not a rectangle on a window, a world-space one, is not
//! published: there is no window box to announce it in.

use std::collections::BTreeMap;

use acacia_ecs::World;
use acacia_ui_api::UiElementId;
use acacia_window::{
    WindowAccessibility, WindowAccessibilityActions, WindowAccessibilityNode, WindowAccessibilityNodeId,
    WindowAccessibilityRole, WindowAccessibilityTree, WindowAccessibilityValue, WindowId,
};

use crate::mounted::{MountedUiInstance, UiDocumentStore};
use crate::semantics::{UiSemanticActions, UiSemanticNode, UiSemanticRole, UiSemanticValue};

use super::{UiFrameContext, canvas_layout_size, canvas_window_placement, ui_frame_context};

/// The window's own node, the one every canvas on it hangs under. Slot zero is
/// never handed to an element, so no canvas can claim this identity.
const WINDOW_ROOT: WindowAccessibilityNodeId = WindowAccessibilityNodeId(0);

/// State what every window means now.
///
/// It runs after the semantic pass, so the trees it reads are the ones the
/// frame settled on, and it states every window every frame: the exchange keeps
/// what it last said and hands the backend only the difference.
pub fn ui_accessibility_publish_system(world: &mut World) {
    let frame_context = ui_frame_context(world);
    let resources = world.resources();
    let Some(mut accessibility) = resources.borrow_mut::<WindowAccessibility>() else {
        return;
    };
    let Some(store) = resources.borrow::<UiDocumentStore>() else {
        return;
    };

    let mut windows: BTreeMap<WindowId, WindowAccessibilityTree> = frame_context
        .window_sizes
        .keys()
        .map(|&window| (window, window_tree(window, &frame_context)))
        .collect();
    for (_, state) in store.iter() {
        if let Some(tree) = windows.get_mut(&state.target_window) {
            append_canvas(tree, state, &frame_context);
        }
    }
    for (window, tree) in windows {
        accessibility.publish(window, tree);
    }
}

/// A window with nothing on it yet: the root a reader lands on.
fn window_tree(window: WindowId, frame_context: &UiFrameContext) -> WindowAccessibilityTree {
    let (width, height) = frame_context.window_sizes.get(&window).copied().unwrap_or((0.0, 0.0));
    let scale = frame_context.window_scale(window);
    WindowAccessibilityTree {
        root: Some(WINDOW_ROOT),
        focus: None,
        nodes: vec![WindowAccessibilityNode {
            table: None,
            level: None,
            id: WINDOW_ROOT,
            role: WindowAccessibilityRole::Window,
            name: None,
            description: None,
            value: WindowAccessibilityValue::None,
            bounds: [0.0, 0.0, width * scale, height * scale],
            children: Vec::new(),
            active_descendant: None,
            disabled: false,
            read_only: false,
            selected: false,
            expanded: None,
            orientation: None,
            actions: WindowAccessibilityActions::default(),
        }],
    }
}

/// Hang one canvas's semantics under the window root, placed on the window.
fn append_canvas(out: &mut WindowAccessibilityTree, state: &MountedUiInstance, frame_context: &UiFrameContext) {
    let semantics = state.semantics();
    let Some(root) = semantics.root else {
        return;
    };
    let Some((rect, (viewport_width, viewport_height))) = canvas_window_placement(
        state,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        &frame_context.camera_viewports,
    ) else {
        return;
    };
    let (layout_width, layout_height) = canvas_layout_size(state, viewport_width, viewport_height);
    if layout_width <= 0.0 || layout_height <= 0.0 {
        return;
    }
    // Canvas layout pixels to logical window pixels to the physical ones the
    // platform measures in, in one step per axis.
    let scale = frame_context.window_scale(state.target_window);
    let horizontal = rect[2] / layout_width * scale;
    let vertical = rect[3] / layout_height * scale;
    let origin = [rect[0] * scale, rect[1] * scale];

    for node in semantics.iter() {
        let bounds = [
            origin[0] + node.bounds[0] * horizontal,
            origin[1] + node.bounds[1] * vertical,
            node.bounds[2] * horizontal,
            node.bounds[3] * vertical,
        ];
        out.nodes.push(published_node(node, bounds));
    }
    out.nodes[0].children.push(node_id(root));
    // Only one canvas holds the window's keyboard focus. The first that says it
    // has it is the one the platform is told about, so the answer does not
    // depend on how many canvases went looking.
    if out.focus.is_none() {
        out.focus = semantics.focus.map(node_id);
    }
}

fn published_node(node: &UiSemanticNode, bounds: [f32; 4]) -> WindowAccessibilityNode {
    WindowAccessibilityNode {
        table: node.table,
        level: node.level,
        id: node_id(node.id),
        role: published_role(node.role),
        name: node.name.clone(),
        description: node.description.clone(),
        value: published_value(&node.value),
        bounds,
        children: node.children.iter().copied().map(node_id).collect(),
        active_descendant: node.active_descendant.map(node_id),
        disabled: node.state.disabled,
        read_only: node.state.read_only,
        selected: node.state.selected,
        expanded: node.state.expanded,
        orientation: node.state.orientation,
        actions: published_actions(node.actions),
    }
}

/// The platform names a node by the slot of the identity every other surface
/// addresses it with. One mount owns a contiguous slot range, so a slot is
/// unique across every canvas sharing a window.
fn node_id(id: UiElementId) -> WindowAccessibilityNodeId {
    WindowAccessibilityNodeId(id.slot)
}

fn published_role(role: UiSemanticRole) -> WindowAccessibilityRole {
    match role {
        // A document is one canvas inside a window, not a window of its own.
        UiSemanticRole::Document | UiSemanticRole::Group => WindowAccessibilityRole::Group,
        UiSemanticRole::Label => WindowAccessibilityRole::Label,
        UiSemanticRole::Image => WindowAccessibilityRole::Image,
        UiSemanticRole::Button => WindowAccessibilityRole::Button,
        UiSemanticRole::CheckBox => WindowAccessibilityRole::CheckBox,
        UiSemanticRole::Radio => WindowAccessibilityRole::Radio,
        UiSemanticRole::Slider => WindowAccessibilityRole::Slider,
        UiSemanticRole::TextInput => WindowAccessibilityRole::TextInput,
        UiSemanticRole::Progress => WindowAccessibilityRole::Progress,
        UiSemanticRole::ComboBox => WindowAccessibilityRole::ComboBox,
        UiSemanticRole::ListBox => WindowAccessibilityRole::ListBox,
        UiSemanticRole::Option => WindowAccessibilityRole::Option,
        UiSemanticRole::Tab => WindowAccessibilityRole::Tab,
        UiSemanticRole::TabList => WindowAccessibilityRole::TabList,
        UiSemanticRole::TabPanel => WindowAccessibilityRole::TabPanel,
        UiSemanticRole::Disclosure => WindowAccessibilityRole::Disclosure,
        UiSemanticRole::Splitter => WindowAccessibilityRole::Splitter,
        UiSemanticRole::Tree => WindowAccessibilityRole::Tree,
        UiSemanticRole::TreeItem => WindowAccessibilityRole::TreeItem,
        UiSemanticRole::Table => WindowAccessibilityRole::Table,
        UiSemanticRole::Row => WindowAccessibilityRole::Row,
        UiSemanticRole::Cell => WindowAccessibilityRole::Cell,
        UiSemanticRole::ColumnHeader => WindowAccessibilityRole::ColumnHeader,
        UiSemanticRole::Heading => WindowAccessibilityRole::Heading,
        UiSemanticRole::Link => WindowAccessibilityRole::Link,
        UiSemanticRole::Navigation => WindowAccessibilityRole::Navigation,
        UiSemanticRole::Main => WindowAccessibilityRole::Main,
        UiSemanticRole::Banner => WindowAccessibilityRole::Banner,
        UiSemanticRole::ContentInfo => WindowAccessibilityRole::ContentInfo,
        UiSemanticRole::Complementary => WindowAccessibilityRole::Complementary,
        UiSemanticRole::Region => WindowAccessibilityRole::Region,
    }
}

fn published_value(value: &UiSemanticValue) -> WindowAccessibilityValue {
    match value {
        UiSemanticValue::None => WindowAccessibilityValue::None,
        UiSemanticValue::Text(text) => WindowAccessibilityValue::Text(text.clone()),
        UiSemanticValue::Toggle(on) => WindowAccessibilityValue::Toggle(*on),
        UiSemanticValue::Number { value, min, max } => WindowAccessibilityValue::Number {
            value: f64::from(*value),
            min: f64::from(*min),
            max: f64::from(*max),
        },
    }
}

fn published_actions(actions: UiSemanticActions) -> WindowAccessibilityActions {
    WindowAccessibilityActions {
        focus: actions.focus,
        invoke: actions.invoke,
        set_value: actions.set_value,
        set_text: actions.set_text,
    }
}

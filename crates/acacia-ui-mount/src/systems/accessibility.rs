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

use std::collections::{BTreeMap, HashMap};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UiElementId;
use acacia_window::{
    WindowAccessibility, WindowAccessibilityActions, WindowAccessibilityNode, WindowAccessibilityNodeId,
    WindowAccessibilityRole, WindowAccessibilityTree, WindowAccessibilityValue, WindowId,
};

use crate::mounted::{MountedUiInstance, UiDocumentStore};
use crate::semantics::{UiSemanticActions, UiSemanticNode, UiSemanticRole, UiSemanticValue};

use super::{UiFrameContext, canvas_layout_size, canvas_window_placement, ui_frame_context};

/// The window's own node, the one every canvas on it hangs under. Issued
/// element ids start at one, so no published element can claim this identity.
const WINDOW_ROOT: WindowAccessibilityNodeId = WindowAccessibilityNodeId(0);

/// Bidirectional table mapping each published [`UiElementId`] (slot plus its
/// own generation) to an opaque [`WindowAccessibilityNodeId`].
///
/// Ids are issued once on first publish, kept stable while that handle's
/// generation lives, and retired when that generation retires so a stale
/// platform id can never reach a newer occupant of the same slot.
#[derive(Debug)]
pub(crate) struct AccessibilityNodeIds {
    next_id: u64,
    to_platform: HashMap<(u64, u32), WindowAccessibilityNodeId>,
    to_element: HashMap<WindowAccessibilityNodeId, (Entity, UiElementId)>,
}

impl AccessibilityNodeIds {
    pub(crate) fn new() -> Self {
        Self {
            next_id: 1,
            to_platform: HashMap::new(),
            to_element: HashMap::new(),
        }
    }

    fn key(element: UiElementId) -> (u64, u32) {
        (element.slot, element.generation)
    }

    fn id_for(&mut self, entity: Entity, element: UiElementId) -> WindowAccessibilityNodeId {
        let key = Self::key(element);
        if let Some(&id) = self.to_platform.get(&key) {
            return id;
        }
        let id = WindowAccessibilityNodeId(self.next_id);
        self.next_id = self.next_id.checked_add(1).expect("accessibility node ids exhausted");
        self.to_platform.insert(key, id);
        self.to_element.insert(id, (entity, element));
        id
    }

    fn platform_id(&self, element: UiElementId) -> Option<WindowAccessibilityNodeId> {
        self.to_platform.get(&Self::key(element)).copied()
    }

    fn resolve(&self, id: WindowAccessibilityNodeId) -> Option<(Entity, UiElementId)> {
        self.to_element.get(&id).copied()
    }

    pub(crate) fn retire_stale(&mut self, canvases: &BTreeMap<Entity, MountedUiInstance>) {
        self.to_element.retain(|_, (entity, element)| {
            let alive = canvases
                .get(entity)
                .is_some_and(|state| state.resolve(*element).is_ok());
            if !alive {
                self.to_platform.remove(&Self::key(*element));
            }
            alive
        });
    }

    pub(crate) fn retire_stale_for(&mut self, entity: Entity, state: &MountedUiInstance) {
        self.to_element.retain(|_, (owner, element)| {
            if *owner != entity {
                return true;
            }
            let alive = state.resolve(*element).is_ok();
            if !alive {
                self.to_platform.remove(&Self::key(*element));
            }
            alive
        });
    }

    pub(crate) fn retire_canvas(&mut self, entity: Entity) {
        self.to_element.retain(|_, (owner, element)| {
            let keep = *owner != entity;
            if !keep {
                self.to_platform.remove(&Self::key(*element));
            }
            keep
        });
    }
}

/// The opaque platform accessibility node id issued for `element`, if it has
/// been published and its generation has not retired.
pub fn accessibility_node_id(store: &UiDocumentStore, element: UiElementId) -> Option<WindowAccessibilityNodeId> {
    store.accessibility_ids.platform_id(element)
}

/// Resolve an opaque platform accessibility node id back to the owning canvas
/// and full element handle (slot plus generation), or `None` if unknown or
/// retired.
pub fn resolve_accessibility_node(
    store: &UiDocumentStore,
    id: WindowAccessibilityNodeId,
) -> Option<(Entity, UiElementId)> {
    store.accessibility_ids.resolve(id)
}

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
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    let (canvases, ids) = store.accessibility_parts_mut();
    ids.retire_stale(canvases);

    let mut windows: BTreeMap<WindowId, WindowAccessibilityTree> = frame_context
        .window_sizes
        .keys()
        .map(|&window| (window, window_tree(window, &frame_context)))
        .collect();
    for (&entity, state) in canvases.iter() {
        if let Some(tree) = windows.get_mut(&state.target_window) {
            append_canvas(tree, entity, state, &frame_context, ids);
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
fn append_canvas(
    out: &mut WindowAccessibilityTree,
    entity: Entity,
    state: &MountedUiInstance,
    frame_context: &UiFrameContext,
    ids: &mut AccessibilityNodeIds,
) {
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
        out.nodes.push(published_node(entity, node, bounds, ids));
    }
    out.nodes[0].children.push(ids.id_for(entity, root));
    // Only one canvas holds the window's keyboard focus. The first that says it
    // has it is the one the platform is told about, so the answer does not
    // depend on how many canvases went looking.
    if out.focus.is_none() {
        out.focus = semantics.focus.map(|focus| ids.id_for(entity, focus));
    }
}

fn published_node(
    entity: Entity,
    node: &UiSemanticNode,
    bounds: [f32; 4],
    ids: &mut AccessibilityNodeIds,
) -> WindowAccessibilityNode {
    WindowAccessibilityNode {
        table: node.table,
        level: node.level,
        id: ids.id_for(entity, node.id),
        role: published_role(node.role),
        name: node.name.clone(),
        description: node.description.clone(),
        value: published_value(&node.value),
        bounds,
        children: node
            .children
            .iter()
            .copied()
            .map(|child| ids.id_for(entity, child))
            .collect(),
        active_descendant: node.active_descendant.map(|active| ids.id_for(entity, active)),
        disabled: node.state.disabled,
        read_only: node.state.read_only,
        selected: node.state.selected,
        expanded: node.state.expanded,
        orientation: node.state.orientation,
        actions: published_actions(node.actions),
    }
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

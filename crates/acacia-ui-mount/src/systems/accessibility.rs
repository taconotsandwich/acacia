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

mod text;

use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UiElementId;
use acacia_ui_text::TextAffinity;
use acacia_window::{
    WindowAccessibility, WindowAccessibilityActions, WindowAccessibilityNode, WindowAccessibilityNodeId,
    WindowAccessibilityRole, WindowAccessibilityTextPosition, WindowAccessibilityTree, WindowAccessibilityValue,
    WindowId,
};

use crate::mounted::{MountedUiInstance, UiDocumentStore};
use crate::semantics::{UiSemanticActions, UiSemanticNode, UiSemanticRole, UiSemanticValue};

use super::controls;
use super::{UiFrameContext, canvas_layout_size, canvas_window_placement, ui_frame_context};

/// The window's own node, the one every canvas on it hangs under. Issued
/// element ids start at one, so no published element can claim this identity.
const WINDOW_ROOT: WindowAccessibilityNodeId = WindowAccessibilityNodeId(0);

/// Mapping metadata kept for each published `TextRun` child node so an
/// incoming `SetTextSelection` request can translate `(node, character_index)`
/// back to a UTF-8 byte offset and affinity on the owning text field.
#[derive(Debug, Clone)]
pub(super) struct PublishedTextRun {
    pub(super) owner: UiElementId,
    pub(super) byte_start: usize,
    pub(super) character_lengths: Vec<u8>,
    pub(super) ends_with_newline: bool,
    pub(super) continued_on_next_line: bool,
}

/// Bidirectional table mapping each published [`UiElementId`] (slot plus its
/// own generation) and its derived text runs to opaque
/// [`WindowAccessibilityNodeId`]s.
///
/// Ids are issued once on first publish, kept stable while that handle's
/// generation lives, and retired when that generation retires so a stale
/// platform id can never reach a newer occupant of the same slot.
#[derive(Debug)]
pub(crate) struct AccessibilityNodeIds {
    next_id: u64,
    to_platform: HashMap<(u64, u32), WindowAccessibilityNodeId>,
    to_element: HashMap<WindowAccessibilityNodeId, (Entity, UiElementId)>,
    run_to_platform: HashMap<((u64, u32), usize), WindowAccessibilityNodeId>,
    published_runs: HashMap<WindowAccessibilityNodeId, PublishedTextRun>,
}

impl AccessibilityNodeIds {
    pub(crate) fn new() -> Self {
        Self {
            next_id: 1,
            to_platform: HashMap::new(),
            to_element: HashMap::new(),
            run_to_platform: HashMap::new(),
            published_runs: HashMap::new(),
        }
    }

    fn key(element: UiElementId) -> (u64, u32) {
        (element.slot, element.generation)
    }

    fn allocate_id(&mut self) -> WindowAccessibilityNodeId {
        let id = WindowAccessibilityNodeId(self.next_id);
        self.next_id = self.next_id.checked_add(1).expect("accessibility node ids exhausted");
        id
    }

    fn id_for(&mut self, entity: Entity, element: UiElementId) -> WindowAccessibilityNodeId {
        let key = Self::key(element);
        if let Some(&id) = self.to_platform.get(&key) {
            return id;
        }
        let id = self.allocate_id();
        self.to_platform.insert(key, id);
        self.to_element.insert(id, (entity, element));
        id
    }

    pub(super) fn register_text_run(
        &mut self,
        owner: UiElementId,
        run_index: usize,
        run: PublishedTextRun,
    ) -> WindowAccessibilityNodeId {
        let key = (Self::key(owner), run_index);
        let id = match self.run_to_platform.get(&key).copied() {
            Some(existing) => existing,
            None => {
                let fresh = self.allocate_id();
                self.run_to_platform.insert(key, fresh);
                fresh
            }
        };
        self.published_runs.insert(id, run);
        id
    }

    pub(super) fn retire_excess_text_runs(&mut self, owner: UiElementId, kept_count: usize) {
        let owner_key = Self::key(owner);
        self.run_to_platform.retain(|&(key, index), id| {
            let keep = key != owner_key || index < kept_count;
            if !keep {
                self.published_runs.remove(id);
            }
            keep
        });
    }

    fn retire_runs_for(&mut self, owner_key: (u64, u32)) {
        self.run_to_platform.retain(|&(key, _), id| {
            let keep = key != owner_key;
            if !keep {
                self.published_runs.remove(id);
            }
            keep
        });
    }

    fn platform_id(&self, element: UiElementId) -> Option<WindowAccessibilityNodeId> {
        self.to_platform.get(&Self::key(element)).copied()
    }

    fn resolve(&self, id: WindowAccessibilityNodeId) -> Option<(Entity, UiElementId)> {
        self.to_element.get(&id).copied()
    }

    fn resolve_text_position(
        &self,
        owner: UiElementId,
        position: WindowAccessibilityTextPosition,
    ) -> Option<(usize, TextAffinity)> {
        let run = self.published_runs.get(&position.node)?;
        if run.owner != owner || position.character_index > run.character_lengths.len() {
            return None;
        }
        let offset = run.byte_start
            + run.character_lengths[..position.character_index]
                .iter()
                .map(|&len| usize::from(len))
                .sum::<usize>();
        let affinity = if position.character_index == run.character_lengths.len()
            && !run.ends_with_newline
            && run.continued_on_next_line
        {
            TextAffinity::Upstream
        } else {
            TextAffinity::Downstream
        };
        Some((offset, affinity))
    }

    pub(crate) fn retire_stale(&mut self, canvases: &BTreeMap<Entity, MountedUiInstance>) {
        let mut retired = Vec::new();
        self.to_element.retain(|_, (entity, element)| {
            let alive = canvases
                .get(entity)
                .is_some_and(|state| state.resolve(*element).is_ok());
            if !alive {
                let key = Self::key(*element);
                self.to_platform.remove(&key);
                retired.push(key);
            }
            alive
        });
        for key in retired {
            self.retire_runs_for(key);
        }
    }

    pub(crate) fn retire_stale_for(&mut self, entity: Entity, state: &MountedUiInstance) {
        let mut retired = Vec::new();
        self.to_element.retain(|_, (owner, element)| {
            if *owner != entity {
                return true;
            }
            let alive = state.resolve(*element).is_ok();
            if !alive {
                let key = Self::key(*element);
                self.to_platform.remove(&key);
                retired.push(key);
            }
            alive
        });
        for key in retired {
            self.retire_runs_for(key);
        }
    }

    pub(crate) fn retire_canvas(&mut self, entity: Entity) {
        let mut retired = Vec::new();
        self.to_element.retain(|_, (owner, element)| {
            let keep = *owner != entity;
            if !keep {
                let key = Self::key(*element);
                self.to_platform.remove(&key);
                retired.push(key);
            }
            keep
        });
        for key in retired {
            self.retire_runs_for(key);
        }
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

/// Resolve a platform text position (text run node id plus character index)
/// belonging to `owner` into a UTF-8 byte offset in the field's published text
/// and a line-wrap affinity.
pub fn resolve_accessibility_text_position(
    store: &UiDocumentStore,
    owner: UiElementId,
    position: WindowAccessibilityTextPosition,
) -> Option<(usize, TextAffinity)> {
    store.accessibility_ids.resolve_text_position(owner, position)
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
    let screens = resources.borrow::<crate::screen_flow::UiScreenStack>();
    let covered: HashSet<_> = store
        .iter()
        .map(|(&entity, _)| entity)
        .filter(|&entity| crate::systems::focus::settle::covered_with_screens(&store, screens.as_deref(), entity))
        .collect();
    let (canvases, ids) = store.accessibility_parts_mut();
    ids.retire_stale(canvases);

    let mut windows: BTreeMap<WindowId, WindowAccessibilityTree> = frame_context
        .window_sizes
        .keys()
        .map(|&window| (window, window_tree(window, &frame_context)))
        .collect();
    for (&entity, state) in canvases.iter() {
        if !covered.contains(&entity)
            && let Some(tree) = windows.get_mut(&state.target_window)
        {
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
            modal: false,
            disabled: false,
            read_only: false,
            selected: false,
            expanded: None,
            orientation: None,
            text_run: None,
            text_selection: None,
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

    let modal = super::focus::modal_popup(state.view());
    for node in semantics.iter() {
        let bounds = [
            origin[0] + node.bounds[0] * horizontal,
            origin[1] + node.bounds[1] * vertical,
            node.bounds[2] * horizontal,
            node.bounds[3] * vertical,
        ];
        let mut published = published_node(entity, node, bounds, ids);
        published.modal = published.role == WindowAccessibilityRole::Dialog && modal == Some(node.node);
        if controls::is_text_input(state.view(), node.node) {
            let field = text::build_field_text_runs(
                state,
                node.id,
                node.node,
                node.bounds,
                origin,
                horizontal,
                vertical,
                ids,
            );
            if field.multiline {
                published.role = WindowAccessibilityRole::MultilineTextInput;
            }
            if !node.state.disabled {
                published.actions.set_text_selection = true;
                published.actions.replace_selected_text = !node.state.read_only;
            }
            published.text_selection = Some(field.selection);
            for run in &field.run_nodes {
                published.children.push(run.id);
            }
            out.nodes.push(published);
            out.nodes.extend(field.run_nodes);
        } else {
            out.nodes.push(published);
        }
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
        modal: false,
        disabled: node.state.disabled,
        read_only: node.state.read_only,
        selected: node.state.selected,
        expanded: node.state.expanded,
        orientation: node.state.orientation,
        text_run: None,
        text_selection: None,
        actions: published_actions(node.actions),
    }
}

fn published_role(role: UiSemanticRole) -> WindowAccessibilityRole {
    match role {
        // A document is one canvas inside a window, not a window of its own.
        UiSemanticRole::Document | UiSemanticRole::Group => WindowAccessibilityRole::Group,
        UiSemanticRole::Dialog => WindowAccessibilityRole::Dialog,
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
        UiSemanticRole::RowHeader => WindowAccessibilityRole::RowHeader,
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
        set_text_selection: false,
        replace_selected_text: false,
    }
}

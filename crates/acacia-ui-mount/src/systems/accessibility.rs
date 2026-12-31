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
use acacia_text::TextAffinity;
use acacia_window::{
    WindowAccessibility, WindowAccessibilityActions, WindowAccessibilityNode, WindowAccessibilityNodeId,
    WindowAccessibilityRole, WindowAccessibilityTextPosition, WindowAccessibilityTree, WindowAccessibilityValue,
    WindowId,
};

use acacia_ui_layout::DirtyFlags;

use crate::ecs_dom::UIWorldViews;
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::presentation::{UIPlacementMark, presentation_placement_mark};
use crate::semantics::{UISemanticActions, UISemanticNode, UISemanticRole, UISemanticValue};

use super::controls;
use super::{UIFrameContext, canvas_layout_size, canvas_window_placement, ui_frame_context};

/// The window's own node, the one every canvas on it hangs under. Issued
/// element ids start at one, so no published element can claim this identity.
const WINDOW_ROOT: WindowAccessibilityNodeId = WindowAccessibilityNodeId(0);

/// Mapping metadata kept for each published `TextRun` child node so an
/// incoming `SetTextSelection` request can translate `(node, character_index)`
/// back to a UTF-8 byte offset and affinity on the owning text field.
#[derive(Debug, Clone)]
pub(super) struct PublishedTextRun {
    pub(super) owner: Entity,
    pub(super) byte_start: usize,
    pub(super) character_lengths: Vec<u8>,
    pub(super) ends_with_newline: bool,
    pub(super) continued_on_next_line: bool,
}

/// What every window was last stated from that no mark on an element says:
/// the windows there are, and each canvas as it stood.
#[derive(Debug, PartialEq)]
struct StatedFrom {
    /// Each window, its size and its scale.
    windows: Vec<(WindowId, (f32, f32), f32)>,
    canvases: Vec<CanvasStatedFrom>,
}

#[derive(Debug, PartialEq)]
struct CanvasStatedFrom {
    canvas: Entity,
    /// The window it is stated on.
    window: WindowId,
    /// A canvas a modal one covers is left out of its window's tree.
    covered: bool,
    /// Moves when an element of the canvas was marked before its semantic
    /// tree was derived, a box of it came out different, the canvas sits
    /// elsewhere on its window or it mounts another document.
    mark: UIPlacementMark,
}

impl StatedFrom {
    fn read(world: &World, store: &UIDocumentStore, frame_context: &UIFrameContext, covered: &HashSet<Entity>) -> Self {
        let mut windows: Vec<_> = frame_context
            .window_sizes
            .iter()
            .map(|(&window, &size)| (window, size, frame_context.window_scale(window)))
            .collect();
        windows.sort_by_key(|&(window, ..)| window);
        Self {
            windows,
            canvases: store
                .iter()
                .map(|(&canvas, state)| CanvasStatedFrom {
                    canvas,
                    window: state.target_window,
                    covered: covered.contains(&canvas),
                    mark: presentation_placement_mark(world, state),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread stated what every window means.
    pub(crate) static STATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Bidirectional table mapping each published element [`Entity`] and its
/// derived text runs to opaque [`WindowAccessibilityNodeId`]s, and what the
/// windows were last stated from.
///
/// Ids are issued once on first publish, kept stable while that entity's
/// generation lives, and retired when that generation retires so a stale
/// platform id can never reach a newer occupant of the same slot.
#[derive(Debug)]
pub(crate) struct AccessibilityNodeIds {
    /// `None` until the windows were stated from canvases at rest.
    stated_from: Option<StatedFrom>,
    next_id: u64,
    to_platform: HashMap<Entity, WindowAccessibilityNodeId>,
    to_element: HashMap<WindowAccessibilityNodeId, (Entity, Entity)>,
    run_to_platform: HashMap<(Entity, usize), WindowAccessibilityNodeId>,
    published_runs: HashMap<WindowAccessibilityNodeId, PublishedTextRun>,
}

impl AccessibilityNodeIds {
    pub(crate) fn new() -> Self {
        Self {
            stated_from: None,
            next_id: 1,
            to_platform: HashMap::new(),
            to_element: HashMap::new(),
            run_to_platform: HashMap::new(),
            published_runs: HashMap::new(),
        }
    }

    fn allocate_id(&mut self) -> WindowAccessibilityNodeId {
        let id = WindowAccessibilityNodeId(self.next_id);
        self.next_id = self.next_id.checked_add(1).expect("accessibility node ids exhausted");
        id
    }

    fn id_for(&mut self, entity: Entity, element: Entity) -> WindowAccessibilityNodeId {
        if let Some(&id) = self.to_platform.get(&element) {
            return id;
        }
        let id = self.allocate_id();
        self.to_platform.insert(element, id);
        self.to_element.insert(id, (entity, element));
        id
    }

    pub(super) fn register_text_run(
        &mut self,
        owner: Entity,
        run_index: usize,
        run: PublishedTextRun,
    ) -> WindowAccessibilityNodeId {
        let key = (owner, run_index);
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

    pub(super) fn retire_excess_text_runs(&mut self, owner: Entity, kept_count: usize) {
        self.run_to_platform.retain(|&(key, index), id| {
            let keep = key != owner || index < kept_count;
            if !keep {
                self.published_runs.remove(id);
            }
            keep
        });
    }

    fn retire_runs_for(&mut self, owner: Entity) {
        self.run_to_platform.retain(|&(key, _), id| {
            let keep = key != owner;
            if !keep {
                self.published_runs.remove(id);
            }
            keep
        });
    }

    fn platform_id(&self, element: Entity) -> Option<WindowAccessibilityNodeId> {
        self.to_platform.get(&element).copied()
    }

    fn resolve(&self, id: WindowAccessibilityNodeId) -> Option<(Entity, Entity)> {
        self.to_element.get(&id).copied()
    }

    fn resolve_text_position(
        &self,
        owner: Entity,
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

    pub(crate) fn retire_stale(&mut self, world: &World, canvases: &BTreeMap<Entity, Box<MountedUIInstance>>) {
        let mut retired = Vec::new();
        self.to_element.retain(|_, (entity, element)| {
            let alive = canvases
                .get(entity)
                .is_some_and(|state| state.resolve(world, *element).is_ok());
            if !alive {
                self.to_platform.remove(element);
                retired.push(*element);
            }
            alive
        });
        for owner in retired {
            self.retire_runs_for(owner);
        }
    }

    pub(crate) fn retire_canvas(&mut self, entity: Entity) {
        self.stated_from = None;
        let mut retired = Vec::new();
        self.to_element.retain(|_, (owner, element)| {
            let keep = *owner != entity;
            if !keep {
                self.to_platform.remove(element);
                retired.push(*element);
            }
            keep
        });
        for owner in retired {
            self.retire_runs_for(owner);
        }
    }
}

/// The opaque platform accessibility node id issued for `element`, if it has
/// been published and its generation has not retired.
pub fn accessibility_node_id(store: &UIDocumentStore, element: Entity) -> Option<WindowAccessibilityNodeId> {
    store.accessibility_ids.platform_id(element)
}

/// Resolve an opaque platform accessibility node id back to the owning canvas
/// and element entity, or `None` if unknown or retired.
pub fn resolve_accessibility_node(store: &UIDocumentStore, id: WindowAccessibilityNodeId) -> Option<(Entity, Entity)> {
    store.accessibility_ids.resolve(id)
}

/// Resolve a platform text position (text run node id plus character index)
/// belonging to `owner` into a UTF-8 byte offset in the field's published text
/// and a line-wrap affinity.
pub fn resolve_accessibility_text_position(
    store: &UIDocumentStore,
    owner: Entity,
    position: WindowAccessibilityTextPosition,
) -> Option<(usize, TextAffinity)> {
    store.accessibility_ids.resolve_text_position(owner, position)
}

/// State what every window means now.
///
/// It runs after the semantic pass, so the trees it reads are the ones the
/// frame settled on. The exchange keeps what it last said and hands the
/// backend only the difference, so a frame that would state the same again
/// states nothing: what a statement reads is the semantic tree, the boxes and
/// the tree of each canvas and where the canvas is on its window. Every
/// change to one marks an element, and the mark moves the canvas's revision
/// when its semantic tree is derived, so nothing is stated while no element
/// carries a mark, every canvas and window is what the last statement was
/// made from and the exchange still holds a statement of every window: one
/// put in its place, or one that forgot a window, holds none.
pub fn ui_accessibility_publish_system(world: &mut World) {
    let frame_context = ui_frame_context(world);
    let resources = world.resources();
    let Some(mut accessibility) = resources.borrow_mut::<WindowAccessibility>() else {
        return;
    };
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let covered: HashSet<_> = store
        .iter()
        .map(|(&entity, _)| entity)
        .filter(|&entity| crate::systems::focus::settle::covered(world, &store, entity))
        .collect();
    let stated_from = StatedFrom::read(world, &store, &frame_context, &covered);
    let at_rest = store
        .iter()
        .all(|(_, state)| !state.any_dirty(world, DirtyFlags::all()));
    let (canvases, ids) = store.accessibility_parts_mut();
    let held = stated_from
        .windows
        .iter()
        .all(|&(window, ..)| accessibility.holds(window));
    if at_rest && held && ids.stated_from.as_ref() == Some(&stated_from) {
        return;
    }
    #[cfg(test)]
    STATED.with(|stated| stated.set(stated.get() + 1));
    ids.stated_from = at_rest.then_some(stated_from);
    ids.retire_stale(world, canvases);

    let mut windows: BTreeMap<WindowId, WindowAccessibilityTree> = frame_context
        .window_sizes
        .keys()
        .map(|&window| (window, window_tree(window, &frame_context)))
        .collect();
    for (&entity, state) in canvases.iter() {
        if !covered.contains(&entity)
            && let Some(tree) = windows.get_mut(&state.target_window)
        {
            append_canvas(world, tree, entity, state, &frame_context, ids);
        }
    }
    for (window, tree) in windows {
        accessibility.publish(window, tree);
    }
}

/// A window with nothing on it yet: the root a reader lands on.
fn window_tree(window: WindowId, frame_context: &UIFrameContext) -> WindowAccessibilityTree {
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
    world: &World,
    out: &mut WindowAccessibilityTree,
    entity: Entity,
    state: &MountedUIInstance,
    frame_context: &UIFrameContext,
    ids: &mut AccessibilityNodeIds,
) {
    let semantics = state.semantics();
    let Some(root) = semantics.root else {
        return;
    };
    let Some((rect, (viewport_width, viewport_height))) = canvas_window_placement(state, frame_context) else {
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

    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let modal = super::focus::modal_popup(view);
    for node in semantics.iter() {
        let bounds = [
            origin[0] + node.bounds[0] * horizontal,
            origin[1] + node.bounds[1] * vertical,
            node.bounds[2] * horizontal,
            node.bounds[3] * vertical,
        ];
        let mut published = published_node(entity, node, bounds, ids);
        published.modal = published.role == WindowAccessibilityRole::Dialog && modal == Some(node.node);
        if controls::is_text_input(view, node.node) {
            let field = text::build_field_text_runs(
                view,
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
    node: &UISemanticNode,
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

fn published_role(role: UISemanticRole) -> WindowAccessibilityRole {
    match role {
        // A document is one canvas inside a window, not a window of its own.
        UISemanticRole::Document | UISemanticRole::Group => WindowAccessibilityRole::Group,
        UISemanticRole::Dialog => WindowAccessibilityRole::Dialog,
        UISemanticRole::Label => WindowAccessibilityRole::Label,
        UISemanticRole::Image => WindowAccessibilityRole::Image,
        UISemanticRole::Button => WindowAccessibilityRole::Button,
        UISemanticRole::CheckBox => WindowAccessibilityRole::CheckBox,
        UISemanticRole::Radio => WindowAccessibilityRole::Radio,
        UISemanticRole::Slider => WindowAccessibilityRole::Slider,
        UISemanticRole::TextInput => WindowAccessibilityRole::TextInput,
        UISemanticRole::Progress => WindowAccessibilityRole::Progress,
        UISemanticRole::ComboBox => WindowAccessibilityRole::ComboBox,
        UISemanticRole::ListBox => WindowAccessibilityRole::ListBox,
        UISemanticRole::Option => WindowAccessibilityRole::Option,
        UISemanticRole::Tab => WindowAccessibilityRole::Tab,
        UISemanticRole::TabList => WindowAccessibilityRole::TabList,
        UISemanticRole::TabPanel => WindowAccessibilityRole::TabPanel,
        UISemanticRole::Disclosure => WindowAccessibilityRole::Disclosure,
        UISemanticRole::Splitter => WindowAccessibilityRole::Splitter,
        UISemanticRole::Tree => WindowAccessibilityRole::Tree,
        UISemanticRole::TreeItem => WindowAccessibilityRole::TreeItem,
        UISemanticRole::Table => WindowAccessibilityRole::Table,
        UISemanticRole::Row => WindowAccessibilityRole::Row,
        UISemanticRole::Cell => WindowAccessibilityRole::Cell,
        UISemanticRole::ColumnHeader => WindowAccessibilityRole::ColumnHeader,
        UISemanticRole::RowHeader => WindowAccessibilityRole::RowHeader,
        UISemanticRole::Heading => WindowAccessibilityRole::Heading,
        UISemanticRole::Link => WindowAccessibilityRole::Link,
        UISemanticRole::Navigation => WindowAccessibilityRole::Navigation,
        UISemanticRole::Main => WindowAccessibilityRole::Main,
        UISemanticRole::Banner => WindowAccessibilityRole::Banner,
        UISemanticRole::ContentInfo => WindowAccessibilityRole::ContentInfo,
        UISemanticRole::Complementary => WindowAccessibilityRole::Complementary,
        UISemanticRole::Region => WindowAccessibilityRole::Region,
    }
}

fn published_value(value: &UISemanticValue) -> WindowAccessibilityValue {
    match value {
        UISemanticValue::None => WindowAccessibilityValue::None,
        UISemanticValue::Text(text) => WindowAccessibilityValue::Text(text.clone()),
        UISemanticValue::Toggle(on) => WindowAccessibilityValue::Toggle(*on),
        UISemanticValue::Number { value, min, max } => WindowAccessibilityValue::Number {
            value: f64::from(*value),
            min: f64::from(*min),
            max: f64::from(*max),
        },
    }
}

fn published_actions(actions: UISemanticActions) -> WindowAccessibilityActions {
    WindowAccessibilityActions {
        focus: actions.focus,
        invoke: actions.invoke,
        set_value: actions.set_value,
        set_text: actions.set_text,
        set_text_selection: false,
        replace_selected_text: false,
    }
}

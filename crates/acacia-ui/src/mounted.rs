//! The mounted half of a UI document.
//!
//! A [`UIDocument`] is what the author wrote: immutable, shareable, and the
//! same for every canvas that mounts it. A [`MountedUiInstance`] is what one
//! canvas made of it -- computed styles, dirty flags, layout nodes, control
//! state, runtime text, classes, custom states and style overrides -- and it is
//! the only half anything mutates. Two canvases mounting the same
//! `Arc<UIDocument>` therefore hover, scroll, type and restyle independently.
//!
//! Per-node mounted state is a column of [`MountedNode`] parallel to the
//! document's nodes: index `i` of `nodes` is index `i` of `document.dom.nodes`.

pub(crate) mod generated;
mod identity;
mod select;
mod values;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::Resource;
use acacia_loader::Handle;
use acacia_ui_api::UiStateId;
use acacia_ui_controls::{TextComposition, TextFieldState, TextSelection};
use acacia_ui_layout::{DirtyFlags, LayoutResult, LayoutTree, VisualOrder};
use acacia_ui_paint::{PaintList, UiDynamicSourceId};
use acacia_ui_style::{Color, ComputedStyle, Declaration, PseudoState, Stylesheet};
use acacia_ui_text::ShapedText;

use crate::canvas_state::{InlineLayoutState, TextMeasureKey};
use crate::css_loader::CascadingStyleSheets;
use crate::document::UIDocument;
use crate::dom::DomTree;
use crate::geometry_cache::GeometryCache;
use crate::popup::{TooltipHover, UiPopupLayer};
use crate::semantics::UiSemanticTree;
use crate::systems::scroll::ScrollbarGrab;
use crate::systems::{DragState, GestureState, UiFocusModality, UiFocusScopeFrame};

pub use identity::UiHandleRefusal;
pub use values::{MountedSelection, UiSelectionKey};

/// One node's mounted state.
///
/// Everything here is derived or runtime state. The authored node it belongs to
/// -- tag, id, authored classes, authored attributes, inline style, topology --
/// stays in the shared document and is never written.
#[derive(Clone, Debug)]
pub struct MountedNode {
    /// What must be recomputed for this node before the next frame.
    pub dirty: DirtyFlags,
    /// Interaction state the selector engine reads for `:hover`/`:active`/
    /// `:focus`.
    pub pseudo_state: PseudoState,
    /// The style the cascade resolved for this node.
    pub computed_style: ComputedStyle,
    /// The layout node this node owns in the canvas's layout tree.
    pub taffy_node: Option<taffy::NodeId>,
    /// How far this node has scrolled its own content.
    pub scroll_offset: [f32; 2],
    /// The box a `@container` rule written under this node reads, as the last
    /// layout measured it, or `None` while this node is not a query container.
    pub container: Option<acacia_ui_style::ContainerBox>,
    /// Attribute values written at runtime, shadowing the authored ones.
    pub(crate) values: Vec<(String, String)>,
    /// Text written at runtime. On a text node it replaces that node's authored
    /// text; on an element it is the text of a writable slot the document holds
    /// no text node for.
    pub(crate) text: Option<String>,
    /// The runtime class list, or `None` while it is still the authored one.
    pub(crate) classes: Option<Vec<String>>,
    /// The custom presentation states set on this node, by the identifiers the
    /// one interned store handed out, in ascending order. A document never
    /// authors one: a state exists because a runtime surface set it.
    pub(crate) custom_states: Vec<UiStateId>,
    /// Style overrides written at runtime, in write order.
    pub(crate) presentation: Vec<Declaration>,
    /// The dynamic image source a package attached to this element, when one
    /// is attached. Paint draws it where a catalog `background-image` would go,
    /// so an element a package feeds frames to needs no CSS at all.
    pub(crate) dynamic_image: Option<UiDynamicSourceId>,
    /// Whether the runtime shows this node. The presentation surface's own
    /// gate: closing it forces `display: none` when styles resolve, so layout,
    /// paint, hit-testing and semantics all honour it without a second model of
    /// what is showing. Opening it removes the gate and nothing else -- a node
    /// the author hid stays hidden.
    pub(crate) visible: bool,
    /// What this node has selected, for an element that selects.
    pub(crate) selection: MountedSelection,
    /// What a `::selection` rule says the selected run of this node's text is
    /// drawn in, or `None` while no rule says anything about it. It is a style
    /// of a fragment rather than of a node: it has no box and no place in the
    /// tree, and it is stored here only because the fragment is part of what
    /// this node paints.
    pub(crate) selection_style: Option<SelectionStyle>,
}

/// How the selected run of one element's text is drawn.
///
/// Only what an author actually wrote is kept. A `background` nobody declared
/// leaves the runtime's own highlight in place, and a `color` nobody declared
/// leaves the selected glyphs the colour the rest of the text is drawn in, so
/// a rule that says one thing changes exactly that one thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SelectionStyle {
    /// The fill drawn behind the selected run.
    pub(crate) background: Option<Color>,
    /// The colour the selected glyphs are drawn in.
    pub(crate) color: Option<Color>,
}

impl MountedNode {
    /// Record this node's damage.
    ///
    /// Anything that changes how a node resolves, lays out or draws can change
    /// what it means to a reader, so every damage recorded here stales the
    /// semantic derivation with it. The semantics pass is the only one that
    /// clears that flag, which is why it survives the style, layout and paint
    /// passes clearing their own.
    pub fn mark(&mut self, flags: DirtyFlags) {
        if flags.is_empty() {
            return;
        }
        self.dirty |= flags | DirtyFlags::SEMANTICS_DIRTY;
    }

    /// A node that has been mounted but not yet resolved, laid out or painted.
    fn new() -> Self {
        Self {
            dirty: DirtyFlags::all(),
            pseudo_state: PseudoState::empty(),
            computed_style: ComputedStyle::default(),
            taffy_node: None,
            scroll_offset: [0.0, 0.0],
            container: None,
            values: Vec::new(),
            text: None,
            classes: None,
            custom_states: Vec::new(),
            presentation: Vec::new(),
            dynamic_image: None,
            visible: true,
            selection: MountedSelection::default(),
            selection_style: None,
        }
    }
}

/// A borrowed read view of one mounted document: the shared authored tree and
/// the mounted column beside it.
///
/// It is `Copy` and holds only the two halves a reader needs, so a pass that
/// mutates one of the instance's caches can still read the tree beside it.
#[derive(Clone, Copy)]
pub struct MountedDom<'a> {
    pub dom: &'a DomTree,
    pub nodes: &'a [MountedNode],
    /// The order each box's children are laid out, painted and hit-tested in.
    pub visual_order: &'a VisualOrder,
    /// The popups this instance is projecting. A walk that draws or points at
    /// the document reads it to know which of its boxes are somewhere else.
    pub(crate) popups: &'a UiPopupLayer,
    /// What each editable control holds beside its value. A preedit is text a
    /// field displays without holding, so a reader that asks what a field is
    /// showing -- the cascade included, for `:placeholder-shown` -- cannot
    /// answer from the document alone.
    pub(crate) text_fields: &'a HashMap<u32, TextFieldState>,
}

impl<'a> MountedDom<'a> {
    /// The view of one instance.
    pub fn of(instance: &'a MountedUiInstance) -> Self {
        Self {
            dom: &instance.document.dom,
            nodes: &instance.nodes,
            visual_order: &instance.visual_order,
            popups: &instance.popups,
            text_fields: &instance.text_fields,
        }
    }

    pub fn root(self) -> u32 {
        self.dom.root
    }

    pub fn len(self) -> usize {
        self.dom.nodes.len()
    }

    pub fn is_empty(self) -> bool {
        self.dom.nodes.is_empty()
    }

    pub fn node(self, idx: u32) -> &'a crate::dom::DomNode {
        &self.dom.nodes[idx as usize]
    }

    pub fn style(self, idx: u32) -> &'a ComputedStyle {
        &self.nodes[idx as usize].computed_style
    }

    /// What `idx` holds beside its value, when anything has edited it.
    pub(crate) fn field(self, idx: u32) -> Option<&'a TextFieldState> {
        self.text_fields.get(&idx)
    }

    /// What an input method is composing into `idx`, or `""` when none is.
    pub(crate) fn preedit(self, idx: u32) -> &'a str {
        self.field(idx).map_or("", TextFieldState::preedit)
    }

    pub fn parent(self, idx: u32) -> Option<u32> {
        self.dom.nodes[idx as usize].parent
    }

    pub fn children(self, idx: u32) -> &'a [u32] {
        &self.dom.nodes[idx as usize].children
    }

    /// `idx`'s children in the order layout, paint and hit testing walk them:
    /// the source order, moved by whatever `order` its children declare.
    pub fn visual_children(self, idx: u32) -> &'a [u32] {
        self.visual_order.children(idx, self.children(idx))
    }
}

/// One canvas's mounted document.
pub struct MountedUiInstance {
    /// The document this instance mounted. Shared, and never written.
    pub document: Arc<UIDocument>,
    /// Mounted state per document node, in document node order.
    pub nodes: Vec<MountedNode>,
    /// First identity slot of this canvas's contiguous range.
    pub(crate) slot_base: u64,
    /// How many slots that range holds.
    pub(crate) slot_capacity: u64,
    /// Mount generation every identity this instance hands out reports.
    pub(crate) generation: u32,
    pub layout_tree: LayoutTree,
    /// The visual order every box's children are traversed in, derived from
    /// their `order`. The document's own child lists keep the authored order.
    pub visual_order: VisualOrder,
    pub paint_list: PaintList,
    /// Final shaped text per DOM node index, shaped at the node's final layout
    /// width. Consumed by the paint path.
    pub shaped_text: HashMap<u32, ShapedText>,
    /// Measure key that produced the current paint-facing shape per DOM node.
    /// Lets dirty layout passes keep an unchanged final shape in place without
    /// cloning and dropping all glyph lines again.
    pub shaped_text_keys: HashMap<u32, TextMeasureKey>,
    /// Shape key whose glyph UVs and atlas placement have already been resolved
    /// at `atlas_scale`. Prevents repeated paint-dirty passes from re-resolving
    /// an unchanged stored shape.
    pub shaped_text_atlas_keys: HashMap<u32, TextMeasureKey>,
    /// Display scale the glyph placement in `shaped_text` was resolved at.
    /// Glyphs are rasterized at `font-size * atlas_scale` physical pixels, so a
    /// target window that changes scale re-resolves placement and repaints.
    /// Authored layout is logical and is not affected.
    pub atlas_scale: f32,
    /// Measure-time shaping cache keyed by DOM node, width bucket, and the
    /// text/font inputs that affect shaping.
    pub measure_cache: HashMap<TextMeasureKey, ShapedText>,
    /// Anonymous inline-formatting contexts and their per-DOM-node fragments.
    pub inline_layout: InlineLayoutState,
    pub stylesheets: Vec<Stylesheet>,
    /// Number of authored inline sheets at the front of `stylesheets`.
    /// External sheets are appended after this prefix as they load.
    pub inline_stylesheet_count: usize,
    /// Catalog key of the document that produced this state. Retained so a
    /// runtime document replacement can resolve relative linked stylesheets.
    pub document_key: Option<String>,
    /// Full, deduplicated set of resolved external stylesheet keys authored by
    /// the document. Unlike `pending_css_keys`, this survives loading and is
    /// therefore also the stable snapshot used by hot-reload comparisons.
    pub external_css_keys: Vec<String>,
    /// External stylesheet catalog keys resolved from `<link>` hrefs that have
    /// not yet been requested from the asset server.
    pub pending_css_keys: Vec<String>,
    /// Requested `CascadingStyleSheets` handles awaiting load.
    pub css_handles: Vec<Handle<CascadingStyleSheets>>,
    /// Stable authored-link slot for each requested external asset.
    pub css_asset_orders: HashMap<AssetId, usize>,
    /// Loaded external sheets in authored `<link>` order.
    pub external_stylesheets: Vec<Option<Stylesheet>>,
    pub needs_full_rebuild: bool,
    pub last_layout_size: Option<[f32; 2]>,
    /// Surface the styles were last resolved against, so a canvas that is
    /// drawn on a different one reads its viewport-relative lengths and its
    /// authored media conditions again.
    pub last_style_environment: Option<acacia_ui_style::MediaEnvironment>,
    pub render_mode: crate::canvas::RenderMode,
    pub scale_mode: crate::canvas::CanvasScaleMode,
    pub target_window: acacia_window::WindowId,
    pub sort_order: i32,
    /// Camera entity for `ScreenSpaceCamera` mode.
    pub target_camera: Option<acacia_core::Entity>,
    /// Placement entity for `WorldSpace` mode.
    pub world_placement: Option<acacia_core::Entity>,
    pub reference_resolution: [f32; 2],
    pub screen_match_mode: crate::canvas::CanvasScreenMatchMode,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
    /// Active CSS transitions, keyed by DOM node index.
    pub transitions: crate::transition::ActiveTransitions,
    /// Active CSS animations, keyed by DOM node index.
    pub animations: crate::animation::ActiveAnimations,
    /// Per-node geometry cache for incremental paint updates.
    pub geometry_cache: GeometryCache,
    /// The popups this instance is projecting: the authored subgraphs it is
    /// showing somewhere other than where they were written.
    pub(crate) popups: UiPopupLayer,
    /// The boxes the runtime derived for `::before` and `::after`. They are
    /// not nodes: nothing in `nodes`, no identity, no query and no binding
    /// reaches one, and only their owner addresses them.
    pub(crate) generated: generated::GeneratedBoxes,
    /// DOM node index of the node the pointer is over, or `None`. What the
    /// pointer is holding is not here: a press binds a pointer rather than a
    /// canvas, so `UiPointerCapture` keys it by the pointer that took it.
    pub hovered_node: Option<u32>,
    /// DOM node index of the control that currently holds keyboard focus, or
    /// `None`. Mirrored onto `PseudoState::FOCUS` so `:focus` keeps resolving.
    /// One window's focus is one element, so a canvas taking it takes it from
    /// the others on the same window.
    pub focused_node: Option<u32>,
    /// Whether the focus that is seated is focus the control should advertise.
    /// Focus that arrived by keyboard or from the platform always is; focus a
    /// pointer seated is only when the control takes typed text, because a
    /// field that is about to receive characters has to show where they go.
    pub(crate) focus_visible: bool,
    /// What moved focus to where it is. A ring belongs to focus a person
    /// navigated to, so this is a fact of its own rather than part of
    /// `focused_node`.
    pub focus_modality: UiFocusModality,
    /// The modal scopes focus has been moved into, innermost last, each
    /// remembering where to give focus back when it goes away.
    pub focus_scopes: Vec<UiFocusScopeFrame>,
    /// What each editable control holds beside its value -- its selection, the
    /// composition open on it, and what it can be stepped back through --
    /// keyed by node index. A control nothing has edited yet holds no entry,
    /// and answers as an untouched field would.
    pub(crate) text_fields: HashMap<u32, TextFieldState>,
    /// The clipboard read the focused text input is waiting for, if any.
    pub(crate) pending_paste: Option<crate::canvas_state::UiPendingPaste>,
    /// Direct pointers being followed, and the pan or pinch they are driving.
    pub(crate) gestures: GestureState,
    /// The drag this canvas is following: what it carries, and what it is over.
    pub(crate) drag: DragState,
    /// The scrollbar thumb a pointer is holding, if one is held. A bar is no
    /// node, so the pointer that took one is remembered here rather than in
    /// the capture book, which binds pointers to elements.
    pub(crate) scrollbar_grab: Option<ScrollbarGrab>,
    /// The tooltip whose anchor the pointer is resting on, and when it
    /// arrived. A tooltip waits before it shows, so the wait is a fact about
    /// the canvas the pointer is over rather than about the tooltip, which is
    /// not open yet and has nowhere to keep it.
    pub(crate) tooltip_hover: Option<TooltipHover>,
    /// Compositor-promoted opacity overrides, keyed by DOM node index.
    pub compositor_opacity: HashMap<u32, f32>,
    /// What each of the document's binding slots last committed, in slot order.
    /// A slot nothing has written holds nothing.
    pub(crate) bindings: Vec<Option<crate::presentation::UiBindingValue>>,
    /// What this mount currently means, derived from the nodes above. Refreshed
    /// by the semantics pass while any node carries `SEMANTICS_DIRTY`.
    semantics: UiSemanticTree,
}

impl MountedUiInstance {
    /// Mount `document`, with everything derived from it left to be computed.
    pub fn new(document: Arc<UIDocument>, document_key: Option<&str>) -> Self {
        let node_count = document.dom.nodes.len();
        let (slot_base, slot_capacity) = identity::allocate(node_count);
        let mut instance = Self {
            nodes: vec![MountedNode::new(); node_count],
            bindings: vec![None; document.binding_slots.len()],
            document,
            slot_base,
            slot_capacity,
            generation: 1,
            layout_tree: LayoutTree::new(),
            visual_order: VisualOrder::default(),
            paint_list: PaintList::new(),
            shaped_text: HashMap::new(),
            shaped_text_keys: HashMap::new(),
            shaped_text_atlas_keys: HashMap::new(),
            atlas_scale: 1.0,
            measure_cache: HashMap::new(),
            inline_layout: InlineLayoutState::default(),
            stylesheets: Vec::new(),
            inline_stylesheet_count: 0,
            document_key: document_key.map(str::to_owned),
            external_css_keys: Vec::new(),
            pending_css_keys: Vec::new(),
            css_handles: Vec::new(),
            css_asset_orders: HashMap::new(),
            external_stylesheets: Vec::new(),
            needs_full_rebuild: true,
            last_layout_size: None,
            last_style_environment: None,
            render_mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::canvas::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [800.0, 600.0],
            screen_match_mode: crate::canvas::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            transitions: HashMap::new(),
            animations: HashMap::new(),
            geometry_cache: GeometryCache::new(),
            popups: UiPopupLayer::default(),
            generated: generated::GeneratedBoxes::default(),
            hovered_node: None,
            focused_node: None,
            focus_visible: false,
            focus_modality: UiFocusModality::default(),
            focus_scopes: Vec::new(),
            text_fields: HashMap::new(),
            pending_paste: None,
            gestures: GestureState::default(),
            drag: DragState::default(),
            scrollbar_grab: None,
            tooltip_hover: None,
            compositor_opacity: HashMap::new(),
            semantics: UiSemanticTree::default(),
        };
        crate::systems::controls::radio::initialize(&mut instance);
        instance
    }

    /// The document this instance mounted.
    pub fn document(&self) -> &UIDocument {
        &self.document
    }

    /// The authored tree. Reads only: a mounted instance never rewrites what
    /// the author wrote.
    pub fn dom(&self) -> &DomTree {
        &self.document.dom
    }

    /// What `control` holds beside its value, when anything has edited it.
    pub fn text_field(&self, control: u32) -> Option<&TextFieldState> {
        self.text_fields.get(&control)
    }

    /// What `control` holds beside its value, opening a fresh field for one
    /// nothing has edited yet. Every write goes through here, so a field is
    /// stored exactly when there is something to remember about it.
    pub(crate) fn text_field_mut(&mut self, control: u32) -> &mut TextFieldState {
        self.text_fields.entry(control).or_default()
    }

    /// What the focused control has selected, and where its caret is, as UTF-8
    /// byte positions in that control's committed text. A collapsed selection
    /// is a plain caret, and a canvas with nothing focused reports one at the
    /// start.
    pub fn selection(&self) -> TextSelection {
        self.focused_node
            .and_then(|node| self.text_field(node))
            .map_or_else(TextSelection::default, TextFieldState::selection)
    }

    /// What the focused control is composing, when an input method has an
    /// unfinished word open on it. Composition is a property of the field being
    /// typed into, so a canvas with nothing focused is composing nothing.
    pub fn composition(&self) -> Option<&TextComposition> {
        self.focused_node
            .and_then(|node| self.text_field(node))
            .and_then(TextFieldState::composition)
    }

    /// The read view of this instance.
    pub fn view(&self) -> MountedDom<'_> {
        MountedDom::of(self)
    }

    /// The tree and the mounted column, borrowed apart, for a pass that walks
    /// topology while writing mounted state.
    pub fn split_mut(&mut self) -> (&DomTree, &mut [MountedNode]) {
        (&self.document.dom, &mut self.nodes)
    }

    pub fn root(&self) -> u32 {
        self.document.dom.root
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The style resolved for one node.
    pub fn style(&self, idx: u32) -> &ComputedStyle {
        &self.nodes[idx as usize].computed_style
    }

    pub fn layout_rect(&self, node: u32) -> Option<LayoutResult> {
        crate::systems::coordinates::absolute_layout_rect(
            self.view(),
            &self.layout_tree,
            &self.inline_layout,
            node,
        )
    }

    /// Mark what one change costs, and what it costs the nodes around it.
    ///
    /// A layout change resizes every ancestor's content, and a style change
    /// reaches every descendant through inheritance, so both fan out from the
    /// node that changed. The document is read for topology only; the flags are
    /// this instance's.
    pub fn mark_dirty(&mut self, index: u32, flags: DirtyFlags) {
        let (dom, nodes) = self.split_mut();
        nodes[index as usize].mark(flags);
        if flags.intersects(DirtyFlags::LAYOUT_DIRTY) {
            let mut current = dom.nodes[index as usize].parent;
            while let Some(parent_idx) = current {
                if nodes[parent_idx as usize]
                    .dirty
                    .contains(DirtyFlags::LAYOUT_DIRTY)
                {
                    break;
                }
                nodes[parent_idx as usize].mark(DirtyFlags::LAYOUT_DIRTY);
                current = dom.nodes[parent_idx as usize].parent;
            }
        }
        if flags.intersects(DirtyFlags::STYLE_DIRTY) {
            let mut stack = dom.nodes[index as usize].children.clone();
            while let Some(child_idx) = stack.pop() {
                stack.extend_from_slice(&dom.nodes[child_idx as usize].children);
                nodes[child_idx as usize].mark(DirtyFlags::STYLE_DIRTY);
            }
        }
    }

    /// Mark every node, for a change that is not one node's: a viewport resize,
    /// a stylesheet arriving, a font database that gained faces.
    pub fn mark_all_dirty(&mut self, flags: DirtyFlags) {
        for node in &mut self.nodes {
            node.mark(flags);
        }
    }

    /// Whether any node is waiting for `flags`.
    pub fn any_dirty(&self, flags: DirtyFlags) -> bool {
        self.nodes.iter().any(|node| node.dirty.intersects(flags))
    }

    /// What this mount means, as of the last refresh.
    pub fn semantics(&self) -> &UiSemanticTree {
        &self.semantics
    }

    /// Derive the semantic tree again when a node says it is stale, and report
    /// whether it was derived.
    ///
    /// Clearing the flag is this pass's alone: the style, layout and paint
    /// passes clear only their own, so a change any of them recorded is still
    /// waiting here however late in the frame semantics runs.
    pub fn refresh_semantics(&mut self) -> bool {
        if !self.any_dirty(DirtyFlags::SEMANTICS_DIRTY) {
            return false;
        }
        self.semantics = self.derive_semantics();
        for node in &mut self.nodes {
            node.dirty.remove(DirtyFlags::SEMANTICS_DIRTY);
        }
        true
    }
}

/// The mounted documents of every canvas in a world.
pub struct UiDocumentStore {
    canvases: BTreeMap<Entity, MountedUiInstance>,
}

impl Resource for UiDocumentStore {}

impl UiDocumentStore {
    pub fn new() -> Self {
        Self {
            canvases: BTreeMap::new(),
        }
    }

    pub fn get(&self, entity: Entity) -> Option<&MountedUiInstance> {
        self.canvases.get(&entity)
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut MountedUiInstance> {
        self.canvases.get_mut(&entity)
    }

    pub fn insert(&mut self, entity: Entity, state: MountedUiInstance) {
        self.canvases.insert(entity, state);
    }

    pub fn remove(&mut self, entity: Entity) -> Option<MountedUiInstance> {
        self.canvases.remove(&entity)
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.canvases.contains_key(&entity)
    }

    pub fn retain<F: FnMut(&Entity) -> bool>(&mut self, mut f: F) {
        self.canvases.retain(|e, _| f(e));
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Entity, &MountedUiInstance)> {
        self.canvases.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Entity, &mut MountedUiInstance)> {
        self.canvases.iter_mut()
    }
}

impl Default for UiDocumentStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/mounted/mod.rs"]
mod tests;

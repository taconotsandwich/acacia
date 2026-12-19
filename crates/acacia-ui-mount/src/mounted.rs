//! The mounted half of a UI document.
//!
//! A [`CompiledUIDocument`] is what the author wrote: immutable, shareable, and the
//! same for every canvas that mounts it. A [`MountedUIInstance`] is what one
//! canvas made of it -- computed styles, dirty flags, layout nodes, control
//! state, runtime text, classes, custom states and style overrides -- and it is
//! the only half anything mutates. Two canvases mounting the same
//! `Arc<CompiledUIDocument>` therefore hover, scroll, type and restyle independently.
//!
//! Per-node mounted state is a column of [`MountedNode`] parallel to the
//! document's nodes: index `i` of `nodes` is index `i` of `dom.nodes`, the
//! instance's own copy of the authored tree. The copy is what a projection
//! appends to: a record's elements are mounted nodes like any other, and the
//! authored document stays what the author wrote.

pub mod collection;
pub mod compiled;
mod damage;
mod default_summary;
use compiled::{MountSeed, UIBinding, UIBindingSlot, UICollectionField, UICollectionView, UIItemTemplate, UITextSlot};
pub mod generated;
mod identity;
pub mod interaction;
mod keyed;
pub(crate) mod keyed_focus;
mod live;
mod liveness;
mod node;
pub mod parts;
pub(crate) mod picker;
pub mod project;
mod prompt_image;
mod recycle;
pub(crate) mod resolve_urls;
mod select;
mod selection;
pub(crate) mod svg_shape;
pub use svg_shape::parse_svg_view_box;
mod table;
mod tooltip;
pub mod tree;
mod values;
pub(crate) use values::node_audio_cue;
pub mod virtual_list;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use acacia_core::{AssetId, ClockId, Entity, Rect};
use acacia_ecs::Resource;
use acacia_loader::Handle;
use acacia_ui_api::{UIElementId, UIPropertyId};
use acacia_ui_layout::{DirtyFlags, LayoutTree, VisualOrder};
use acacia_ui_paint::PaintList;
use acacia_ui_style::{ComputedStyle, Stylesheet};
use acacia_ui_text::ShapedText;
use acacia_ui_text::{TextComposition, TextFieldState, TextSelection};

use crate::canvas_state::{InlineLayoutState, TextMeasureKey};
use crate::css_loader::CascadingStyleSheets;
use crate::dom::DomTree;
use crate::geometry_cache::GeometryCache;
use crate::popup::{TooltipHover, UIPopupLayer};
use crate::semantics::UISemanticTree;
use crate::systems::scroll::ScrollbarGrab;
use crate::systems::{UIFocusModality, UIFocusScopeFrame};
use acacia_ui_core::CompiledUIDocument;
use interaction::{DragState, PendingTextSelection, SplitGrab, TypedField};

pub use collection::{UICollectionChange, UICollectionRecord};
pub use identity::UIHandleRefusal;
pub use live::{LiveNode, MountedPaint};
pub use node::MountedNode;
pub use node::{SelectionStyle, VectorImageSource};
pub use values::{MountedSelection, UISelectionKey};

/// `length` layout pixels moved to the nearest whole device pixel, at
/// `device_ratio` device pixels per layout pixel.
///
/// A line box is built from its fonts' ascent, descent and line gap on whole
/// device pixels: HTML leaves those values to the browser, and Chrome rounds
/// each of them this way before it lays a line out.
pub(crate) fn on_device_pixels(length: f32, device_ratio: f32) -> f32 {
    (length * device_ratio).round() / device_ratio
}

/// How far above and below its baseline a line `line_height` tall reaches
/// around text that reaches `ascent` above it and `descent` below: the
/// text's content area on whole device pixels, at `device_ratio` device
/// pixels per layout pixel, with half the leading on either side (CSS 2.1
/// §10.8.1).
pub(crate) fn line_span(ascent: f32, descent: f32, line_height: f32, device_ratio: f32) -> [f32; 2] {
    let [ascent, descent] = [ascent, descent].map(|length| on_device_pixels(length, device_ratio));
    let half_leading = (line_height - (ascent + descent)) * 0.5;
    [ascent + half_leading, descent + half_leading]
}

/// The line height in pixels of text `font_size` tall styled `style`, at
/// `device_ratio` device pixels per layout pixel. A `normal` line height is
/// the ascent, descent and line gap of the first available font of `fonts`,
/// each on whole device pixels.
pub(crate) fn line_height_in(
    fonts: &acacia_ui_text::FontMetricsSource,
    style: &ComputedStyle,
    font_size: f32,
    device_ratio: f32,
) -> f32 {
    use acacia_ui_style::units::FontMetrics;

    let metrics = fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style);
    match (style.line_height, metrics.ascent, metrics.descent) {
        (acacia_ui_style::LineHeight::Normal, Some(ascent), Some(descent)) => {
            [ascent, descent, metrics.line_gap.unwrap_or(0.0)]
                .into_iter()
                .map(|em| on_device_pixels(em * font_size, device_ratio))
                .sum()
        }
        _ => style.line_height.resolve(font_size, metrics),
    }
}

/// The width in pixels of one `ch` of text `font_size` tall styled `style`: the
/// advance of `0` in the first available font, half an em when it has none.
pub(crate) fn character_width_in(
    fonts: &acacia_ui_text::FontMetricsSource,
    style: &ComputedStyle,
    font_size: f32,
) -> f32 {
    use acacia_ui_style::units::FontMetrics;

    let metrics = fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style);
    metrics.zero_advance.unwrap_or(0.5) * font_size
}

/// A borrowed read view of one mounted document: the shared authored tree and
/// the mounted column beside it.
///
/// It is `Copy` and holds only the two halves a reader needs, so a pass that
/// mutates one of the instance's caches can still read the tree beside it.
#[derive(Clone, Copy)]
pub struct MountedDom<'a> {
    dom: &'a DomTree,
    nodes: &'a [MountedNode],
    live: liveness::LiveBits<'a>,
    /// The order each box's children are laid out, painted and hit-tested in.
    pub visual_order: &'a VisualOrder,
    /// The popups this instance is projecting. A walk that draws or points at
    /// the document reads it to know which of its boxes are somewhere else.
    pub popups: &'a UIPopupLayer,
    /// What each editable control holds beside its value. A preedit is text a
    /// field displays without holding, so a reader that asks what a field is
    /// showing -- the cascade included, for `:placeholder-shown` -- cannot
    /// answer from the document alone.
    pub text_fields: &'a HashMap<u32, TextFieldState>,
    /// Resolved styles and states for pseudo-element parts without layout nodes.
    pub parts: &'a parts::PartStyles,
    /// The fonts line heights and font-relative lengths are measured in.
    fonts: &'a acacia_ui_text::FontMetricsSource,
    /// Device pixels per layout pixel, which line boxes round their fonts'
    /// vertical metrics to.
    device_ratio: f32,
}

impl<'a> MountedDom<'a> {
    /// The view of one instance.
    pub fn of(instance: &'a MountedUIInstance) -> Self {
        Self {
            dom: &instance.dom,
            nodes: &instance.nodes,
            live: instance.live.view(),
            visual_order: &instance.visual_order,
            popups: &instance.popups,
            text_fields: &instance.text_fields,
            parts: &instance.parts,
            fonts: &instance.font_metrics,
            device_ratio: instance.device_ratio,
        }
    }

    /// The line height in pixels of text `font_size` tall styled `style`.
    pub(crate) fn line_height(self, style: &ComputedStyle, font_size: f32) -> f32 {
        line_height_in(self.fonts, style, font_size, self.device_ratio)
    }

    /// Device pixels per layout pixel on the window the document is drawn on.
    pub(crate) fn device_ratio(self) -> f32 {
        self.device_ratio
    }

    /// `length` layout pixels on the nearest whole device pixel of the window
    /// the document is drawn on.
    pub(crate) fn on_device_pixels(self, length: f32) -> f32 {
        on_device_pixels(length, self.device_ratio)
    }

    /// The width in pixels of one `ch` of text `font_size` tall styled `style`.
    pub(crate) fn character_width(self, style: &ComputedStyle, font_size: f32) -> f32 {
        character_width_in(self.fonts, style, font_size)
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

    /// Whether `idx` is the popup an input picks its value in, or a node
    /// inside it: the runtime's own, which no author selector sees.
    pub fn is_picker_node(self, idx: u32) -> bool {
        self.nodes.get(idx as usize).is_some_and(|node| node.in_picker)
    }

    pub fn node(self, idx: u32) -> &'a crate::dom::DomNode {
        &self.dom.nodes[idx as usize]
    }

    pub fn style(self, idx: u32) -> &'a ComputedStyle {
        &self.nodes[idx as usize].computed_style
    }

    /// What `idx` holds beside its value, when anything has edited it.
    pub fn field(self, idx: u32) -> Option<&'a TextFieldState> {
        self.text_fields.get(&idx)
    }

    /// What an input method is composing into `idx`, or `""` when none is.
    pub fn preedit(self, idx: u32) -> &'a str {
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
pub struct MountedUIInstance {
    /// The document this instance mounted. Shared, and never written.
    pub document: Arc<CompiledUIDocument>,
    pub(crate) authored_children: Vec<Vec<u32>>,
    pub text_slots: Vec<UITextSlot>,
    pub binding_slots: Vec<UIBindingSlot>,
    pub bound_elements: Vec<UIBinding>,
    pub item_templates: Arc<[UIItemTemplate]>,
    pub collection_views: Arc<[UICollectionView]>,
    pub collection_fields: Vec<UICollectionField>,
    pub tables: Vec<compiled::UITable>,
    /// The tree this instance mounts: the document's, plus the records it has
    /// projected into it. It starts as a copy of the authored tree and only
    /// ever grows, so a node index never means a different node than it did.
    dom: DomTree,
    pub(crate) compiled_nodes: Vec<acacia_ui_core::compiled::CompiledNodeId>,
    /// Mounted state per node, in node order.
    nodes: Vec<MountedNode>,
    /// Arena-indexed bitset of attached (live) slots; parked copies are cleared.
    live: liveness::LiveBitset,
    /// Monotonic epoch incremented on each full layout scaffold rebuild.
    scaffold_epoch: u64,
    pub(crate) style_dirty_stack: Vec<u32>,
    /// What each collection the document projects currently holds, and where
    /// each record's copy of the template stands.
    pub(crate) collections: collection::UICollections,
    /// First identity slot of this canvas's contiguous range.
    pub(crate) slot_base: u64,
    /// How many slots that range holds.
    pub(crate) slot_capacity: u64,
    /// The further ranges projected nodes were given, in the order taken.
    pub(crate) slot_extra: Vec<identity::SlotSegment>,
    /// Mount generation every identity this instance hands out reports.
    pub generation: u32,
    /// High-water mark across mount and recycled item generations so reloaded
    /// mounts never reuse an identity even after pooled copies are dropped.
    max_generation: u32,
    pub(crate) pending_scroll_anchors: Option<Vec<crate::systems::scroll::anchor::ScrollAnchor>>,
    pub layout_tree: LayoutTree,
    pub(crate) placements: crate::systems::layout::geometry::PlacementState,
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
    /// Authored layout is logical; only its line boxes follow the scale,
    /// through `device_ratio`.
    pub atlas_scale: f32,
    /// Device pixels per layout pixel on the window the canvas is drawn on,
    /// as of its last layout. Line boxes put their fonts' ascents, descents
    /// and line gaps on whole device pixels, so a window that changes scale
    /// lays the canvas out again.
    pub(crate) device_ratio: f32,
    /// Atlas placement revision used by stored glyph UVs and text geometry.
    pub atlas_placement_revision: u64,
    /// Measure-time shaping cache keyed by DOM node, width bucket, and the
    /// text/font inputs that affect shaping.
    pub measure_cache: HashMap<TextMeasureKey, ShapedText>,
    /// Anonymous inline-formatting contexts and their per-DOM-node fragments.
    pub inline_layout: InlineLayoutState,
    /// The anonymous tables around table parts no table box holds.
    pub(crate) anonymous_tables: crate::systems::layout::anonymous_tables::AnonymousTables,
    /// The image alpha masks the canvas hit-tests `hit-test-alpha` against,
    /// handed over by paint each frame.
    pub(crate) image_coverage: acacia_ui_paint::UICoverageMasks,
    pub(crate) pending_layout_structure: std::collections::BTreeSet<u32>,
    pub structural_readers: crate::systems::style::RelationIndex,
    /// The cascade, in tree order: the run of inline styles before each
    /// `<link rel="stylesheet">`, that link's sheet (empty until it loads),
    /// and the run after the last link. A loaded sheet no link places
    /// follows them all.
    pub stylesheets: Vec<Stylesheet>,
    /// For each `<link rel="stylesheet">`, in tree order, its slot in
    /// `external_css_keys` and `external_stylesheets`, or `None` when its
    /// href resolves to no catalog key.
    pub stylesheet_link_slots: Vec<Option<usize>>,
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
    /// Stable slot in `external_stylesheets` for each requested external
    /// asset.
    pub css_asset_orders: HashMap<AssetId, usize>,
    /// Loaded external sheets, one slot for each of `external_css_keys`.
    pub external_stylesheets: Vec<Option<Stylesheet>>,
    pub needs_full_rebuild: bool,
    pub last_layout_size: Option<[f32; 2]>,
    /// Surface the styles were last resolved against, so a canvas that is
    /// drawn on a different one reads its viewport-relative lengths and its
    /// authored media conditions again.
    pub last_style_environment: Option<acacia_ui_style::MediaEnvironment>,
    /// The fonts `ch` and `ex` were last measured in. A different snapshot
    /// restyles the elements that measured in it.
    pub(crate) font_metrics: acacia_ui_text::FontMetricsSource,
    pub render_mode: crate::canvas::RenderMode,
    pub scale_mode: crate::canvas::CanvasScaleMode,
    /// Logical pixels per CSS pixel (1/96 inch) on the window the canvas is
    /// drawn on, which `ConstantPhysicalSize` divides its viewport by.
    pub physical_size_scale: f32,
    pub target_window: acacia_window::WindowId,
    pub sort_layer: u8,
    pub sort_order: i16,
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
    /// Clock domain driving animations, transitions, and motion on this canvas.
    pub clock: ClockId,
    /// The element of another canvas this one is mounted at, and where that
    /// element was last placed. A mounted canvas reads its viewport here.
    pub mount: Option<crate::systems::mount::CanvasMount>,
    /// Per-node geometry cache for incremental paint updates.
    pub geometry_cache: GeometryCache,
    /// The popups this instance is projecting: the authored subgraphs it is
    /// showing somewhere other than where they were written.
    pub popups: UIPopupLayer,
    /// The boxes the runtime derived for `::before` and `::after`. They are
    /// not nodes: nothing in `nodes`, no identity, no query and no binding
    /// reaches one, and only their owner addresses them.
    pub generated: generated::GeneratedBoxes,
    /// Resolved styles and states for pseudo-element parts without layout nodes.
    pub parts: parts::PartStyles,
    /// DOM node index of the node the pointer is over, or `None`. What the
    /// pointer is holding is not here: a press binds a pointer rather than a
    /// canvas, so `UIPointerCapture` keys it by the pointer that took it.
    pub hovered_node: Option<u32>,
    /// Root-to-deepest ancestor chain currently hovered, paired with each
    /// element's identity so recycled rows do not emit stale `pointerleave`s.
    pub hovered_chain: Vec<(u32, acacia_ui_api::UIElementId)>,
    /// DOM node index of the control that currently holds keyboard focus, or
    /// `None`. Mirrored onto `PseudoState::FOCUS` so `:focus` keeps resolving.
    /// One window's focus is one element, so a canvas taking it takes it from
    /// the others on the same window.
    pub focused_node: Option<u32>,
    pub logical_focus: Option<keyed_focus::CollectionFocus>,
    pub(crate) pending_selections: Vec<keyed::PendingSelection>,
    /// Text fields whose selection moved since selection changes were last
    /// published.
    pub(crate) pending_text_selections: Vec<PendingTextSelection>,
    /// `<details>` elements whose `open` state flipped since `toggle` events
    /// were last published, paired with the new open state.
    pub(crate) pending_details_toggles: Vec<(u32, bool)>,
    pub(crate) pending_focus: Option<keyed_focus::PendingFocus>,
    /// Events that reached their target since the audio cue system last ran.
    pub(crate) cue_targets: std::sync::Mutex<Vec<crate::audio_cue::CueTarget>>,
    /// The element the latest published focus change moved focus to, since
    /// pending focus was last flushed; `None` when it left focus nowhere.
    pub(crate) focus_arrival: std::sync::Mutex<Option<UIElementId>>,
    /// Whether the focus that is seated is focus the control should advertise.
    /// Focus that arrived by keyboard or from the platform always is; focus a
    /// pointer seated is only when the control takes typed text, because a
    /// field that is about to receive characters has to show where they go.
    pub focus_visible: bool,
    /// What moved focus to where it is. A ring belongs to focus a person
    /// navigated to, so this is a fact of its own rather than part of
    /// `focused_node`.
    pub focus_modality: UIFocusModality,
    /// The modal scopes focus has been moved into, innermost last, each
    /// remembering where to give focus back when it goes away.
    pub focus_scopes: Vec<UIFocusScopeFrame>,
    /// What each editable control holds beside its value -- its selection, the
    /// composition open on it, and what it can be stepped back through --
    /// keyed by node index. A control nothing has edited yet holds no entry,
    /// and answers as an untouched field would.
    pub text_fields: HashMap<u32, TextFieldState>,
    /// The clipboard read the focused text input is waiting for, if any.
    pub pending_paste: Option<crate::canvas_state::UIPendingPaste>,
    /// The focused field someone has typed into, which keeps that text in
    /// front of them until focus leaves it.
    pub(crate) typed_field: Option<TypedField>,
    /// What the focused text field last committed.
    pub(crate) focused_field_commit: Option<interaction::FocusedFieldCommit>,
    /// The commit a field made as focus left it, published as `change` ahead
    /// of the `blur` and `focusout` of the same move.
    pub(crate) pending_field_commit: Option<interaction::FieldCommit>,
    /// The slider a primary press is dragging, and the value it started at.
    pub slider_drag_commit: Option<interaction::SliderDragCommit>,
    /// The element the last click on this canvas landed on, which the next
    /// click of a streak pairs with into a `dblclick`.
    pub last_click: Option<acacia_ui_api::UIElementId>,
    /// The button Space went down on. HTML activates a button as Space comes
    /// back up, and only if it is still the button focus is on.
    pub space_activation: Option<u32>,
    /// The defaults of cancelable events whose listeners have not had their
    /// frame yet, in the order the events were published.
    pub held_defaults: Vec<interaction::HeldDefault>,
    pub(crate) code_listeners: crate::action_events::dispatch::ListenerTable,
    pub(crate) dispatch_queue: Arc<crate::action_events::dispatch::DispatchQueue>,
    /// Nodes recycled since the last gesture sync so `acacia-input` forgets them.
    pub forgotten_gesture_nodes: Vec<u32>,
    /// The drag this canvas is following: what it carries, and what it is over.
    pub drag: DragState,
    /// The scrollbar a pointer is holding, and what part of it, if one is
    /// held. A bar is no node, so the pointer that took one is remembered here
    /// rather than in the capture book, which binds pointers to elements.
    pub scrollbar_grab: Option<ScrollbarGrab>,
    /// The box of the one bar drawn hovered, and how, if any is.
    pub(crate) scrollbar_hover: Option<(u32, crate::systems::scroll::bar::BarHover)>,
    pub split_grabs: Vec<SplitGrab>,
    /// What each box the wheel turned remembers between reports: the gesture
    /// it holds, when it last moved, and the glide or fling it is in.
    pub(crate) wheel_boxes: crate::systems::scroll::wheel::WheelBoxes,
    /// Latest elapsed time observed on this instance's clock, used to anchor
    /// programmatic `scroll-behavior: smooth` animations started outside `EarlyUpdate`.
    pub(crate) scroll_clock_secs: f64,
    /// The tooltip whose anchor the pointer is resting on, and when it
    /// arrived. A tooltip waits before it shows, so the wait is a fact about
    /// the canvas the pointer is over rather than about the tooltip, which is
    /// not open yet and has nowhere to keep it.
    pub tooltip_hover: Option<TooltipHover>,
    /// The popup a color or date-like input picks its value in, once one
    /// has been opened. One serves every such input on the canvas, since at
    /// most one of them is picking at a time.
    pub(crate) input_picker: Option<crate::systems::controls::picker::InputPicker>,
    /// The file input a file dialog was asked for, and where that request
    /// is. A canvas asks for one at a time.
    pub(crate) file_dialog: Option<(u32, crate::systems::controls::file::FileDialog)>,
    /// Where the focused field's caret is in its blink.
    pub caret_blink: crate::systems::caret::CaretBlink,
    /// Compositor-promoted opacity overrides, keyed by DOM node index.
    pub compositor_opacity: HashMap<u32, f32>,
    /// What each of the document's binding slots last committed, in slot order.
    /// A slot nothing has written holds nothing.
    pub bindings: Vec<Option<crate::presentation::UIBindingValue>>,
    /// What this mount currently means, derived from the nodes above. Refreshed
    /// by the semantics pass while any node carries `SEMANTICS_DIRTY`.
    semantics: UISemanticTree,
    /// Moves on whenever something a script's snapshot reads may have: every
    /// recorded damage stales the semantic tree, so each derivation counts,
    /// and so does a binding slot taking a value that damaged nothing.
    pub presentation_revision: u64,
    /// The selector lists queries against this instance have parsed.
    pub selectors: select::SelectorCache,
}

impl MountedUIInstance {
    /// Mount `document`, with everything derived from it left to be computed.
    pub fn new(document: Arc<CompiledUIDocument>, document_key: Option<&str>) -> Self {
        let seed = MountSeed::from_compiled(&document, document_key);
        let stylesheet_links = document.stylesheet_links().len();
        let node_count = seed.dom.nodes.len();
        let (slot_base, slot_capacity) = identity::allocate(node_count);
        let mut instance = Self {
            nodes: vec![MountedNode::new(); node_count],
            live: liveness::LiveBitset::all_live(node_count),
            scaffold_epoch: 0,
            style_dirty_stack: Vec::with_capacity(node_count),
            bindings: vec![None; seed.binding_slots.len()],
            collections: collection::UICollections::of(&seed.collection_views),
            authored_children: seed.dom.nodes.iter().map(|node| node.children.clone()).collect(),
            dom: seed.dom,
            compiled_nodes: seed.compiled_nodes,
            text_slots: seed.text_slots,
            binding_slots: seed.binding_slots,
            bound_elements: seed.bindings,
            item_templates: seed.item_templates.into(),
            collection_views: seed.collection_views.into(),
            collection_fields: seed.collection_fields,
            tables: seed.tables,
            document,
            slot_base,
            slot_capacity,
            slot_extra: Vec::new(),
            generation: 1,
            max_generation: 1,
            pending_scroll_anchors: None,
            layout_tree: LayoutTree::new(),
            placements: crate::systems::layout::geometry::PlacementState::for_nodes(node_count),
            visual_order: VisualOrder::default(),
            paint_list: PaintList::new(),
            shaped_text: HashMap::new(),
            shaped_text_keys: HashMap::new(),
            shaped_text_atlas_keys: HashMap::new(),
            atlas_scale: 1.0,
            device_ratio: 1.0,
            atlas_placement_revision: 0,
            measure_cache: HashMap::new(),
            inline_layout: InlineLayoutState::default(),
            anonymous_tables: Default::default(),
            image_coverage: Default::default(),
            pending_layout_structure: Default::default(),
            structural_readers: Default::default(),
            stylesheet_link_slots: vec![None; stylesheet_links],
            stylesheets: seed.stylesheets,
            document_key: document_key.map(str::to_owned),
            external_css_keys: Vec::new(),
            pending_css_keys: Vec::new(),
            css_handles: Vec::new(),
            css_asset_orders: HashMap::new(),
            external_stylesheets: Vec::new(),
            needs_full_rebuild: true,
            last_layout_size: None,
            last_style_environment: None,
            font_metrics: acacia_ui_text::FontMetricsSource::default(),
            render_mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::canvas::CanvasScaleMode::ConstantPixelSize,
            physical_size_scale: 1.0,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: 1,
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
            clock: ClockId::REAL,
            mount: None,
            geometry_cache: GeometryCache::new(),
            popups: UIPopupLayer::default(),
            generated: generated::GeneratedBoxes::default(),
            parts: parts::PartStyles::default(),
            hovered_node: None,
            hovered_chain: Vec::new(),
            focused_node: None,
            logical_focus: None,
            pending_selections: Vec::new(),
            pending_text_selections: Vec::new(),
            pending_details_toggles: Vec::new(),
            pending_focus: None,
            cue_targets: std::sync::Mutex::new(Vec::new()),
            focus_arrival: std::sync::Mutex::new(None),
            focus_visible: false,
            focus_modality: UIFocusModality::default(),
            focus_scopes: Vec::new(),
            text_fields: HashMap::new(),
            pending_paste: None,
            typed_field: None,
            focused_field_commit: None,
            pending_field_commit: None,
            slider_drag_commit: None,
            last_click: None,
            space_activation: None,
            held_defaults: Vec::new(),
            code_listeners: Default::default(),
            dispatch_queue: Default::default(),
            forgotten_gesture_nodes: Vec::new(),
            drag: DragState::default(),
            scrollbar_grab: None,
            scrollbar_hover: None,
            split_grabs: Vec::new(),
            wheel_boxes: BTreeMap::new(),
            scroll_clock_secs: 0.0,
            tooltip_hover: None,
            input_picker: None,
            file_dialog: None,
            caret_blink: Default::default(),
            compositor_opacity: HashMap::new(),
            semantics: UISemanticTree::default(),
            presentation_revision: 0,
            selectors: select::SelectorCache::default(),
        };
        // An unwritten visibility slot must never expose its element, even
        // on the first frame of a new or replacement mount.
        for binding in &instance.bound_elements {
            if binding.target == acacia_ui_core::CompiledBindingTarget::Property(UIPropertyId::VISIBLE) {
                instance.nodes[binding.element as usize].visible = false;
            }
        }
        let authored_count = instance.node_count() as u32;
        for idx in 0..authored_count {
            instance.refresh_svg_shape_path(idx);
            instance.sync_tooltip_node(idx);
            instance.sync_default_summary(idx);
        }
        crate::systems::controls::radio::initialize(&mut instance);
        crate::systems::controls::select::initialize(&mut instance);
        crate::systems::controls::panels::initialize(&mut instance);
        crate::systems::controls::picker::initialize(&mut instance);
        instance
    }

    /// The document this instance mounted.
    pub fn document(&self) -> &CompiledUIDocument {
        &self.document
    }

    /// The mounted tree: what the author wrote, plus whatever the instance has
    /// projected into it. The authored document itself is never rewritten.
    pub fn dom(&self) -> &DomTree {
        &self.dom
    }

    /// What `control` holds beside its value, when anything has edited it.
    pub fn text_field(&self, control: u32) -> Option<&TextFieldState> {
        self.text_fields.get(&control)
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

    pub fn root(&self) -> u32 {
        self.dom.root
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The style resolved for one node.
    pub fn style(&self, idx: u32) -> &ComputedStyle {
        &self.nodes[idx as usize].computed_style
    }

    /// Measured border-box size before transforms, without traversing ancestors.
    pub fn layout_size(&self, node: u32) -> Option<[f32; 2]> {
        let mounted = self.nodes.get(node as usize)?;
        let layout = self
            .inline_layout
            .node_box(node)
            .or_else(|| mounted.taffy_node.map(|id| self.layout_tree.layout(id)))?;
        Some([layout.width, layout.height])
    }

    pub fn layout_rect(&self, node: u32) -> Option<Rect> {
        crate::systems::coordinates::absolute_layout_rect(self.view(), &self.layout_tree, &self.inline_layout, node)
    }

    /// What this mount means, as of the last refresh.
    pub fn semantics(&self) -> &UISemanticTree {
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
        self.presentation_revision += 1;
        let mut cursor = 0u32;
        while let Some(idx) = self.next_live_index(cursor) {
            self.nodes[idx as usize].dirty.remove(DirtyFlags::SEMANTICS_DIRTY);
            cursor = idx + 1;
        }
        true
    }
}

/// The mounted documents of every canvas in a world.
pub struct UIDocumentStore {
    canvases: BTreeMap<Entity, MountedUIInstance>,
    pub(crate) dispatch_queue: Arc<crate::action_events::dispatch::DispatchQueue>,
    pub(crate) accessibility_ids: crate::systems::accessibility::AccessibilityNodeIds,
}

impl Resource for UIDocumentStore {}

impl UIDocumentStore {
    pub fn new() -> Self {
        Self {
            canvases: BTreeMap::new(),
            dispatch_queue: Default::default(),
            accessibility_ids: crate::systems::accessibility::AccessibilityNodeIds::new(),
        }
    }

    pub fn get(&self, entity: Entity) -> Option<&MountedUIInstance> {
        self.canvases.get(&entity)
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut MountedUIInstance> {
        self.canvases.get_mut(&entity)
    }

    pub fn insert(&mut self, entity: Entity, mut state: MountedUIInstance) {
        state.dispatch_queue = Arc::clone(&self.dispatch_queue);
        self.accessibility_ids.retire_stale_for(entity, &state);
        self.canvases.insert(entity, state);
    }

    pub fn remove(&mut self, entity: Entity) -> Option<MountedUIInstance> {
        self.accessibility_ids.retire_canvas(entity);
        self.canvases.remove(&entity)
    }

    /// Remove a listener by its element and id, dropping its slot.
    pub fn remove_event_listener(
        &mut self,
        registration: acacia_ui_api::UICommandListenerId,
    ) -> Result<bool, acacia_ui_api::UICommandError> {
        let canvas = crate::presentation::element_owner(self, registration.element)?;
        Ok(self
            .canvases
            .get_mut(&canvas)
            .is_some_and(|state| state.remove_event_listener(registration.element, registration.listener)))
    }

    /// Whether `listener` is a slot on `element` of the instance mounted on `canvas`.
    pub fn owns_listener(
        &self,
        canvas: Entity,
        element: acacia_ui_api::UIElementId,
        listener: acacia_ui_api::UIListenerId,
    ) -> bool {
        self.canvases
            .get(&canvas)
            .is_some_and(|state| state.code_listeners.on(element).iter().any(|slot| slot.id == listener))
    }

    /// Remove every listener `owner` owns on every canvas, or only those of
    /// its `instance`, dropping their slots.
    pub fn remove_listeners_of(&mut self, owner: acacia_ui_api::UIListenerHostKind, instance: Option<u64>) {
        for state in self.canvases.values_mut() {
            state.remove_listeners_of(owner, instance);
        }
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.canvases.contains_key(&entity)
    }

    pub fn retain<F: FnMut(&Entity) -> bool>(&mut self, mut f: F) {
        self.canvases.retain(|e, _| f(e));
        self.accessibility_ids.retire_stale(&self.canvases);
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Entity, &MountedUIInstance)> {
        self.canvases.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Entity, &mut MountedUIInstance)> {
        self.canvases.iter_mut()
    }

    pub(crate) fn accessibility_parts_mut(
        &mut self,
    ) -> (
        &BTreeMap<Entity, MountedUIInstance>,
        &mut crate::systems::accessibility::AccessibilityNodeIds,
    ) {
        (&self.canvases, &mut self.accessibility_ids)
    }
}

impl Default for UIDocumentStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/mounted/mod.rs"]
mod tests;

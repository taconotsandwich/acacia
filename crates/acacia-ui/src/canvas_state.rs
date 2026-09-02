use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::Resource;
use acacia_loader::{Bytes, Handle};
use acacia_ui_layout::{LayoutResult, LayoutTree};
use acacia_ui_paint::PaintList;
use acacia_ui_text::{BreakPolicy, Direction, FontStyle, ShapedText};

use acacia_ui_style::{Stylesheet, TextTransform, WhiteSpace};

use crate::css_loader::CascadingStyleSheets;
use crate::document::UIDocument;
use crate::dom::DomTree;
use crate::geometry_cache::GeometryCache;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextMeasureKey {
    /// DOM node index whose text was measured.
    pub node_index: u32,
    /// Candidate wrap width rounded to the nearest pixel.
    pub width_bucket: u32,
    /// Text content used for shaping.
    pub text: String,
    /// Requested CSS font family.
    pub font_family: String,
    /// `f32::to_bits` representation of CSS font size.
    pub font_size_bits: u32,
    /// CSS font weight.
    pub font_weight: u16,
    /// The slant the text was set in, which selects the face it shaped in and
    /// so the advances every line reports.
    pub font_style: FontStyle,
    /// `f32::to_bits` representation of CSS line height multiplier.
    pub line_height_bits: u32,
    /// `f32::to_bits` representation of the resolved CSS `letter-spacing`.
    /// Tracking lands in every cluster's advance, so it changes both the wrap
    /// points and the measured width of the same text at the same width.
    pub letter_spacing_bits: u32,
    /// `f32::to_bits` representation of the resolved CSS `word-spacing`, which
    /// widens the word separators and so moves the same wrap points.
    pub word_spacing_bits: u32,
    /// CSS `white-space`, which decides both how the text was prepared and
    /// whether it wrapped at the bucketed width.
    pub white_space: WhiteSpace,
    /// The case the text was rendered in, which decides the glyphs shaped and
    /// so the width every line reports.
    pub text_transform: TextTransform,
    /// Where the line breaker was allowed to break, which `overflow-wrap` and
    /// `word-break` resolve into. Two declarations that resolve to the same
    /// policy shape identically and share this entry.
    pub breaks: BreakPolicy,
    /// The base direction the text was laid out in, which decides the visual
    /// order of its runs and so the width every line reports.
    pub direction: Direction,
    /// The box width the shape's lines were cut at under `text-overflow:
    /// ellipsis`, rounded like `width_bucket`, or `None` when nothing was cut.
    /// Elision happens after the lines are broken and never changes what the
    /// text measures, so a measured shape and a cut one are two entries.
    pub elide_bucket: Option<u32>,
}

// ---------------------------------------------------------------------------
// UiDocumentAssets: loaded UI documents keyed by AssetId
// ---------------------------------------------------------------------------

pub struct UiDocumentAssets {
    documents: HashMap<AssetId, Arc<UIDocument>>,
}

impl Resource for UiDocumentAssets {}

impl UiDocumentAssets {
    pub fn new() -> Self {
        Self {
            documents: HashMap::new(),
        }
    }

    pub fn insert(&mut self, id: AssetId, doc: UIDocument) {
        self.documents.insert(id, Arc::new(doc));
    }

    pub fn get(&self, id: AssetId) -> Option<&Arc<UIDocument>> {
        self.documents.get(&id)
    }
}

impl Default for UiDocumentAssets {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// UiFontAssets: packaged font files keyed by AssetId
// ---------------------------------------------------------------------------

pub struct UiFontAssets {
    pub handles: HashMap<AssetId, Handle<Bytes>>,
    pub registered: HashMap<AssetId, bool>,
    pub catalog_scanned: bool,
}

impl Resource for UiFontAssets {}

impl UiFontAssets {
    pub fn new() -> Self {
        Self {
            handles: HashMap::new(),
            registered: HashMap::new(),
            catalog_scanned: false,
        }
    }
}

impl Default for UiFontAssets {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiTextComposition {
    pub(crate) control: u32,
    pub(crate) anchor: usize,
    pub(crate) preedit: String,
    pub(crate) selection: Option<(usize, usize)>,
}

impl UiTextComposition {
    pub(crate) fn display_text(&self, committed: &str) -> String {
        let mut display = committed.to_owned();
        display.insert_str(self.anchor, &self.preedit);
        display
    }

    pub(crate) fn display_caret(&self) -> usize {
        self.anchor + self.selection.map_or(self.preedit.len(), |(_, end)| end)
    }

    pub(crate) fn display_range(&self) -> std::ops::Range<usize> {
        self.anchor..self.anchor + self.preedit.len()
    }
}

pub struct UICanvasState {
    pub dom: DomTree,
    pub layout_tree: LayoutTree,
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
    /// text/font inputs that affect shaping. A width bucket is the candidate
    /// width rounded to the nearest pixel (see `width_bucket` in
    /// `systems.rs`). Repeated measure probes with identical text/font/wrap
    /// inputs reuse the cached shape instead of re-shaping.
    pub measure_cache: HashMap<TextMeasureKey, ShapedText>,
    /// Anonymous inline-formatting contexts and their per-DOM-node fragments.
    /// The authored DOM remains immutable; this is derived layout state only.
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
    /// Requested `CascadingStyleSheets` handles awaiting load. Polled each frame;
    /// loaded handles stay retained so an asset reload can replace the cloned
    /// stylesheet already mounted in `stylesheets`.
    pub css_handles: Vec<Handle<CascadingStyleSheets>>,
    /// Stable authored-link slot for each requested external asset.
    pub css_asset_orders: HashMap<AssetId, usize>,
    /// Loaded external sheets in authored `<link>` order. Empty slots let a
    /// later link finish first without changing its eventual cascade order.
    pub external_stylesheets: Vec<Option<Stylesheet>>,
    pub needs_full_rebuild: bool,
    pub last_layout_size: Option<[f32; 2]>,
    /// Viewport the styles were last resolved against, so a canvas that is
    /// drawn at a new size reads its viewport-relative lengths again.
    pub last_style_viewport: Option<acacia_ui_style::Viewport>,
    pub render_mode: crate::canvas::RenderMode,
    pub scale_mode: crate::canvas::CanvasScaleMode,
    pub target_window: acacia_window::WindowId,
    pub sort_order: i32,
    /// Camera entity for `ScreenSpaceCamera` mode. Required for screen-space
    /// camera canvases; overlay and world-space canvases ignore it.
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
    /// Per-node geometry cache for incremental paint updates.
    pub geometry_cache: GeometryCache,
    pub hovered_node: Option<u32>,
    pub pressed_node: Option<u32>,
    /// DOM node index of the control that currently holds keyboard focus (a
    /// focused `<input>`), or `None`. This is *runtime* state -- like a
    /// transform, it lives only on the in-memory canvas instance and is never
    /// written back to the authored `.html`. It mirrors onto the focused node's
    /// `PseudoState::FOCUS` so the selector engine keeps resolving `:focus`, and
    /// a canvas reload rebuilds the DOM from the authored document, resetting
    /// focus to none.
    pub focused_node: Option<u32>,
    /// Caret position within the focused input's text as a UTF-8 byte position.
    /// It always rests on an extended-grapheme boundary. Only meaningful while
    /// `focused_node` is `Some`. Runtime-only, reset on reload.
    pub caret: usize,
    /// Uncommitted IME display state for the focused text input. This is kept
    /// outside the DOM so preedit text never becomes the input's value.
    pub(crate) text_composition: Option<UiTextComposition>,
    /// Compositor-promoted opacity overrides, keyed by DOM node index.
    ///
    /// When a node has an active opacity transition it is promoted to a
    /// compositor layer: its geometry is cached at the pre-transition opacity
    /// and each frame the cached instances are replayed with the alpha channel
    /// multiplied by this value, avoiding style resolution, layout, and
    /// tessellation.
    pub compositor_opacity: HashMap<u32, f32>,
}

impl UICanvasState {
    pub fn layout_rect(&self, node: u32) -> Option<LayoutResult> {
        crate::systems::coordinates::absolute_layout_rect(
            &self.dom,
            &self.layout_tree,
            &self.inline_layout,
            node,
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct InlineContextState {
    pub(crate) taffy_node: taffy::NodeId,
    pub(crate) height: f32,
    pub(crate) intrinsic_size: [f32; 2],
}

#[derive(Default)]
pub struct InlineLayoutState {
    pub(crate) contexts: HashMap<u32, InlineContextState>,
    pub(crate) managed_by: HashMap<u32, u32>,
    pub(crate) box_owner: HashMap<u32, u32>,
    pub(crate) node_boxes: HashMap<u32, LayoutResult>,
    pub(crate) fragments: HashMap<u32, Vec<LayoutResult>>,
}

impl InlineLayoutState {
    pub fn fragments(&self, node: u32) -> &[LayoutResult] {
        self.fragments.get(&node).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn node_box(&self, node: u32) -> Option<LayoutResult> {
        self.node_boxes.get(&node).copied()
    }

    pub(crate) fn context_root(&self, node: u32) -> Option<u32> {
        self.managed_by.get(&node).copied()
    }

    pub(crate) fn manages(&self, node: u32) -> bool {
        self.managed_by.contains_key(&node)
    }
}

pub struct UiDocumentStore {
    canvases: BTreeMap<Entity, UICanvasState>,
}

impl Resource for UiDocumentStore {}

impl UiDocumentStore {
    pub fn new() -> Self {
        Self {
            canvases: BTreeMap::new(),
        }
    }

    pub fn get(&self, entity: Entity) -> Option<&UICanvasState> {
        self.canvases.get(&entity)
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut UICanvasState> {
        self.canvases.get_mut(&entity)
    }

    pub fn insert(&mut self, entity: Entity, state: UICanvasState) {
        self.canvases.insert(entity, state);
    }

    pub fn remove(&mut self, entity: Entity) -> Option<UICanvasState> {
        self.canvases.remove(&entity)
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.canvases.contains_key(&entity)
    }

    pub fn retain<F: FnMut(&Entity) -> bool>(&mut self, mut f: F) {
        self.canvases.retain(|e, _| f(e));
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Entity, &UICanvasState)> {
        self.canvases.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Entity, &mut UICanvasState)> {
        self.canvases.iter_mut()
    }
}

impl Default for UiDocumentStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Editor-only debug overlay: a single outline rectangle the UI paint path
/// draws on top of the mounted canvas content, expressed in canvas layout space
/// so it inherits the canvas's per-mode transform in every render mode.
///
/// The runtime never inserts this resource and shipped games never see it. The
/// editor shell inserts it into its in-process UI-document preview world to
/// outline the element selected in the Asset Structure outline. There is
/// deliberately no runtime concept of a "selected element": the shell owns
/// selection and submits only a plain rect, colour, and thickness here.
#[derive(Debug, Clone, Copy, Default)]
pub struct UiDebugHighlight {
    /// Absolute canvas-layout-space rect `[x, y, width, height]` to outline, or
    /// `None` to draw nothing -- selection cleared, or the id resolved to no live
    /// element this frame (e.g. a document edit removed it).
    pub rect: Option<[f32; 4]>,
    /// Outline colour as straight sRGB-normalized RGBA, matching the CSS colour
    /// convention the rest of the UI paint path stores colours in.
    pub color: [f32; 4],
    /// Outline thickness, in layout pixels.
    pub thickness: f32,
}

impl Resource for UiDebugHighlight {}

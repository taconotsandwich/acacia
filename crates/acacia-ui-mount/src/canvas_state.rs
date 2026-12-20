use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_core::Rect;
use acacia_ecs::Resource;
use acacia_loader::Handle;
use acacia_text::{BreakPolicy, Font};
use acacia_text::{Direction, FontStyle, TextAlign, TextTransform, UnicodeBidi, WhiteSpace};
use acacia_ui_style::{ComputedStyle, PseudoElement, TextFitMethod};

use acacia_ui_core::CompiledUIDocument;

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
    /// The content language the text was prepared in, which tailors the case
    /// `text-transform` maps it to.
    pub language: Option<Arc<str>>,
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
    /// The `text-fit` method, consistency flag, and `f32::to_bits` of its
    /// percentage limit, or `None` when the text shaped at its `font-size`. A
    /// fitted size is picked against the box width, which `width_bucket` then
    /// holds even for text that shapes unbounded.
    pub text_fit: Option<(TextFitMethod, bool, Option<u32>)>,
    /// CSS `unicode-bidi` shaping override/isolate mode.
    pub unicode_bidi: UnicodeBidi,
    /// Resolved CSS `text-align` (`justify` affects inter-word glyph layout).
    pub text_align: TextAlign,
    /// CSS `text-indent` evaluated at widths 0 and 100 (`(px, pct/calc)` fingerprint).
    pub text_indent_bits: [u32; 2],
    /// Resolved CSS `text-underline-offset` in pixels (`None` for `auto`).
    pub text_underline_offset_bits: Option<u32>,
    /// The runs of a field's displayed text a script put a class on, by source
    /// bytes, with the weight each shapes in. Their colour and decoration are
    /// drawn rather than shaped, so they are not part of the key.
    pub range_weights: Vec<(std::ops::Range<usize>, Option<u16>)>,
}

// ---------------------------------------------------------------------------
// UIDocumentAssets: loaded UI documents keyed by AssetId
// ---------------------------------------------------------------------------

pub struct UIDocumentAssets {
    documents: HashMap<AssetId, Arc<CompiledUIDocument>>,
}

impl Resource for UIDocumentAssets {}

impl UIDocumentAssets {
    pub fn new() -> Self {
        Self {
            documents: HashMap::new(),
        }
    }

    pub fn insert(&mut self, id: AssetId, doc: CompiledUIDocument) {
        self.documents.insert(id, Arc::new(doc));
    }

    pub fn get(&self, id: AssetId) -> Option<&Arc<CompiledUIDocument>> {
        self.documents.get(&id)
    }

    pub fn remove(&mut self, id: AssetId) -> Option<Arc<CompiledUIDocument>> {
        self.documents.remove(&id)
    }
}

impl Default for UIDocumentAssets {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// UIFontAssets: packaged font files keyed by AssetId
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FontFaceLoadKey {
    pub family: String,
    pub src: String,
    pub weight: u16,
    pub style: FontStyle,
}

#[derive(Clone)]
pub struct FontFaceLoad {
    pub handle: Handle<Font>,
    pub registered: bool,
}

pub struct UIFontAssets {
    pub handles: HashMap<AssetId, Handle<Font>>,
    pub registered: HashMap<AssetId, bool>,
    pub font_faces: HashMap<FontFaceLoadKey, FontFaceLoad>,
    pub catalog_scanned: bool,
    pub last_font_revision: u64,
}

impl Resource for UIFontAssets {}

impl UIFontAssets {
    pub fn new() -> Self {
        Self {
            handles: HashMap::new(),
            registered: HashMap::new(),
            font_faces: HashMap::new(),
            catalog_scanned: false,
            last_font_revision: 0,
        }
    }
}

impl Default for UIFontAssets {
    fn default() -> Self {
        Self::new()
    }
}

/// A clipboard read one field is waiting for.
///
/// The request is remembered with the control that asked, so an answer that
/// arrives after focus moved on lands nowhere rather than in whatever field is
/// focused when it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIPendingPaste {
    pub control: u32,
    pub request: acacia_window::WindowClipboardRequestId,
}

/// An anonymous box whose lines hold a run of inline content: the layout
/// sizes it and asks for its lines (`acacia_ui_layout::InlineLayoutDelegate`).
#[derive(Clone, Copy, Debug)]
pub struct InlineContextState {
    pub taffy_node: taffy::NodeId,
    pub(crate) input_revision: u64,
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BlockChildSlot {
    Node(u32),
    InlineRun(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct SplitBlockRuns {
    pub(crate) slots: Vec<BlockChildSlot>,
    pub(crate) run_children: Vec<Vec<u32>>,
    pub(crate) box_runs: HashMap<u32, usize>,
    pub(crate) extra_contexts: Vec<InlineContextState>,
}

#[derive(Default)]
pub struct InlineLayoutState {
    pub contexts: HashMap<u32, InlineContextState>,
    pub(crate) retired_contexts: HashMap<u32, InlineContextState>,
    pub(crate) splits: HashMap<u32, SplitBlockRuns>,
    pub(crate) retired_splits: HashMap<u32, Vec<InlineContextState>>,
    pub(crate) inline_pseudos: HashMap<(u32, PseudoElement), ComputedStyle>,
    pub(crate) pending_contents_structure: bool,
    pub order: Vec<u32>,
    pub(crate) pending_order: HashSet<u32>,
    pub(crate) managed_by: HashMap<u32, u32>,
    pub(crate) box_owner: HashMap<u32, u32>,
    /// The box of each element whose layout node hangs off an anonymous box,
    /// an inline context's or an anonymous table's, relative to the element
    /// it is a child of.
    pub(crate) node_boxes: HashMap<u32, Rect>,
    pub fragments: HashMap<u32, Vec<Rect>>,
    /// The per-line border boxes of the inline box each `::before` or
    /// `::after` laid out in its owner's lines forms, relative to the box of
    /// the owner, or to the context root's own box when it is the owner.
    pub(crate) generated_fragments: HashMap<(u32, PseudoElement), Vec<Rect>>,
    /// What each context was last formatted into, kept until something it
    /// was formatted from moves.
    pub(crate) formatted: crate::systems::inline_layout::FormatCache,
    pub(crate) installed: HashMap<(u32, usize), crate::systems::inline_layout::InstalledContext>,
    /// The contexts whose content changed since the layout last asked them
    /// for their lines.
    pub(crate) relayout: HashSet<u32>,
}

impl InlineLayoutState {
    pub(crate) fn run_count(&self, root: u32) -> usize {
        self.splits.get(&root).map_or(1, |split| split.run_children.len())
    }

    pub(crate) fn context_at(&self, root: u32, run_index: usize) -> &InlineContextState {
        if run_index == 0 {
            &self.contexts[&root]
        } else {
            &self.splits[&root].extra_contexts[run_index - 1]
        }
    }

    /// Which of `root`'s runs lays out its lines in `taffy_node`.
    pub(crate) fn run_of(&self, root: u32, taffy_node: taffy::NodeId) -> Option<usize> {
        if self.contexts.get(&root)?.taffy_node == taffy_node {
            return Some(0);
        }
        let split = self.splits.get(&root)?;
        let extra = split
            .extra_contexts
            .iter()
            .position(|context| context.taffy_node == taffy_node)?;
        Some(extra + 1)
    }

    pub fn fragments(&self, node: u32) -> &[Rect] {
        self.fragments.get(&node).map_or(&[], Vec::as_slice)
    }

    /// The per-line border boxes, in line order, of the inline box the
    /// `slot` generated content of `owner` forms in `owner`'s lines; empty
    /// when the content is not laid out as part of those lines.
    pub fn generated_fragments(&self, owner: u32, slot: PseudoElement) -> &[Rect] {
        self.generated_fragments.get(&(owner, slot)).map_or(&[], Vec::as_slice)
    }

    /// The computed style of the `slot` generated content of `owner` when it
    /// is laid out as an inline box in `owner`'s lines.
    pub fn inline_pseudo_style(&self, owner: u32, slot: PseudoElement) -> Option<&ComputedStyle> {
        self.inline_pseudos.get(&(owner, slot))
    }

    pub(crate) fn node_box(&self, node: u32) -> Option<Rect> {
        self.node_boxes.get(&node).copied()
    }

    pub(crate) fn context_root(&self, node: u32) -> Option<u32> {
        self.managed_by.get(&node).copied()
    }

    pub fn manages(&self, node: u32) -> bool {
        self.managed_by.contains_key(&node)
    }

    /// Whether the boxes at `node` are this formatter's rather than the
    /// document's: it is the root of an inline formatting context, whose
    /// children hang off an anonymous context box, or it sits inside one and
    /// contributes fragments rather than a box.
    ///
    /// Whatever answers `true` here has no place among its owner's layout
    /// children for anything else to be put into, which is why nothing else
    /// puts a box there.
    pub fn formats(&self, node: u32) -> bool {
        self.contexts.contains_key(&node) || self.manages(node)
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
pub struct UIDebugHighlight {
    /// Absolute canvas-layout-space rect `[x, y, width, height]` to outline, or
    /// `None` to draw nothing -- selection cleared, or the id resolved to no live
    /// element this frame (e.g. a document edit removed it).
    pub rect: Option<[f32; 4]>,
    /// Outline colour as straight sRGB-normalized RGBA, matching the CSS colour
    /// convention the rest of the UI paint path stores colours in.
    pub color: acacia_core::Color,
    /// Outline thickness, in layout pixels.
    pub thickness: f32,
}

impl Resource for UIDebugHighlight {}

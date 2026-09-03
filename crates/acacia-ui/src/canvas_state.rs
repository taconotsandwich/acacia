use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_ecs::Resource;
use acacia_loader::{Bytes, Handle};
use acacia_ui_layout::LayoutResult;
use acacia_ui_text::{BreakPolicy, Direction, FontStyle};

use acacia_ui_style::{TextTransform, WhiteSpace};

use crate::document::UIDocument;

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

/// A clipboard read one field is waiting for.
///
/// The request is remembered with the control that asked, so an answer that
/// arrives after focus moved on lands nowhere rather than in whatever field is
/// focused when it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UiPendingPaste {
    pub(crate) control: u32,
    pub(crate) request: acacia_window::WindowClipboardRequestId,
}

/// The uncommitted preedit a control is showing, and the range the input method
/// has selected inside it.
///
/// Where the preedit stands is not kept here. It stands in place of what the
/// field has selected, and that is the field's own selection: composing is one
/// act of typing into a range, so it displays over exactly the text it will
/// replace when it commits. Nothing here is in the control's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiTextComposition {
    pub(crate) control: u32,
    pub(crate) preedit: String,
    pub(crate) selection: Option<(usize, usize)>,
}

impl UiTextComposition {
    /// The control's committed text with the preedit standing in for
    /// `replaced`, which is the range the field has selected.
    pub(crate) fn display_text(&self, committed: &str, replaced: std::ops::Range<usize>) -> String {
        let (start, end) = Self::bounds(committed, replaced);
        let mut display = String::with_capacity(committed.len() + self.preedit.len());
        display.push_str(&committed[..start]);
        display.push_str(&self.preedit);
        display.push_str(&committed[end..]);
        display
    }

    /// Where the caret stands in the displayed text: inside the preedit where
    /// the input method put it, and at its end while it has put it nowhere.
    pub(crate) fn display_caret(&self, start: usize) -> usize {
        start + self.selection.map_or(self.preedit.len(), |(_, end)| end)
    }

    /// The preedit's own bytes in the displayed text, which is what the field
    /// underlines to show that they are not committed.
    pub(crate) fn display_range(&self, start: usize) -> std::ops::Range<usize> {
        start..start + self.preedit.len()
    }

    /// The clause the input method has selected inside its preedit, in the
    /// displayed text's coordinates, or `None` while it has selected nothing.
    pub(crate) fn display_clause(&self, start: usize) -> Option<std::ops::Range<usize>> {
        let (from, to) = self.selection?;
        (from < to).then(|| start + from..start + to)
    }

    /// `replaced` moved onto grapheme boundaries of the text it indexes, so a
    /// value that changed under an open composition cannot split a character.
    fn bounds(committed: &str, replaced: std::ops::Range<usize>) -> (usize, usize) {
        let start = acacia_ui_controls::clamp_grapheme_boundary(committed, replaced.start);
        let end = acacia_ui_controls::clamp_grapheme_boundary(committed, replaced.end.max(start));
        (start, end)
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

    /// Whether the boxes at `node` are this formatter's rather than the
    /// document's: it is the root of an inline formatting context, whose
    /// children hang off an anonymous context box, or it sits inside one and
    /// contributes fragments rather than a box.
    ///
    /// Whatever answers `true` here has no place among its owner's layout
    /// children for anything else to be put into, which is why nothing else
    /// puts a box there.
    pub(crate) fn formats(&self, node: u32) -> bool {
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

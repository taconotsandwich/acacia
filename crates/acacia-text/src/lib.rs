#![forbid(unsafe_code)]

pub mod atlas;
pub mod decoration;
pub mod direction;
pub mod edit;
mod editing;
pub mod ellipsis;
pub mod engine;
pub mod error;
mod font_asset;
pub mod font_metrics;
pub mod font_system;
pub mod line_break;
pub mod preparation;
pub mod prepared_text;
pub mod shaped_text;
pub mod shaper;
mod shaper_flow;
pub mod shelf_packer;
mod source_spans;
pub mod style;
mod synthesis;
mod text_ranges;
mod transform;

pub use atlas::{
    AtlasRegion, GlyphAtlas, GlyphFallback, GlyphKey, GlyphRasterMode, glyph_atlas_frame_end_system,
    populate_glyph_atlas, refresh_glyph_uvs,
};
pub use decoration::DecorationRun;
pub use edit::{CaretRect, TextAffinity, TextHit};
pub use editing::{
    ClipboardAction, ClipboardEdit, HistoryStep, TEXT_UNDO_DEPTH, TextComposition, TextEditHistory, TextEditKeys,
    TextEditKind, TextEditSnapshot, TextFieldChange, TextFieldOp, TextFieldPolicy, TextFieldState, TextInputFilter,
    TextSelection, accepted_paste, apply_clipboard_action, apply_text_edit, clamp_grapheme_boundary, mask_text,
    masked_offset, numeric_draft, placeholder_display, unmasked_offset,
};
pub use ellipsis::LineOverflow;
pub use error::TextError;
pub use font_asset::{Font, FontLoader};
pub use font_metrics::{FontMetrics, FontMetricsSource, FontUnitMetrics};
pub use font_system::FontSystem;
pub use line_break::{BreakPolicy, LineBreaks};
pub use preparation::{InlineFragment, InlinePreparation, prepare_inline_fragments};
pub use prepared_text::{PreparedRun, PreparedText};
pub use shaped_text::{GlyphQuad, ShapedGlyph, ShapedLine, ShapedText, centered_origin_pixels};
pub use shaper::{RichShapingOptions, RichSpan, ShapingSpan, TextAttributes, TextShaper};
pub use shelf_packer::ShelfPacker;
pub use style::{
    Direction, FontStyle, OverflowWrap, RangeClass, TextAlign, TextDecorationLine, TextDecorationStyle,
    TextDecorationThickness, TextTransform, UnicodeBidi, WhiteSpace, WordBreak,
};
pub use text_ranges::ClassedRange;

/// Script-facing API re-exports.
pub mod script {
    pub use crate::{Font, GlyphRasterMode};
}

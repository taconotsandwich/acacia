pub mod atlas;
pub mod error;
pub mod font_system;
pub mod preparation;
pub mod prepared_text;
pub mod shaped_text;
pub mod shaper;
pub mod shelf_packer;
mod source_spans;

pub use atlas::{AtlasRegion, GlyphAtlas, GlyphFallback, GlyphKey};
pub use error::TextError;
pub use font_system::FontSystem;
pub use preparation::{prepare_inline_fragments, InlineFragment, InlinePreparation};
pub use prepared_text::{PreparedRun, PreparedText};
pub use shaped_text::{ShapedGlyph, ShapedLine, ShapedText};
pub use shaper::{ShapingSpan, TextAttributes, TextShaper};
pub use shelf_packer::ShelfPacker;

pub mod atlas;
mod editing;
pub mod error;

pub use editing::{apply_text_edit, clamp_grapheme_boundary, TextEditKeys};
pub mod font_system;
pub mod shaped_text;
pub mod shaper;
pub mod shelf_packer;

pub use atlas::{AtlasRegion, GlyphAtlas, GlyphFallback, GlyphKey};
pub use error::TextError;
pub use font_system::FontSystem;
pub use shaped_text::{ShapedGlyph, ShapedLine, ShapedText};
pub use shaper::{ShapingSpan, TextShaper};
pub use shelf_packer::ShelfPacker;

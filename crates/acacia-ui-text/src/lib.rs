pub mod atlas;
pub mod error;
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

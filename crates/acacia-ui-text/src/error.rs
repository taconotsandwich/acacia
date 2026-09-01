use thiserror::Error;

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum TextError {
    #[error("glyph atlas is full ({width}x{height})")]
    AtlasFull { width: u32, height: u32 },

    #[error("failed to rasterize glyph {glyph_id} from font {font_id:?}")]
    RasterizeFailed {
        glyph_id: u16,
        font_id: cosmic_text::fontdb::ID,
    },

    #[error("atlas resize would exceed maximum dimension {max}")]
    AtlasResizeExceeded { max: u32 },
}

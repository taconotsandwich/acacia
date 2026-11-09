#![forbid(unsafe_code)]

mod composite;
mod document;
mod emit;
mod error;
mod external;
mod importer;
mod reader;
mod settings;

pub use document::{
    AsepriteDocument, AsepriteFrame, AsepriteHeader, BlendMode, Cel, CelContent, CelPreciseBounds,
    ColorMode, ColorProfile, ExternalFile, ExternalFileKind, ExternalTilesetLink, Grid, Layer,
    LayerKind, PaletteEntry, PixelEncoding, PixelImage, PixelRatio, PropertyMap, PropertyValue,
    Slice, SliceKey, Tag, TagDirection, TilemapCel, TilemapCell, Tileset, UserData,
};
pub use error::AsepriteError;
pub use importer::{ASEPRITE_IMPORTER_ALGORITHM, AsepriteImporter};
pub use reader::decode_document;
pub use settings::{
    AsepriteImportSettings, TextureColorSpace, TextureFilter, TextureWrap,
    aseprite_import_settings_schema,
};

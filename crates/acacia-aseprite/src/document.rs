use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsepriteDocument {
    pub header: AsepriteHeader,
    pub layers: Vec<Layer>,
    pub frames: Vec<AsepriteFrame>,
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
    pub tilesets: Vec<Tileset>,
    pub external_files: Vec<ExternalFile>,
    pub user_data: UserData,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsepriteHeader {
    pub width: u32,
    pub height: u32,
    pub color_mode: ColorMode,
    pub transparent_palette_index: u8,
    pub pixel_ratio: PixelRatio,
    pub grid: Grid,
    pub color_profile: ColorProfile,
    pub separate_group_compositing: bool,
    pub layer_uuids: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMode {
    Indexed,
    Grayscale,
    Rgba,
}

impl ColorMode {
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Indexed => 1,
            Self::Grayscale => 2,
            Self::Rgba => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelRatio {
    pub width: u8,
    pub height: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grid {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColorProfile {
    None,
    Srgb {
        fixed_gamma: Option<f32>,
    },
    Icc {
        fixed_gamma: Option<f32>,
        data: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsepriteFrame {
    pub duration_ms: u16,
    pub cels: Vec<Cel>,
    pub palette: Vec<PaletteEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteEntry {
    pub rgba: [u8; 4],
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub visible: bool,
    pub editable: bool,
    pub movement_locked: bool,
    pub background: bool,
    pub prefer_linked_cels: bool,
    pub collapsed: bool,
    pub reference: bool,
    pub child_level: u16,
    pub blend_mode: BlendMode,
    pub opacity: u8,
    pub name: String,
    pub kind: LayerKind,
    pub uuid: Option<[u8; 16]>,
    pub user_data: UserData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayerKind {
    Image,
    Group,
    Tilemap { tileset_id: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Addition,
    Subtract,
    Divide,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cel {
    pub layer_index: u16,
    pub x: i16,
    pub y: i16,
    pub opacity: u8,
    pub z_index: i16,
    pub precise_bounds: Option<CelPreciseBounds>,
    pub content: CelContent,
    pub user_data: UserData,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CelPreciseBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CelContent {
    Image(PixelImage),
    Linked { frame_index: u16 },
    Tilemap(TilemapCel),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelImage {
    pub width: u32,
    pub height: u32,
    pub encoding: PixelEncoding,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PixelEncoding {
    Document,
    Srgb,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TilemapCel {
    pub width: u32,
    pub height: u32,
    pub bits_per_tile: u16,
    pub tile_id_mask: u32,
    pub flip_x_mask: u32,
    pub flip_y_mask: u32,
    pub diagonal_flip_mask: u32,
    pub cells: Vec<TilemapCell>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TilemapCell {
    pub tile_id: u32,
    pub flip_x: bool,
    pub flip_y: bool,
    pub diagonal_flip: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tag {
    pub from_frame: u16,
    pub to_frame: u16,
    pub direction: TagDirection,
    pub repeat_count: u16,
    pub name: String,
    pub user_data: UserData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TagDirection {
    Forward,
    Reverse,
    PingPong,
    PingPongReverse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    pub name: String,
    pub keys: Vec<SliceKey>,
    pub user_data: UserData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceKey {
    pub frame: u32,
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub center: Option<[i32; 4]>,
    pub pivot: Option<[i32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tileset {
    pub id: u32,
    pub empty_tile_is_zero: bool,
    pub auto_match_x_flip: bool,
    pub auto_match_y_flip: bool,
    pub auto_match_diagonal_flip: bool,
    pub tile_count: u32,
    pub tile_width: u16,
    pub tile_height: u16,
    pub base_index: i16,
    pub name: String,
    pub external: Option<ExternalTilesetLink>,
    pub image: Option<PixelImage>,
    pub user_data: UserData,
    pub tile_user_data: Vec<UserData>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalTilesetLink {
    pub external_file_id: u32,
    pub tileset_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalFile {
    pub id: u32,
    pub kind: ExternalFileKind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExternalFileKind {
    Palette,
    Tileset,
    PropertyExtension,
    TileManagementExtension,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UserData {
    pub text: Option<String>,
    pub color: Option<[u8; 4]>,
    pub property_maps: BTreeMap<u32, PropertyMap>,
}

pub type PropertyMap = BTreeMap<String, PropertyValue>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PropertyValue {
    Bool(bool),
    I8(i8),
    U8(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    Fixed(i32),
    F32(f32),
    F64(f64),
    String(String),
    Point([i32; 2]),
    Size([i32; 2]),
    Rect([i32; 4]),
    Vector(Vec<PropertyValue>),
    Map(PropertyMap),
    Uuid([u8; 16]),
}

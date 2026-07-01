/// Pure parser for Tiled map editor `.tmx` (XML) and `.tmj` (JSON) formats.
///
/// Produces an in-memory [`TiledMap`] AST. No asset emission, no `.node`
/// writing, no import-pipeline integration — that lives in Commit 5 (emitter).
///
/// Group layers and image layers are unsupported in this commit:
/// - Image layers: returns [`TiledParseError::Unsupported`] with `"imagelayer"`.
/// - Group layers: returns [`TiledParseError::Unsupported`] with `"group"`.
use std::collections::BTreeMap;

// ─── Public AST types ────────────────────────────────────────────────────────

/// The in-memory representation of a parsed Tiled map (`.tmx` or `.tmj`).
#[derive(Debug, Clone, PartialEq)]
pub struct TiledMap {
    pub version: String,
    pub orientation: Orientation,
    pub render_order: RenderOrder,
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub infinite: bool,
    pub tilesets: Vec<TilesetRef>,
    pub layers: Vec<Layer>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Orthogonal,
    Isometric,
    Staggered,
    Hexagonal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderOrder {
    RightDown,
    RightUp,
    LeftDown,
    LeftUp,
}

/// A tileset can be external (referenced by file path) or embedded inline.
#[derive(Debug, Clone, PartialEq)]
pub enum TilesetRef {
    External {
        first_gid: u32,
        source: String,
    },
    Embedded {
        first_gid: u32,
        tileset: EmbeddedTileset,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedTileset {
    pub name: String,
    pub tile_width: u32,
    pub tile_height: u32,
    pub tile_count: u32,
    pub columns: u32,
    pub image: TilesetImage,
    pub tiles: Vec<TileDef>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TilesetImage {
    pub source: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileDef {
    pub id: u32,
    pub class: Option<String>,
    /// Per-tile collision shapes from Tiled's `<objectgroup>`.
    pub collision: Vec<TiledObject>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Layer {
    Tile(TileLayer),
    Object(ObjectLayer),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileLayer {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub offset_x: f64,
    pub offset_y: f64,
    pub opacity: f64,
    pub visible: bool,
    /// Row-major tile gids (`0` = empty). Flip bits (high bits 28–31) are
    /// preserved as-is; consumers strip them if not needed.
    pub data: Vec<u32>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectLayer {
    pub id: u32,
    pub name: String,
    pub offset_x: f64,
    pub offset_y: f64,
    pub opacity: f64,
    pub visible: bool,
    pub objects: Vec<TiledObject>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TiledObject {
    pub id: u32,
    pub name: String,
    pub class: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
    pub visible: bool,
    pub shape: ObjectShape,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectShape {
    Rectangle,
    Ellipse,
    Point,
    Polygon { points: Vec<[f64; 2]> },
    Polyline { points: Vec<[f64; 2]> },
    Tile { gid: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PropertyValue {
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    File(String),
    Color(String),
    Object(u32),
}

// ─── Error type ──────────────────────────────────────────────────────────────

#[derive(Debug, thiserror::Error)]
pub enum TiledParseError {
    #[error("unknown or empty Tiled map format")]
    UnknownFormat,
    #[error("XML parse error: {0}")]
    Xml(String),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("zlib/gzip decode error: {0}")]
    Compression(String),
    #[error("zstd decode error: {0}")]
    Zstd(String),
    #[error("unsupported feature: {0}")]
    Unsupported(String),
    #[error("invalid value for {field}: {value}")]
    InvalidValue { field: String, value: String },
    #[error("tile layer data length mismatch: width*height = {expected}, got {actual}")]
    TileDataLength { expected: usize, actual: usize },
    #[error("missing required field: {0}")]
    MissingField(String),
}

impl From<quick_xml::Error> for TiledParseError {
    fn from(err: quick_xml::Error) -> Self {
        TiledParseError::Xml(err.to_string())
    }
}

impl From<quick_xml::events::attributes::AttrError> for TiledParseError {
    fn from(err: quick_xml::events::attributes::AttrError) -> Self {
        TiledParseError::Xml(err.to_string())
    }
}

// ─── Public entry points ─────────────────────────────────────────────────────

/// Detect format by content and dispatch. TMJ starts with `{` (possibly after
/// whitespace); TMX starts with `<` or `<?xml`. Anything else returns
/// [`TiledParseError::UnknownFormat`].
pub fn from_str(s: &str) -> Result<TiledMap, TiledParseError> {
    let trimmed = s.trim_start();
    if trimmed.starts_with('{') {
        from_tmj_str(s)
    } else if trimmed.starts_with('<') {
        from_tmx_str(s)
    } else {
        Err(TiledParseError::UnknownFormat)
    }
}

/// Parse a Tiled JSON map (`.tmj`).
pub fn from_tmj_str(json: &str) -> Result<TiledMap, TiledParseError> {
    tmj::parse_tmj_str(json)
}

/// Parse a Tiled XML map (`.tmx`).
pub fn from_tmx_str(xml: &str) -> Result<TiledMap, TiledParseError> {
    tmx::parse_tmx_map(xml)
}

mod common;
mod tmj;
mod tmx;

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    // A 4×4 tile map where the border is filled (gid=1) and interior is empty (gid=0).
    // Row-major: [1,1,1,1, 1,0,0,1, 1,0,0,1, 1,1,1,1]
    const BORDER_DATA: [u32; 16] = [1, 1, 1, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 1, 1, 1];

    const TMJ_MINIMAL_CSV: &str = r#"{
        "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4,
        "height": 4,
        "tilewidth": 16,
        "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [
            {
                "type": "tilelayer",
                "id": 1,
                "name": "Ground",
                "width": 4,
                "height": 4,
                "opacity": 1.0,
                "visible": true,
                "data": [1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1]
            }
        ]
    }"#;

    const TMX_MINIMAL_CSV: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Ground" width="4" height="4">
        <data encoding="csv">1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1</data>
    </layer>
</map>"#;

    fn make_base64_zlib() -> String {
        let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, &bytes).unwrap();
        let compressed = encoder.finish().unwrap();
        base64::engine::general_purpose::STANDARD.encode(&compressed)
    }

    fn make_base64_gzip() -> String {
        let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, &bytes).unwrap();
        let compressed = encoder.finish().unwrap();
        base64::engine::general_purpose::STANDARD.encode(&compressed)
    }

    fn make_base64_zstd() -> String {
        let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
        let compressed = zstd::stream::encode_all(bytes.as_slice(), 0).unwrap();
        base64::engine::general_purpose::STANDARD.encode(&compressed)
    }

    fn make_base64_raw() -> String {
        let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    }

    #[test]
    fn tmj_minimal_csv_tile_layer() {
        let map = from_tmj_str(TMJ_MINIMAL_CSV).unwrap();
        assert_eq!(map.width, 4);
        assert_eq!(map.height, 4);
        assert_eq!(map.tile_width, 16);
        assert_eq!(map.tile_height, 16);
        assert_eq!(map.layers.len(), 1);
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(layer.name, "Ground");
        assert_eq!(layer.data, BORDER_DATA.to_vec());
    }

    #[test]
    fn tmx_minimal_csv_tile_layer() {
        let map = from_tmx_str(TMX_MINIMAL_CSV).unwrap();
        assert_eq!(map.width, 4);
        assert_eq!(map.height, 4);
        assert_eq!(map.tile_width, 16);
        assert_eq!(map.tile_height, 16);
        assert_eq!(map.layers.len(), 1);
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(layer.name, "Ground");
        assert_eq!(layer.data, BORDER_DATA.to_vec());
    }

    #[test]
    fn tmx_base64_uncompressed_tile_layer() {
        let b64 = make_base64_raw();
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Ground" width="4" height="4">
        <data encoding="base64">{b64}</data>
    </layer>
</map>"#
        );
        let map = from_tmx_str(&xml).unwrap();
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(layer.data, BORDER_DATA.to_vec());
    }

    #[test]
    fn tmx_base64_zlib_tile_layer() {
        let b64 = make_base64_zlib();
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Ground" width="4" height="4">
        <data encoding="base64" compression="zlib">{b64}</data>
    </layer>
</map>"#
        );
        let map = from_tmx_str(&xml).unwrap();
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(layer.data, BORDER_DATA.to_vec());
    }

    #[test]
    fn tmx_base64_gzip_tile_layer() {
        let b64 = make_base64_gzip();
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Ground" width="4" height="4">
        <data encoding="base64" compression="gzip">{b64}</data>
    </layer>
</map>"#
        );
        let map = from_tmx_str(&xml).unwrap();
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(layer.data, BORDER_DATA.to_vec());
    }

    #[test]
    fn tmx_base64_zstd_tile_layer() {
        let b64 = make_base64_zstd();
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Ground" width="4" height="4">
        <data encoding="base64" compression="zstd">{b64}</data>
    </layer>
</map>"#
        );
        let map = from_tmx_str(&xml).unwrap();
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(layer.data, BORDER_DATA.to_vec());
    }

    #[test]
    fn tmj_external_tileset_ref_recorded_not_resolved() {
        let json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4,
            "height": 4,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [{"firstgid": 1, "source": "terrain.tsj"}],
            "layers": []
        }"#;
        let map = from_tmj_str(json).unwrap();
        assert_eq!(map.tilesets.len(), 1);
        let TilesetRef::External { first_gid, source } = &map.tilesets[0] else {
            panic!("expected external tileset");
        };
        assert_eq!(*first_gid, 1);
        assert_eq!(source, "terrain.tsj");
    }

    #[test]
    fn tmx_embedded_tileset_with_image_and_per_tile_collision() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <tileset firstgid="1" name="Terrain" tilewidth="16" tileheight="16" tilecount="4" columns="2">
        <image source="terrain.png" width="32" height="32"/>
        <tile id="0">
            <objectgroup draworder="index">
                <object id="1" x="0" y="0" width="16" height="16"/>
            </objectgroup>
        </tile>
    </tileset>
    <layer id="1" name="Ground" width="4" height="4">
        <data encoding="csv">1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1</data>
    </layer>
</map>"#;
        let map = from_tmx_str(xml).unwrap();
        assert_eq!(map.tilesets.len(), 1);
        let TilesetRef::Embedded { first_gid, tileset } = &map.tilesets[0] else {
            panic!("expected embedded tileset");
        };
        assert_eq!(*first_gid, 1);
        assert_eq!(tileset.image.source, "terrain.png");
        assert_eq!(tileset.tile_count, 4);
        assert_eq!(tileset.columns, 2);
        assert_eq!(tileset.tiles.len(), 1);
        assert_eq!(tileset.tiles[0].collision.len(), 1);
        assert_eq!(tileset.tiles[0].collision[0].shape, ObjectShape::Rectangle);
    }

    #[test]
    fn object_layer_with_each_shape_variant() {
        let json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 8,
            "height": 8,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [],
            "layers": [{
                "type": "objectgroup",
                "id": 2,
                "name": "Shapes",
                "objects": [
                    {"id": 1, "name": "rect", "x": 0, "y": 0, "width": 16, "height": 16},
                    {"id": 2, "name": "ellipse", "x": 0, "y": 0, "ellipse": true},
                    {"id": 3, "name": "pt", "x": 0, "y": 0, "point": true},
                    {"id": 4, "name": "poly", "x": 0, "y": 0, "polygon": [{"x":0,"y":0},{"x":10,"y":0},{"x":5,"y":10}]},
                    {"id": 5, "name": "line", "x": 0, "y": 0, "polyline": [{"x":0,"y":0},{"x":20,"y":0}]},
                    {"id": 6, "name": "tile_obj", "x": 0, "y": 0, "gid": 42}
                ]
            }]
        }"#;
        let map = from_tmj_str(json).unwrap();
        let Layer::Object(ref ol) = map.layers[0] else {
            panic!("expected object layer");
        };
        assert_eq!(ol.objects[0].shape, ObjectShape::Rectangle);
        assert_eq!(ol.objects[1].shape, ObjectShape::Ellipse);
        assert_eq!(ol.objects[2].shape, ObjectShape::Point);
        assert_eq!(
            ol.objects[3].shape,
            ObjectShape::Polygon {
                points: vec![[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]]
            }
        );
        assert_eq!(
            ol.objects[4].shape,
            ObjectShape::Polyline {
                points: vec![[0.0, 0.0], [20.0, 0.0]]
            }
        );
        assert_eq!(ol.objects[5].shape, ObjectShape::Tile { gid: 42 });
    }

    #[test]
    fn object_layer_tmx_all_shapes() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="8" height="8" tilewidth="16" tileheight="16" infinite="0">
    <objectgroup id="2" name="Shapes">
        <object id="1" name="rect" x="0" y="0" width="16" height="16"/>
        <object id="2" name="ellipse" x="0" y="0">
            <ellipse/>
        </object>
        <object id="3" name="pt" x="0" y="0">
            <point/>
        </object>
        <object id="4" name="poly" x="0" y="0">
            <polygon points="0,0 10,0 5,10"/>
        </object>
        <object id="5" name="line" x="0" y="0">
            <polyline points="0,0 20,0"/>
        </object>
        <object id="6" name="tile_obj" x="0" y="0" gid="42"/>
    </objectgroup>
</map>"#;
        let map = from_tmx_str(xml).unwrap();
        let Layer::Object(ref ol) = map.layers[0] else {
            panic!("expected object layer");
        };
        assert_eq!(ol.objects[0].shape, ObjectShape::Rectangle);
        assert_eq!(ol.objects[1].shape, ObjectShape::Ellipse);
        assert_eq!(ol.objects[2].shape, ObjectShape::Point);
        assert_eq!(
            ol.objects[3].shape,
            ObjectShape::Polygon {
                points: vec![[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]]
            }
        );
        assert_eq!(
            ol.objects[4].shape,
            ObjectShape::Polyline {
                points: vec![[0.0, 0.0], [20.0, 0.0]]
            }
        );
        assert_eq!(ol.objects[5].shape, ObjectShape::Tile { gid: 42 });
    }

    #[test]
    fn custom_properties_round_trip_all_types() {
        let json = r##"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4, "height": 4,
            "tilewidth": 16, "tileheight": 16,
            "infinite": false,
            "tilesets": [],
            "layers": [],
            "properties": [
                {"name": "my_string", "type": "string", "value": "hello"},
                {"name": "my_int",    "type": "int",    "value": 42},
                {"name": "my_float",  "type": "float",  "value": 3.14},
                {"name": "my_bool",   "type": "bool",   "value": true},
                {"name": "my_file",   "type": "file",   "value": "assets/map.png"},
                {"name": "my_color",  "type": "color",  "value": "#ff112233"},
                {"name": "my_obj",    "type": "object", "value": 7}
            ]
        }"##;
        let map = from_tmj_str(json).unwrap();
        assert_eq!(
            map.properties["my_string"],
            PropertyValue::String("hello".to_string())
        );
        assert_eq!(map.properties["my_int"], PropertyValue::Int(42));
        let PropertyValue::Float(f) = map.properties["my_float"] else {
            panic!("expected float");
        };
        assert!((f - 3.14).abs() < 1e-6);
        assert_eq!(map.properties["my_bool"], PropertyValue::Bool(true));
        assert_eq!(
            map.properties["my_file"],
            PropertyValue::File("assets/map.png".to_string())
        );
        assert_eq!(
            map.properties["my_color"],
            PropertyValue::Color("#ff112233".to_string())
        );
        assert_eq!(map.properties["my_obj"], PropertyValue::Object(7));
    }

    #[test]
    fn custom_properties_round_trip_all_types_tmx() {
        let xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <properties>
        <property name="my_string" type="string" value="hello"/>
        <property name="my_int"    type="int"    value="42"/>
        <property name="my_float"  type="float"  value="3.14"/>
        <property name="my_bool"   type="bool"   value="true"/>
        <property name="my_file"   type="file"   value="assets/map.png"/>
        <property name="my_color"  type="color"  value="#ff112233"/>
        <property name="my_obj"    type="object" value="7"/>
    </properties>
</map>"##;
        let map = from_tmx_str(xml).unwrap();
        assert_eq!(
            map.properties["my_string"],
            PropertyValue::String("hello".to_string())
        );
        assert_eq!(map.properties["my_int"], PropertyValue::Int(42));
        let PropertyValue::Float(f) = map.properties["my_float"] else {
            panic!("expected float");
        };
        assert!((f - 3.14).abs() < 1e-6);
        assert_eq!(map.properties["my_bool"], PropertyValue::Bool(true));
        assert_eq!(
            map.properties["my_file"],
            PropertyValue::File("assets/map.png".to_string())
        );
        assert_eq!(
            map.properties["my_color"],
            PropertyValue::Color("#ff112233".to_string())
        );
        assert_eq!(map.properties["my_obj"], PropertyValue::Object(7));
    }

    #[test]
    fn tile_data_length_mismatch_returns_error() {
        let json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4, "height": 4,
            "tilewidth": 16, "tileheight": 16,
            "infinite": false,
            "tilesets": [],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "Bad",
                "width": 4,
                "height": 4,
                "data": [1, 2, 3]
            }]
        }"#;
        let err = from_tmj_str(json).unwrap_err();
        assert!(
            matches!(
                err,
                TiledParseError::TileDataLength {
                    expected: 16,
                    actual: 3
                }
            ),
            "got: {err:?}"
        );
    }

    #[test]
    fn unsupported_layer_kind_returns_unsupported() {
        let json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4, "height": 4,
            "tilewidth": 16, "tileheight": 16,
            "infinite": false,
            "tilesets": [],
            "layers": [{"type": "imagelayer", "id": 1, "name": "img"}]
        }"#;
        let err = from_tmj_str(json).unwrap_err();
        assert!(
            matches!(err, TiledParseError::Unsupported(ref s) if s == "imagelayer"),
            "got: {err:?}"
        );
    }

    #[test]
    fn tmj_group_layer_returns_unsupported() {
        let json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 4, "height": 4,
            "tilewidth": 16, "tileheight": 16,
            "infinite": false,
            "tilesets": [],
            "layers": [{"type": "group", "id": 1, "name": "grp", "layers": []}]
        }"#;
        let err = from_tmj_str(json).unwrap_err();
        assert!(
            matches!(err, TiledParseError::Unsupported(ref s) if s.contains("group")),
            "got: {err:?}"
        );
    }

    #[test]
    fn tmx_image_layer_returns_unsupported() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <imagelayer id="1" name="bg">
        <image source="bg.png" width="64" height="64"/>
    </imagelayer>
</map>"#;
        let err = from_tmx_str(xml).unwrap_err();
        assert!(
            matches!(err, TiledParseError::Unsupported(_)),
            "got: {err:?}"
        );
    }

    #[test]
    fn tmx_group_layer_returns_unsupported() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
    <group id="1" name="grp">
    </group>
</map>"#;
        let err = from_tmx_str(xml).unwrap_err();
        assert!(
            matches!(err, TiledParseError::Unsupported(_)),
            "got: {err:?}"
        );
    }

    #[test]
    fn from_str_dispatches_by_first_char() {
        let map_json = from_str(TMJ_MINIMAL_CSV).unwrap();
        let map_xml = from_str(TMX_MINIMAL_CSV).unwrap();
        assert_eq!(map_json, map_xml);
    }

    #[test]
    fn tmx_missing_data_element_returns_length_error() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Empty" width="2" height="2">
    </layer>
</map>"#;
        let err = from_tmx_str(xml).unwrap_err();
        assert!(
            matches!(
                err,
                TiledParseError::TileDataLength {
                    expected: 4,
                    actual: 0
                }
            ),
            "got: {err:?}"
        );
    }

    #[test]
    fn flip_bits_preserved_in_gid() {
        // 0x80000000 = horizontal flip bit, gid=1
        let flipped: u32 = 0x8000_0001;
        let bytes: Vec<u8> = std::iter::once(flipped)
            .flat_map(|g| g.to_le_bytes())
            .collect();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
     width="1" height="1" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Flip" width="1" height="1">
        <data encoding="base64">{b64}</data>
    </layer>
</map>"#
        );
        let map = from_tmx_str(&xml).unwrap();
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(layer.data[0], 0x8000_0001);
    }

    // ── Fix 1: layer id fallback ─────────────────────────────────────────────

    #[test]
    fn tmx_layers_without_id_get_unique_fallback_ids() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
     width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
    <layer name="Alpha" width="2" height="2">
        <data encoding="csv">1,0,0,1</data>
    </layer>
    <layer name="Beta" width="2" height="2">
        <data encoding="csv">0,1,1,0</data>
    </layer>
    <layer name="Gamma" width="2" height="2">
        <data encoding="csv">1,1,0,0</data>
    </layer>
</map>"#;
        let map = from_tmx_str(xml).unwrap();
        assert_eq!(map.layers.len(), 3);
        let ids: Vec<u32> = map
            .layers
            .iter()
            .map(|l| match l {
                Layer::Tile(tl) => tl.id,
                Layer::Object(ol) => ol.id,
            })
            .collect();
        let unique: std::collections::HashSet<u32> = ids.iter().copied().collect();
        assert_eq!(
            unique.len(),
            3,
            "all three layers should have distinct ids, got: {ids:?}"
        );
        assert!(ids.iter().all(|&id| id != 0), "no id should remain 0");
    }

    // ── Fix 2: <tile gid="N"/> XML children in <data> ───────────────────────

    #[test]
    fn tmx_tile_element_children_in_data_with_no_encoding() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
     width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
    <layer id="1" name="Ground" width="2" height="2">
        <data>
            <tile gid="3"/>
            <tile gid="1"/>
            <tile gid="0"/>
            <tile gid="2"/>
        </data>
    </layer>
</map>"#;
        let map = from_tmx_str(xml).unwrap();
        assert_eq!(map.layers.len(), 1);
        let Layer::Tile(ref layer) = map.layers[0] else {
            panic!("expected tile layer");
        };
        assert_eq!(
            layer.data,
            vec![3u32, 1, 0, 2],
            "tile element gids should be collected in order"
        );
    }

    // ── Fix 3: derive tile_count/columns from image dimensions ───────────────

    #[test]
    fn tmx_tileset_derives_tile_count_from_image_when_missing() {
        // 320x200 image, 16x16 tiles: 20 columns, 12 full rows = 240 tiles.
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
     width="1" height="1" tilewidth="16" tileheight="16" infinite="0">
    <tileset firstgid="1" name="Mob" tilewidth="16" tileheight="16">
        <image source="mob.png" width="320" height="200"/>
    </tileset>
    <layer id="1" name="Ground" width="1" height="1">
        <data encoding="csv">1</data>
    </layer>
</map>"#;
        let map = from_tmx_str(xml).unwrap();
        let TilesetRef::Embedded { tileset, .. } = &map.tilesets[0] else {
            panic!("expected embedded tileset");
        };
        assert_eq!(tileset.columns, 20, "320 / 16 = 20 columns");
        assert_eq!(
            tileset.tile_count, 240,
            "20 * (200 / 16) = 20 * 12 = 240 tiles"
        );
    }
}

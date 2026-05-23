/// Pure parser for Tiled map editor `.tmx` (XML) and `.tmj` (JSON) formats.
///
/// Produces an in-memory [`TiledMap`] AST. No asset emission, no `.node`
/// writing, no import-pipeline integration — that lives in Commit 5 (emitter).
///
/// Group layers and image layers are unsupported in this commit:
/// - Image layers: returns [`TiledParseError::Unsupported`] with `"imagelayer"`.
/// - Group layers: returns [`TiledParseError::Unsupported`] with `"group"`.
use base64::Engine as _;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::HashSet;
use std::io::Read as IoRead;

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
    let v: Value = serde_json::from_str(json)?;
    parse_tmj_map(&v)
}

/// Parse a Tiled XML map (`.tmx`).
pub fn from_tmx_str(xml: &str) -> Result<TiledMap, TiledParseError> {
    parse_tmx_map(xml)
}

// ─── TMJ (JSON) parser ────────────────────────────────────────────────────────

fn parse_tmj_map(v: &Value) -> Result<TiledMap, TiledParseError> {
    let version = v
        .get("tiledversion")
        .or_else(|| v.get("version"))
        .and_then(|x| x.as_str())
        .unwrap_or("1.0")
        .to_string();

    let orientation = parse_orientation(
        v.get("orientation")
            .and_then(|x| x.as_str())
            .unwrap_or("orthogonal"),
    )?;

    let render_order = parse_render_order(
        v.get("renderorder")
            .and_then(|x| x.as_str())
            .unwrap_or("right-down"),
    )?;

    let width = req_u32(v, "width")?;
    let height = req_u32(v, "height")?;
    let tile_width = req_u32(v, "tilewidth")?;
    let tile_height = req_u32(v, "tileheight")?;
    let infinite = v.get("infinite").and_then(|x| x.as_bool()).unwrap_or(false);

    let mut tilesets = Vec::new();
    if let Some(arr) = v.get("tilesets").and_then(|x| x.as_array()) {
        for ts in arr {
            tilesets.push(parse_tmj_tileset_ref(ts)?);
        }
    }

    let mut layers = Vec::new();
    if let Some(arr) = v.get("layers").and_then(|x| x.as_array()) {
        for layer in arr {
            let kind = layer
                .get("type")
                .and_then(|x| x.as_str())
                .unwrap_or("tilelayer");
            match kind {
                "tilelayer" => layers.push(Layer::Tile(parse_tmj_tile_layer(layer)?)),
                "objectgroup" => layers.push(Layer::Object(parse_tmj_object_layer(layer)?)),
                "imagelayer" => return Err(TiledParseError::Unsupported("imagelayer".to_string())),
                "group" => return Err(TiledParseError::Unsupported("group".to_string())),
                other => return Err(TiledParseError::Unsupported(other.to_string())),
            }
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(TiledMap {
        version,
        orientation,
        render_order,
        width,
        height,
        tile_width,
        tile_height,
        infinite,
        tilesets,
        layers,
        properties,
    })
}

fn parse_tmj_tileset_ref(v: &Value) -> Result<TilesetRef, TiledParseError> {
    let first_gid = req_u32(v, "firstgid")?;
    if let Some(source) = v.get("source").and_then(|x| x.as_str()) {
        return Ok(TilesetRef::External {
            first_gid,
            source: source.to_string(),
        });
    }
    // Embedded
    let tileset = parse_tmj_embedded_tileset(v)?;
    Ok(TilesetRef::Embedded { first_gid, tileset })
}

fn parse_tmj_embedded_tileset(v: &Value) -> Result<EmbeddedTileset, TiledParseError> {
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let tile_width = req_u32(v, "tilewidth")?;
    let tile_height = req_u32(v, "tileheight")?;
    let mut tile_count = v.get("tilecount").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let mut columns = v.get("columns").and_then(|x| x.as_u64()).unwrap_or(0) as u32;

    let image_obj = v
        .get("image")
        .ok_or_else(|| TiledParseError::MissingField("tileset.image".to_string()))?;
    let img_source = image_obj
        .as_str()
        .unwrap_or_else(|| {
            image_obj
                .get("source")
                .and_then(|x| x.as_str())
                .unwrap_or("")
        })
        .to_string();

    let img_width = v.get("imagewidth").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let img_height = v.get("imageheight").and_then(|x| x.as_u64()).unwrap_or(0) as u32;

    let image = TilesetImage {
        source: img_source,
        width: img_width,
        height: img_height,
    };

    // Pre-Tiled-1.0 tilesets may omit `tilecount` and `columns`. Derive them
    // from image dimensions using integer division (partial tiles are ignored,
    // mirroring Tiled's own behaviour).
    if tile_count == 0 && tile_width > 0 && tile_height > 0 && img_width > 0 && img_height > 0 {
        columns = img_width / tile_width;
        tile_count = columns * (img_height / tile_height);
    }

    let mut tiles = Vec::new();
    if let Some(arr) = v.get("tiles").and_then(|x| x.as_array()) {
        for tile_v in arr {
            tiles.push(parse_tmj_tile_def(tile_v)?);
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(EmbeddedTileset {
        name,
        tile_width,
        tile_height,
        tile_count,
        columns,
        image,
        tiles,
        properties,
    })
}

fn parse_tmj_tile_def(v: &Value) -> Result<TileDef, TiledParseError> {
    let id = req_u32(v, "id")?;
    let class = v
        .get("type")
        .or_else(|| v.get("class"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());

    let mut collision = Vec::new();
    if let Some(og) = v.get("objectgroup") {
        if let Some(objects) = og.get("objects").and_then(|x| x.as_array()) {
            for obj in objects {
                collision.push(parse_tmj_object(obj)?);
            }
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(TileDef {
        id,
        class,
        collision,
        properties,
    })
}

fn parse_tmj_tile_layer(v: &Value) -> Result<TileLayer, TiledParseError> {
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let width = req_u32(v, "width")?;
    let height = req_u32(v, "height")?;
    let offset_x = v.get("offsetx").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let offset_y = v.get("offsety").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let opacity = v.get("opacity").and_then(|x| x.as_f64()).unwrap_or(1.0);
    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);

    let data = parse_tmj_tile_data(v, width, height)?;
    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(TileLayer {
        id,
        name,
        width,
        height,
        offset_x,
        offset_y,
        opacity,
        visible,
        data,
        properties,
    })
}

fn parse_tmj_tile_data(v: &Value, width: u32, height: u32) -> Result<Vec<u32>, TiledParseError> {
    let expected = (width as usize) * (height as usize);

    // Check for base64-encoded chunk data first
    if let Some(data_str) = v.get("data").and_then(|x| x.as_str()) {
        let encoding = v
            .get("encoding")
            .and_then(|x| x.as_str())
            .unwrap_or("base64");
        let compression = v
            .get("compression")
            .and_then(|x| x.as_str())
            .unwrap_or("none");
        let gids = decode_base64_tile_data(data_str, encoding, compression)?;
        if gids.len() != expected {
            return Err(TiledParseError::TileDataLength {
                expected,
                actual: gids.len(),
            });
        }
        return Ok(gids);
    }

    // JSON array of gids (CSV-equivalent)
    if let Some(arr) = v.get("data").and_then(|x| x.as_array()) {
        let gids: Vec<u32> = arr.iter().map(|x| x.as_u64().unwrap_or(0) as u32).collect();
        if gids.len() != expected {
            return Err(TiledParseError::TileDataLength {
                expected,
                actual: gids.len(),
            });
        }
        return Ok(gids);
    }

    Err(TiledParseError::MissingField("layer.data".to_string()))
}

fn parse_tmj_object_layer(v: &Value) -> Result<ObjectLayer, TiledParseError> {
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let offset_x = v.get("offsetx").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let offset_y = v.get("offsety").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let opacity = v.get("opacity").and_then(|x| x.as_f64()).unwrap_or(1.0);
    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);

    let mut objects = Vec::new();
    if let Some(arr) = v.get("objects").and_then(|x| x.as_array()) {
        for obj in arr {
            objects.push(parse_tmj_object(obj)?);
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(ObjectLayer {
        id,
        name,
        offset_x,
        offset_y,
        opacity,
        visible,
        objects,
        properties,
    })
}

fn parse_tmj_object(v: &Value) -> Result<TiledObject, TiledParseError> {
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let class = v
        .get("type")
        .or_else(|| v.get("class"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let x = v.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let y = v.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let width = v.get("width").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let height = v.get("height").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let rotation = v.get("rotation").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);

    let shape = parse_tmj_object_shape(v)?;
    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(TiledObject {
        id,
        name,
        class,
        x,
        y,
        width,
        height,
        rotation,
        visible,
        shape,
        properties,
    })
}

fn parse_tmj_object_shape(v: &Value) -> Result<ObjectShape, TiledParseError> {
    if let Some(gid) = v.get("gid").and_then(|x| x.as_u64()) {
        return Ok(ObjectShape::Tile { gid: gid as u32 });
    }
    if v.get("ellipse").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Ok(ObjectShape::Ellipse);
    }
    if v.get("point").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Ok(ObjectShape::Point);
    }
    if let Some(pts) = v.get("polygon").and_then(|x| x.as_array()) {
        return Ok(ObjectShape::Polygon {
            points: parse_tmj_point_list(pts)?,
        });
    }
    if let Some(pts) = v.get("polyline").and_then(|x| x.as_array()) {
        return Ok(ObjectShape::Polyline {
            points: parse_tmj_point_list(pts)?,
        });
    }
    Ok(ObjectShape::Rectangle)
}

fn parse_tmj_point_list(arr: &[Value]) -> Result<Vec<[f64; 2]>, TiledParseError> {
    arr.iter()
        .map(|pt| {
            let px = pt.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let py = pt.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
            Ok([px, py])
        })
        .collect()
}

fn parse_tmj_properties(
    v: Option<&Value>,
) -> Result<BTreeMap<String, PropertyValue>, TiledParseError> {
    let mut map = BTreeMap::new();
    let Some(arr) = v.and_then(|x| x.as_array()) else {
        return Ok(map);
    };
    for prop in arr {
        let name = prop
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let ptype = prop
            .get("type")
            .and_then(|x| x.as_str())
            .unwrap_or("string");
        let pval = prop.get("value");
        let value = parse_property_value(ptype, pval)?;
        map.insert(name, value);
    }
    Ok(map)
}

fn parse_property_value(
    ptype: &str,
    pval: Option<&Value>,
) -> Result<PropertyValue, TiledParseError> {
    match ptype {
        "string" | "unset" => Ok(PropertyValue::String(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "int" => Ok(PropertyValue::Int(
            pval.and_then(|x| x.as_i64()).unwrap_or(0),
        )),
        "float" => Ok(PropertyValue::Float(
            pval.and_then(|x| x.as_f64()).unwrap_or(0.0),
        )),
        "bool" => Ok(PropertyValue::Bool(
            pval.and_then(|x| x.as_bool()).unwrap_or(false),
        )),
        "file" => Ok(PropertyValue::File(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "color" => Ok(PropertyValue::Color(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "object" => Ok(PropertyValue::Object(
            pval.and_then(|x| x.as_u64()).unwrap_or(0) as u32,
        )),
        other => Err(TiledParseError::InvalidValue {
            field: "property.type".to_string(),
            value: other.to_string(),
        }),
    }
}

// ─── TMX (XML) parser ─────────────────────────────────────────────────────────

/// State machine approach: we stream events from quick-xml and build the map.
fn parse_tmx_map(xml: &str) -> Result<TiledMap, TiledParseError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    // We expect the root <map> element first.
    let mut map_opt: Option<TiledMap> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"map" => {
                map_opt = Some(parse_tmx_map_element(&mut reader, e)?);
                break;
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    map_opt.ok_or_else(|| TiledParseError::MissingField("<map> element".to_string()))
}

fn parse_tmx_map_element(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledMap, TiledParseError> {
    let mut version = String::from("1.0");
    let mut orientation = Orientation::Orthogonal;
    let mut render_order = RenderOrder::RightDown;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut tile_width = 0u32;
    let mut tile_height = 0u32;
    let mut infinite = false;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"tiledversion" | b"version" => version = val.into_owned(),
            b"orientation" => orientation = parse_orientation(&val)?,
            b"renderorder" => render_order = parse_render_order(&val)?,
            b"width" => {
                width = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.width".to_string(),
                    value: val.to_string(),
                })?
            }
            b"height" => {
                height = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.height".to_string(),
                    value: val.to_string(),
                })?
            }
            b"tilewidth" => {
                tile_width = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.tilewidth".to_string(),
                    value: val.to_string(),
                })?
            }
            b"tileheight" => {
                tile_height = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.tileheight".to_string(),
                    value: val.to_string(),
                })?
            }
            b"infinite" => infinite = val == "1",
            _ => {}
        }
    }

    let mut tilesets: Vec<TilesetRef> = Vec::new();
    let mut layers: Vec<Layer> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    // Check if it was a self-closing <map />
    // We need to handle the start event already consumed — continue reading children.
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"tileset" => tilesets.push(parse_tmx_tileset_ref(reader, e)?),
                b"layer" => layers.push(Layer::Tile(parse_tmx_tile_layer(reader, e)?)),
                b"objectgroup" => layers.push(Layer::Object(parse_tmx_object_layer(reader, e)?)),
                b"properties" => properties = parse_tmx_properties(reader)?,
                b"imagelayer" => {
                    return Err(TiledParseError::Unsupported("imagelayer".to_string()))
                }
                b"group" => return Err(TiledParseError::Unsupported("group".to_string())),
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"tileset" => tilesets.push(parse_tmx_tileset_ref_empty(e)?),
                b"imagelayer" => {
                    return Err(TiledParseError::Unsupported("imagelayer".to_string()))
                }
                b"group" => return Err(TiledParseError::Unsupported("group".to_string())),
                _ => {}
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"map" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    // Pre-Tiled-1.0 maps omit the `id` attribute on layer elements; the parsers
    // default to 0 in that case. Assign unique ids from the next available slot
    // so that subasset keys (e.g. `tiledata/{id}`) never collide.
    assign_missing_layer_ids(&mut layers);

    Ok(TiledMap {
        version,
        orientation,
        render_order,
        width,
        height,
        tile_width,
        tile_height,
        infinite,
        tilesets,
        layers,
        properties,
    })
}

fn parse_tmx_tileset_ref_empty(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetRef, TiledParseError> {
    let mut first_gid = 0u32;
    let mut source_opt: Option<String> = None;

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"firstgid" => {
                first_gid = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "tileset.firstgid".to_string(),
                    value: val.to_string(),
                })?
            }
            b"source" => source_opt = Some(val.into_owned()),
            _ => {}
        }
    }

    if let Some(source) = source_opt {
        Ok(TilesetRef::External { first_gid, source })
    } else {
        Err(TiledParseError::MissingField(
            "tileset source or embedded definition".to_string(),
        ))
    }
}

fn parse_tmx_tileset_ref(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetRef, TiledParseError> {
    let mut first_gid = 0u32;
    let mut source_opt: Option<String> = None;
    let mut name = String::new();
    let mut tile_width = 0u32;
    let mut tile_height = 0u32;
    let mut tile_count = 0u32;
    let mut columns = 0u32;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"firstgid" => {
                first_gid = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "tileset.firstgid".to_string(),
                    value: val.to_string(),
                })?
            }
            b"source" => source_opt = Some(val.into_owned()),
            b"name" => name = val.into_owned(),
            b"tilewidth" => {
                tile_width = val.parse().unwrap_or(0);
            }
            b"tileheight" => {
                tile_height = val.parse().unwrap_or(0);
            }
            b"tilecount" => {
                tile_count = val.parse().unwrap_or(0);
            }
            b"columns" => {
                columns = val.parse().unwrap_or(0);
            }
            _ => {}
        }
    }

    if let Some(source) = source_opt {
        // External: skip children
        skip_element(reader)?;
        return Ok(TilesetRef::External { first_gid, source });
    }

    // Embedded tileset — read children
    let mut image_opt: Option<TilesetImage> = None;
    let mut tiles: Vec<TileDef> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"image" => {
                    image_opt = Some(parse_tmx_tileset_image(reader, e)?);
                }
                b"tile" => {
                    tiles.push(parse_tmx_tile_def(reader, e)?);
                }
                b"properties" => {
                    properties = parse_tmx_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"image" => {
                image_opt = Some(parse_tmx_tileset_image_attrs(e)?);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"tileset" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    let image =
        image_opt.ok_or_else(|| TiledParseError::MissingField("tileset.image".to_string()))?;

    // Pre-Tiled-1.0 tilesets may omit `tilecount` and `columns`. Derive them
    // from image dimensions using integer division (partial tiles are ignored,
    // mirroring Tiled's own behaviour).
    if tile_count == 0 && tile_width > 0 && tile_height > 0 && image.width > 0 && image.height > 0 {
        columns = image.width / tile_width;
        tile_count = columns * (image.height / tile_height);
    }

    Ok(TilesetRef::Embedded {
        first_gid,
        tileset: EmbeddedTileset {
            name,
            tile_width,
            tile_height,
            tile_count,
            columns,
            image,
            tiles,
            properties,
        },
    })
}

fn parse_tmx_tileset_image(
    reader: &mut Reader<&[u8]>,
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetImage, TiledParseError> {
    let image = parse_tmx_tileset_image_attrs(e)?;
    // consume children / end tag
    skip_element(reader)?;
    Ok(image)
}

fn parse_tmx_tileset_image_attrs(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetImage, TiledParseError> {
    let mut source = String::new();
    let mut width = 0u32;
    let mut height = 0u32;
    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"source" => source = val.into_owned(),
            b"width" => width = val.parse().unwrap_or(0),
            b"height" => height = val.parse().unwrap_or(0),
            _ => {}
        }
    }
    Ok(TilesetImage {
        source,
        width,
        height,
    })
}

fn parse_tmx_tile_def(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TileDef, TiledParseError> {
    let mut id = 0u32;
    let mut class: Option<String> = None;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"type" | b"class" => class = Some(val.into_owned()),
            _ => {}
        }
    }

    let mut collision: Vec<TiledObject> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"objectgroup" => {
                    collision.extend(parse_tmx_object_group_objects(reader)?);
                }
                b"properties" => {
                    properties = parse_tmx_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"tile" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    Ok(TileDef {
        id,
        class,
        collision,
        properties,
    })
}

fn parse_tmx_object_group_objects(
    reader: &mut Reader<&[u8]>,
) -> Result<Vec<TiledObject>, TiledParseError> {
    let mut objects = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_tmx_object(reader, e)?);
            }
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_tmx_object_empty(e)?);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"objectgroup" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(objects)
}

fn parse_tmx_tile_layer(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TileLayer, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut width = 0u32;
    let mut height = 0u32;
    let mut offset_x = 0.0f64;
    let mut offset_y = 0.0f64;
    let mut opacity = 1.0f64;
    let mut visible = true;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"width" => width = val.parse().unwrap_or(0),
            b"height" => height = val.parse().unwrap_or(0),
            b"offsetx" => offset_x = val.parse().unwrap_or(0.0),
            b"offsety" => offset_y = val.parse().unwrap_or(0.0),
            b"opacity" => opacity = val.parse().unwrap_or(1.0),
            b"visible" => visible = val != "0",
            _ => {}
        }
    }

    let mut data: Vec<u32> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"data" => {
                    data = parse_tmx_data(reader, e, width, height)?;
                }
                b"properties" => {
                    properties = parse_tmx_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"layer" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    let expected = (width as usize) * (height as usize);
    if data.len() != expected {
        return Err(TiledParseError::TileDataLength {
            expected,
            actual: data.len(),
        });
    }

    Ok(TileLayer {
        id,
        name,
        width,
        height,
        offset_x,
        offset_y,
        opacity,
        visible,
        data,
        properties,
    })
}

fn parse_tmx_data(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
    width: u32,
    height: u32,
) -> Result<Vec<u32>, TiledParseError> {
    let mut encoding = String::new();
    let mut compression = String::new();
    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"encoding" => encoding = val.into_owned(),
            b"compression" => compression = val.into_owned(),
            _ => {}
        }
    }

    let expected = (width as usize) * (height as usize);
    let mut gids = Vec::new();

    match encoding.as_str() {
        "csv" => {
            let content = read_text_content(reader, b"data")?;
            for tok in content.split(',') {
                let t = tok.trim();
                if !t.is_empty() {
                    let g: u32 = t.parse().map_err(|_| TiledParseError::InvalidValue {
                        field: "tile gid".to_string(),
                        value: t.to_string(),
                    })?;
                    gids.push(g);
                }
            }
        }
        "" => {
            // No encoding attribute: the data is either CSV text or a sequence
            // of `<tile gid="N"/>` child elements. Peek at the first non-empty
            // event to decide which path to take.
            gids = parse_tmx_data_unencoded(reader)?;
        }
        "base64" => {
            let content = read_text_content(reader, b"data")?;
            gids = decode_base64_tile_data(content.trim(), "base64", &compression)?;
        }
        enc => {
            return Err(TiledParseError::Unsupported(format!(
                "data encoding: {enc}"
            )))
        }
    }

    if !gids.is_empty() && gids.len() != expected {
        return Err(TiledParseError::TileDataLength {
            expected,
            actual: gids.len(),
        });
    }
    Ok(gids)
}

fn parse_tmx_object_layer(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<ObjectLayer, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut offset_x = 0.0f64;
    let mut offset_y = 0.0f64;
    let mut opacity = 1.0f64;
    let mut visible = true;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"offsetx" => offset_x = val.parse().unwrap_or(0.0),
            b"offsety" => offset_y = val.parse().unwrap_or(0.0),
            b"opacity" => opacity = val.parse().unwrap_or(1.0),
            b"visible" => visible = val != "0",
            _ => {}
        }
    }

    let mut objects: Vec<TiledObject> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"object" => objects.push(parse_tmx_object(reader, e)?),
                b"properties" => properties = parse_tmx_properties(reader)?,
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_tmx_object_empty(e)?)
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"objectgroup" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    Ok(ObjectLayer {
        id,
        name,
        offset_x,
        offset_y,
        opacity,
        visible,
        objects,
        properties,
    })
}

fn parse_tmx_object_empty(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledObject, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut class = String::new();
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut width = 0.0f64;
    let mut height = 0.0f64;
    let mut rotation = 0.0f64;
    let mut visible = true;
    let mut gid: Option<u32> = None;

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"type" | b"class" => class = val.into_owned(),
            b"x" => x = val.parse().unwrap_or(0.0),
            b"y" => y = val.parse().unwrap_or(0.0),
            b"width" => width = val.parse().unwrap_or(0.0),
            b"height" => height = val.parse().unwrap_or(0.0),
            b"rotation" => rotation = val.parse().unwrap_or(0.0),
            b"visible" => visible = val != "0",
            b"gid" => gid = val.parse().ok(),
            _ => {}
        }
    }

    let shape = if let Some(g) = gid {
        ObjectShape::Tile { gid: g }
    } else {
        ObjectShape::Rectangle
    };

    Ok(TiledObject {
        id,
        name,
        class,
        x,
        y,
        width,
        height,
        rotation,
        visible,
        shape,
        properties: BTreeMap::new(),
    })
}

fn parse_tmx_object(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledObject, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut class = String::new();
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut width = 0.0f64;
    let mut height = 0.0f64;
    let mut rotation = 0.0f64;
    let mut visible = true;
    let mut gid: Option<u32> = None;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"type" | b"class" => class = val.into_owned(),
            b"x" => x = val.parse().unwrap_or(0.0),
            b"y" => y = val.parse().unwrap_or(0.0),
            b"width" => width = val.parse().unwrap_or(0.0),
            b"height" => height = val.parse().unwrap_or(0.0),
            b"rotation" => rotation = val.parse().unwrap_or(0.0),
            b"visible" => visible = val != "0",
            b"gid" => gid = val.parse().ok(),
            _ => {}
        }
    }

    // Detect shape from children
    let mut shape_override: Option<ObjectShape> = if let Some(g) = gid {
        Some(ObjectShape::Tile { gid: g })
    } else {
        None
    };
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"ellipse" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Ellipse);
                    }
                }
                b"point" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Point);
                    }
                }
                b"polygon" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polygon { points: pts });
                    }
                }
                b"polyline" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polyline { points: pts });
                    }
                }
                _ => {}
            },
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"ellipse" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Ellipse);
                    }
                    skip_element(reader)?;
                }
                b"point" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Point);
                    }
                    skip_element(reader)?;
                }
                b"polygon" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polygon { points: pts });
                    }
                    skip_element(reader)?;
                }
                b"polyline" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polyline { points: pts });
                    }
                    skip_element(reader)?;
                }
                b"properties" => {
                    properties = parse_tmx_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"object" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    let shape = shape_override.unwrap_or(ObjectShape::Rectangle);

    Ok(TiledObject {
        id,
        name,
        class,
        x,
        y,
        width,
        height,
        rotation,
        visible,
        shape,
        properties,
    })
}

/// Parse `points="x1,y1 x2,y2 ..."` attribute into a vec of `[f64; 2]`.
fn parse_tmx_point_attr(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<Vec<[f64; 2]>, TiledParseError> {
    for attr in e.attributes() {
        let attr = attr?;
        if attr.key.as_ref() == b"points" {
            let val = attr
                .unescape_value()
                .map_err(|e| TiledParseError::Xml(e.to_string()))?;
            return parse_points_str(&val);
        }
    }
    Ok(Vec::new())
}

fn parse_points_str(s: &str) -> Result<Vec<[f64; 2]>, TiledParseError> {
    let mut pts = Vec::new();
    for pair in s.split_whitespace() {
        let mut it = pair.splitn(2, ',');
        let px: f64 =
            it.next()
                .unwrap_or("0")
                .parse()
                .map_err(|_| TiledParseError::InvalidValue {
                    field: "point.x".to_string(),
                    value: pair.to_string(),
                })?;
        let py: f64 =
            it.next()
                .unwrap_or("0")
                .parse()
                .map_err(|_| TiledParseError::InvalidValue {
                    field: "point.y".to_string(),
                    value: pair.to_string(),
                })?;
        pts.push([px, py]);
    }
    Ok(pts)
}

fn parse_tmx_properties(
    reader: &mut Reader<&[u8]>,
) -> Result<BTreeMap<String, PropertyValue>, TiledParseError> {
    let mut map = BTreeMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"property" => {
                let (k, v) = parse_tmx_property_attrs(e)?;
                map.insert(k, v);
            }
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"property" => {
                // Multiline string value
                let (k, mut v) = parse_tmx_property_attrs(e)?;
                if let PropertyValue::String(_) = &v {
                    let content = read_text_content(reader, b"property")?;
                    v = PropertyValue::String(content.trim().to_string());
                } else {
                    skip_element(reader)?;
                }
                map.insert(k, v);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"properties" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(map)
}

fn parse_tmx_property_attrs(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<(String, PropertyValue), TiledParseError> {
    let mut name = String::new();
    let mut ptype = "string".to_string();
    let mut value_str = String::new();

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"name" => name = val.into_owned(),
            b"type" => ptype = val.into_owned(),
            b"value" => value_str = val.into_owned(),
            _ => {}
        }
    }

    let pval =
        match ptype.as_str() {
            "string" => PropertyValue::String(value_str),
            "int" => PropertyValue::Int(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property int".to_string(),
                    value: value_str.clone(),
                }
            })?),
            "float" => PropertyValue::Float(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property float".to_string(),
                    value: value_str.clone(),
                }
            })?),
            "bool" => PropertyValue::Bool(value_str == "true"),
            "file" => PropertyValue::File(value_str),
            "color" => PropertyValue::Color(value_str),
            "object" => PropertyValue::Object(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property object".to_string(),
                    value: value_str.clone(),
                }
            })?),
            other => {
                return Err(TiledParseError::InvalidValue {
                    field: "property.type".to_string(),
                    value: other.to_string(),
                })
            }
        };

    Ok((name, pval))
}

// ─── Shared helpers ───────────────────────────────────────────────────────────

/// Assign unique ids to any layer whose id is 0 (meaning the `id` attribute
/// was absent — pre-Tiled-1.0 behaviour). The assigned ids are chosen to not
/// collide with any explicit id already present in the list.
fn assign_missing_layer_ids(layers: &mut Vec<Layer>) {
    let explicit_ids: HashSet<u32> = layers
        .iter()
        .map(|l| match l {
            Layer::Tile(tl) => tl.id,
            Layer::Object(ol) => ol.id,
        })
        .filter(|&id| id != 0)
        .collect();

    let mut next_id: u32 = 1;
    for layer in layers.iter_mut() {
        let layer_id = match layer {
            Layer::Tile(tl) => &mut tl.id,
            Layer::Object(ol) => &mut ol.id,
        };
        if *layer_id == 0 {
            while explicit_ids.contains(&next_id) {
                next_id += 1;
            }
            *layer_id = next_id;
            next_id += 1;
        }
    }
}

fn decode_base64_tile_data(
    data: &str,
    encoding: &str,
    compression: &str,
) -> Result<Vec<u32>, TiledParseError> {
    let raw = if encoding == "base64" {
        base64::engine::general_purpose::STANDARD.decode(data)?
    } else {
        return Err(TiledParseError::Unsupported(format!(
            "encoding: {encoding}"
        )));
    };

    let bytes = match compression {
        "" | "none" => raw,
        "zlib" => {
            let mut decoder = flate2::read::ZlibDecoder::new(raw.as_slice());
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| TiledParseError::Compression(e.to_string()))?;
            out
        }
        "gzip" => {
            let mut decoder = flate2::read::GzDecoder::new(raw.as_slice());
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| TiledParseError::Compression(e.to_string()))?;
            out
        }
        "zstd" => {
            let mut out = Vec::new();
            zstd::stream::copy_decode(raw.as_slice(), &mut out)
                .map_err(|e| TiledParseError::Zstd(e.to_string()))?;
            out
        }
        other => {
            return Err(TiledParseError::Unsupported(format!(
                "compression: {other}"
            )))
        }
    };

    // Each tile gid is a little-endian u32
    if bytes.len() % 4 != 0 {
        return Err(TiledParseError::Compression(format!(
            "decoded byte length {} is not a multiple of 4",
            bytes.len()
        )));
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect())
}

/// Parse `<data>` content when no encoding attribute is present.
///
/// Tiled can write either:
/// - CSV text: `1,0,2,0,...` (rare — older Tiled used this with no encoding attr)
/// - `<tile gid="N"/>` child elements (the more common no-encoding form)
///
/// This function reads events until `</data>` and decides based on the first
/// significant event: a `Text`/`CData` event with non-whitespace content means
/// CSV; an `Empty`/`Start` event for `<tile>` means XML children.
fn parse_tmx_data_unencoded(reader: &mut Reader<&[u8]>) -> Result<Vec<u32>, TiledParseError> {
    let mut gids: Vec<u32> = Vec::new();
    let mut csv_buf = String::new();
    let mut mode: Option<bool> = None; // Some(true) = csv, Some(false) = xml tiles

    loop {
        match reader.read_event() {
            Ok(Event::Text(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                if !text.trim().is_empty() {
                    // Non-whitespace text: CSV mode.
                    mode = Some(true);
                    csv_buf.push_str(&text);
                }
            }
            Ok(Event::CData(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                if !text.trim().is_empty() {
                    mode = Some(true);
                    csv_buf.push_str(&text);
                }
            }
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"tile" => {
                mode = Some(false);
                let mut gid = 0u32;
                for attr in e.attributes() {
                    let attr = attr?;
                    if attr.key.as_ref() == b"gid" {
                        let val = attr
                            .unescape_value()
                            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                        gid = val.parse().unwrap_or(0);
                    }
                }
                gids.push(gid);
            }
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"tile" => {
                mode = Some(false);
                let mut gid = 0u32;
                for attr in e.attributes() {
                    let attr = attr?;
                    if attr.key.as_ref() == b"gid" {
                        let val = attr
                            .unescape_value()
                            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                        gid = val.parse().unwrap_or(0);
                    }
                }
                gids.push(gid);
                skip_element(reader)?;
            }
            Ok(Event::Start(_)) => {
                skip_element(reader)?;
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"data" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    if mode == Some(true) {
        // CSV path: parse the accumulated text.
        gids.clear();
        for tok in csv_buf.split(',') {
            let t = tok.trim();
            if !t.is_empty() {
                let g: u32 = t.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "tile gid".to_string(),
                    value: t.to_string(),
                })?;
                gids.push(g);
            }
        }
    }

    Ok(gids)
}

/// Read all text content until the closing `end_tag`, consuming any nested
/// elements (not expected in data/text nodes).
fn read_text_content(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
) -> Result<String, TiledParseError> {
    let mut buf = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Text(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                buf.push_str(&text);
            }
            Ok(Event::CData(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                buf.push_str(&text);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == end_tag => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(buf)
}

/// Skip all events until the matching closing tag for the currently-open
/// element. Call after reading a `Start` event you want to discard.
fn skip_element(reader: &mut Reader<&[u8]>) -> Result<(), TiledParseError> {
    let mut depth = 1usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(_)) => depth += 1,
            Ok(Event::End(_)) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(())
}

fn parse_orientation(s: &str) -> Result<Orientation, TiledParseError> {
    match s {
        "orthogonal" => Ok(Orientation::Orthogonal),
        "isometric" => Ok(Orientation::Isometric),
        "staggered" => Ok(Orientation::Staggered),
        "hexagonal" => Ok(Orientation::Hexagonal),
        other => Err(TiledParseError::InvalidValue {
            field: "map.orientation".to_string(),
            value: other.to_string(),
        }),
    }
}

fn parse_render_order(s: &str) -> Result<RenderOrder, TiledParseError> {
    match s {
        "right-down" => Ok(RenderOrder::RightDown),
        "right-up" => Ok(RenderOrder::RightUp),
        "left-down" => Ok(RenderOrder::LeftDown),
        "left-up" => Ok(RenderOrder::LeftUp),
        other => Err(TiledParseError::InvalidValue {
            field: "map.renderorder".to_string(),
            value: other.to_string(),
        }),
    }
}

fn req_u32(v: &Value, field: &str) -> Result<u32, TiledParseError> {
    v.get(field)
        .and_then(|x| x.as_u64())
        .map(|n| n as u32)
        .ok_or_else(|| TiledParseError::MissingField(field.to_string()))
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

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

use std::collections::BTreeMap;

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

pub(crate) mod json;
pub(crate) mod xml;

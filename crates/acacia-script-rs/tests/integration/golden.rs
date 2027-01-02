//! Mirrors of the managed persistence test types in `SerializationGoldenTests.Persistence.cs`,
//! shared by the tree interop suite and the persistence interop suite.

use acacia_core::{Asset, AssetRef, Quaternion, Resource};
use acacia_script_rs::script::serializable;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// The texture marker the save's portrait reference names.
pub struct GoldenTexture;
impl Resource for GoldenTexture {}

impl Asset for GoldenTexture {
    const TYPE_NAME: &'static str = "test.texture";
}

/// The managed `[Options] GoldenOptions`.
#[serializable(name = "Acacia.Engine.Tests.GoldenOptions")]
#[derive(Debug, PartialEq)]
pub struct GoldenOptions {
    pub master_volume: f32,
    pub quality: String,
}

impl Default for GoldenOptions {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            quality: String::from("high"),
        }
    }
}

/// The options the managed suite writes into `persistence/options.aval`.
pub fn golden_options() -> GoldenOptions {
    GoldenOptions {
        master_volume: 0.5,
        quality: String::from("ultra"),
    }
}

/// The managed `GoldenSave`.
#[serializable(name = "Acacia.Engine.Tests.GoldenSave")]
#[derive(Debug, Default)]
pub struct GoldenSave {
    pub level: String,
    pub stats: GoldenStats,
    pub flags: HashMap<String, bool>,
    pub built: HashSet<String>,
    pub portrait: AssetRef<GoldenTexture>,
    pub facing: Quaternion,
}

/// The managed `GoldenStats` struct.
#[serializable(name = "Acacia.Engine.Tests.GoldenStats")]
#[derive(Debug, Default, PartialEq)]
pub struct GoldenStats {
    pub health: i32,
    pub xp: f64,
}

/// The save the managed suite writes into `persistence/save.aval`.
pub fn golden_save() -> GoldenSave {
    GoldenSave {
        level: String::from("forest"),
        stats: GoldenStats { health: 80, xp: 42.25 },
        flags: HashMap::from([(String::from("met_king"), true), (String::from("saw_ending"), false)]),
        built: HashSet::from([String::from("mill"), String::from("forge")]),
        portrait: AssetRef::from_uuid(Uuid::parse_str("6f9619ff-8b86-d011-b42d-00cf4fc964ff").expect("uuid")),
        facing: Quaternion::IDENTITY,
    }
}

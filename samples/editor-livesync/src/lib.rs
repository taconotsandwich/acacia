//! Shared message types for the editor <-> game live-sync sample.
//!
//! These are the four "scene delta" `NetMessage` types the editor pushes
//! to the running game on every CLI command:
//!
//! - [`MoveEntity`]: drag an entity to a new position.
//! - [`SpawnEntity`]: instantiate a prefab by name with a fresh id.
//! - [`DeleteEntity`]: remove an entity from the scene.
//! - [`SetProperty`]: generic key/value property update with a JSON value.
//!
//! Channel: all four ride `ReliableOrdered`. The editor wants
//! "see what you just did, in the order you did it" semantics; HoL blocking
//! on a 1-1 local link is fine for an editor preview.
//!
//! Wire stability: `NetMessage::type_id()` is derived from
//! `module_path!() :: type_name`, so as long as this crate keeps the same
//! crate name and module path the wire ids remain stable across builds.

use serde::{Deserialize, Serialize};

use acacia_net::NetMessage;

/// Logical id for an entity in the editor scene. Just a `u64` for the demo;
/// a real editor would use whatever entity-id type its scene graph picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EntityId(pub u64);

/// 3D position. Mirrors `glam::Vec3` shape without taking a glam dep on the
/// sample (the core API does not require glam; the dogfood should not
/// either).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
}

/// Editor moved an entity. Game applies `world[id].position = position`.
#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
pub struct MoveEntity {
    pub id: EntityId,
    pub position: Vec3,
}

/// Editor spawned an entity from a prefab. Game records the prefab name
/// alongside a default-zero position.
#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
pub struct SpawnEntity {
    pub id: EntityId,
    pub prefab: String,
}

/// Editor deleted an entity. Game removes it from the in-memory world.
#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
pub struct DeleteEntity {
    pub id: EntityId,
}

/// Generic property update: `key` is the property name, `value_json` is the
/// JSON-encoded value. Lets us exercise a "long tail" of editor-only edits
/// without inflating the message type table.
#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
pub struct SetProperty {
    pub id: EntityId,
    pub key: String,
    pub value_json: String,
}

// ---------------------------------------------------------------------------
// In-memory "world" used by the game binary.
// ---------------------------------------------------------------------------

/// What the game tracks for a single entity. Pure data; no ECS involved.
#[derive(Debug, Clone)]
pub struct EntityState {
    pub prefab: String,
    pub position: Vec3,
    pub properties: std::collections::HashMap<String, String>,
}

impl EntityState {
    pub fn new(prefab: impl Into<String>) -> Self {
        Self {
            prefab: prefab.into(),
            position: Vec3::new(0.0, 0.0, 0.0),
            properties: std::collections::HashMap::new(),
        }
    }
}

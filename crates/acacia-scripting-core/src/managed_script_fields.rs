use alloc::string::String;

use acacia_binary::Table;
use acacia_core::Entity;
use acacia_ecs::{Resource, World};

use crate::field_map::FieldBlobEntry;

pub struct ScriptFieldSnapshotError {
    pub script: String,
    pub message: String,
}

#[derive(Clone, Copy)]
pub struct ManagedScriptFieldReaders {
    pub collect: fn(&World, Entity) -> Result<Table, ScriptFieldSnapshotError>,
    pub collect_dynamic: fn(&World, Entity, &FieldBlobEntry, &mut Table) -> Result<(), String>,
}

impl Resource for ManagedScriptFieldReaders {}

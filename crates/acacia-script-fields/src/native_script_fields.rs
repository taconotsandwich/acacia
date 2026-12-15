use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use core::fmt;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};

use acacia_binary::{Table, Value};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeScriptReadError {
    CaptureFailed(String),
    MissingCapture,
}

impl fmt::Display for NativeScriptReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CaptureFailed(message) => f.write_str(message),
            Self::MissingCapture => f.write_str("native script has no generated field capture"),
        }
    }
}

impl core::error::Error for NativeScriptReadError {}

// Internal storage bridge: node persistence cannot depend on a script backend.
pub type NativeScriptReadFn =
    dyn Fn(&World, Entity, ComponentTypeId) -> Result<Vec<(String, Value)>, NativeScriptReadError> + Send + Sync;

#[derive(Clone)]
pub struct NativeScriptFieldReader {
    pub name: String,
    /// Each renamed field's key and the keys it was authored under before, in
    /// the order an authored read tries them.
    pub former_names: Vec<(String, Vec<String>)>,
    pub capture: Arc<NativeScriptReadFn>,
}

impl NativeScriptFieldReader {
    /// Move a value `table` holds under a renamed field's former key to the
    /// field's own key, the way the field reads it: its own key wins, else the
    /// first former key stored. Every former key is removed.
    pub fn rename_former_keys(&self, table: &mut Table) {
        for (name, former_names) in &self.former_names {
            for former in former_names {
                if let Some(value) = table.remove(former) {
                    table.entry(name.clone()).or_insert(value);
                }
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct NativeScriptFieldReaders(pub BTreeMap<ComponentTypeId, NativeScriptFieldReader>);

impl Resource for NativeScriptFieldReaders {}

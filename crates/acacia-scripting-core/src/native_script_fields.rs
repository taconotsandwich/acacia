use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};

use crate::AuthoredValue;

// Internal storage bridge: node persistence cannot depend on a script backend.
pub type NativeScriptReadFn = dyn Fn(&World, Entity, ComponentTypeId) -> Result<Vec<(String, AuthoredValue)>, String>
    + Send
    + Sync;

#[derive(Clone)]
pub struct NativeScriptFieldReader {
    pub name: String,
    pub capture: Arc<NativeScriptReadFn>,
}

#[derive(Clone, Default)]
pub struct NativeScriptFieldReaders(pub BTreeMap<ComponentTypeId, NativeScriptFieldReader>);

impl Resource for NativeScriptFieldReaders {}

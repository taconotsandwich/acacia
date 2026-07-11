use std::collections::{HashMap, HashSet};

use acacia_core::ComponentTypeId;
use acacia_ecs::world::World;

/// Pending script field data from node file load.
///
/// Maps script type name -> serialized byte blob of that script's field values.
/// Attached to entities during node load when the `.acacia` file contains
/// `[node.scripts.ScriptName]` tables. Consumed by the scripting system when
/// scripts are actually attached to entities, then removed.
#[derive(Debug, Clone, Default)]
pub struct PendingScriptFields {
    /// Script type name -> byte blob (e.g. "EnemyAI" -> serialized field data)
    pub scripts: HashMap<String, Vec<u8>>,
    materialized_scripts: HashSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingScriptFieldOrigin {
    AuthoredToml,
    MaterializedBlob,
}

impl PendingScriptFields {
    pub fn insert_authored(&mut self, name: String, bytes: Vec<u8>) {
        self.materialized_scripts.remove(&name);
        self.scripts.insert(name, bytes);
    }

    pub fn insert_materialized(&mut self, name: String, bytes: Vec<u8>) {
        self.materialized_scripts.insert(name.clone());
        self.scripts.insert(name, bytes);
    }

    pub fn origin(&self, name: &str) -> Option<PendingScriptFieldOrigin> {
        self.scripts.get(name)?;
        Some(if self.materialized_scripts.contains(name) {
            PendingScriptFieldOrigin::MaterializedBlob
        } else {
            PendingScriptFieldOrigin::AuthoredToml
        })
    }

    /// Register `PendingScriptFields` on `world` with deep-clone glue.
    ///
    /// This component owns a `HashMap<String, Vec<u8>>`, so it must be
    /// registered with a real clone function. Cloning an entity that still
    /// carries `PendingScriptFields` -- the window between spawn/instantiate and
    /// the first attach pass -- would otherwise raw-memcpy the map and alias its
    /// owning pointers: a double-free when both entities drop, or shared
    /// mutation. Registering the clone glue makes the clone deep-copy the map
    /// into independent storage instead.
    ///
    /// Registration is idempotent, but the *first* registration for a type id
    /// fixes its clone glue and a later plain registration does not upgrade it.
    /// Every site that may register this component therefore routes through here
    /// so the glue is guaranteed regardless of which site runs first.
    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_clonable_component::<PendingScriptFields>("PendingScriptFields")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_empty() {
        let p = PendingScriptFields::default();
        assert!(p.scripts.is_empty());
    }

    #[test]
    fn stores_and_retrieves_script_data() {
        let mut p = PendingScriptFields::default();
        let blob = vec![0x42, 0x00, 0x80, 0xBF];
        p.scripts.insert("EnemyAI".to_string(), blob.clone());
        assert_eq!(p.scripts.get("EnemyAI").unwrap(), &blob);
        assert_eq!(
            p.origin("EnemyAI"),
            Some(PendingScriptFieldOrigin::AuthoredToml)
        );
        p.insert_materialized("Clone".to_string(), blob);
        assert_eq!(
            p.origin("Clone"),
            Some(PendingScriptFieldOrigin::MaterializedBlob)
        );
    }
}

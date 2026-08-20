use std::collections::{HashMap, HashSet};

use acacia_core::ComponentTypeId;
use acacia_ecs::world::World;

/// Pending binary script-field data from node loading.
///
/// Maps script type name to the engine's binary field payload for that script.
/// Attached to entities during node load when the `.acacia` file contains
/// `[node.scripts.ScriptName]` tables. Consumed by the scripting system when
/// scripts are actually attached to entities, then removed.
#[derive(Debug, Clone, Default)]
pub struct PendingScriptFields {
    /// Script type name -> byte blob (e.g. "EnemyAI" -> serialized field data)
    pub scripts: HashMap<String, Vec<u8>>,
    #[cfg(feature = "managed-data")]
    materialized_scripts: HashSet<String>,
    #[cfg(feature = "managed-data")]
    existing_native_scripts: HashSet<String>,
    disabled_scripts: HashSet<String>,
}

impl acacia_ecs::Component for PendingScriptFields {
    fn name() -> &'static str {
        PENDING_SCRIPT_FIELDS_COMPONENT_NAME
    }
}

/// The name `PendingScriptFields` is registered as an ECS component under. Both
/// the registration ([`PendingScriptFields::register`]) and any consumer that
/// resolves the column by name (e.g. the native Rust-script attach router) use
/// this one const so the seam never drifts.
pub const PENDING_SCRIPT_FIELDS_COMPONENT_NAME: &str = "PendingScriptFields";

#[cfg(feature = "managed-data")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingScriptFieldOrigin {
    AuthoredFields,
    MaterializedBlob,
    ExistingNativeStorage,
}

impl PendingScriptFields {
    pub fn insert_authored_fields(&mut self, name: String, bytes: Vec<u8>) {
        self.insert_authored_fields_with_enabled(name, bytes, true);
    }

    pub fn insert_authored_fields_with_enabled(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        enabled: bool,
    ) {
        #[cfg(feature = "managed-data")]
        {
            self.materialized_scripts.remove(&name);
            self.existing_native_scripts.remove(&name);
        }
        self.set_enabled_state(&name, enabled);
        self.scripts.insert(name, bytes);
    }

    #[cfg(feature = "managed-data")]
    pub fn insert_materialized(&mut self, name: String, bytes: Vec<u8>) {
        self.insert_materialized_with_enabled(name, bytes, true);
    }

    #[cfg(feature = "managed-data")]
    pub fn insert_materialized_with_enabled(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        enabled: bool,
    ) {
        self.existing_native_scripts.remove(&name);
        self.materialized_scripts.insert(name.clone());
        self.set_enabled_state(&name, enabled);
        self.scripts.insert(name, bytes);
    }

    #[cfg(feature = "managed-data")]
    pub fn insert_existing_native(&mut self, name: String) {
        self.materialized_scripts.remove(&name);
        self.existing_native_scripts.insert(name.clone());
        self.disabled_scripts.remove(&name);
        self.scripts.insert(name, Vec::new());
    }

    pub fn is_enabled(&self, name: &str) -> Option<bool> {
        self.scripts
            .contains_key(name)
            .then(|| !self.disabled_scripts.contains(name))
    }

    pub fn set_enabled(&mut self, name: &str, enabled: bool) -> bool {
        if !self.scripts.contains_key(name) {
            return false;
        }
        self.set_enabled_state(name, enabled);
        true
    }

    fn set_enabled_state(&mut self, name: &str, enabled: bool) {
        if enabled {
            self.disabled_scripts.remove(name);
        } else {
            self.disabled_scripts.insert(name.to_owned());
        }
    }

    #[cfg(feature = "managed-data")]
    pub fn origin(&self, name: &str) -> Option<PendingScriptFieldOrigin> {
        self.scripts.get(name)?;
        Some(if self.existing_native_scripts.contains(name) {
            PendingScriptFieldOrigin::ExistingNativeStorage
        } else if self.materialized_scripts.contains(name) {
            PendingScriptFieldOrigin::MaterializedBlob
        } else {
            PendingScriptFieldOrigin::AuthoredFields
        })
    }

    pub fn remove(&mut self, name: &str) -> Option<Vec<u8>> {
        #[cfg(feature = "managed-data")]
        {
            self.materialized_scripts.remove(name);
            self.existing_native_scripts.remove(name);
        }
        self.disabled_scripts.remove(name);
        self.scripts.remove(name)
    }

    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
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
        world.register_clonable_component::<PendingScriptFields>(
            PENDING_SCRIPT_FIELDS_COMPONENT_NAME,
        )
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
    fn authored_enabled_state_tracks_replace_and_remove() {
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields_with_enabled("Disabled".to_string(), Vec::new(), false);
        assert_eq!(pending.is_enabled("Disabled"), Some(false));
        pending.insert_authored_fields("Disabled".to_string(), vec![1]);
        assert_eq!(pending.is_enabled("Disabled"), Some(true));
        assert_eq!(pending.remove("Disabled"), Some(vec![1]));
        assert_eq!(pending.is_enabled("Disabled"), None);
    }

    #[test]
    #[cfg(feature = "managed-data")]
    fn stores_and_retrieves_script_data() {
        let mut p = PendingScriptFields::default();
        let blob = vec![0x42, 0x00, 0x80, 0xBF];
        p.scripts.insert("EnemyAI".to_string(), blob.clone());
        assert_eq!(p.scripts.get("EnemyAI").unwrap(), &blob);
        assert_eq!(
            p.origin("EnemyAI"),
            Some(PendingScriptFieldOrigin::AuthoredFields)
        );
        p.insert_materialized("Clone".to_string(), blob.clone());
        assert_eq!(
            p.origin("Clone"),
            Some(PendingScriptFieldOrigin::MaterializedBlob)
        );
        p.insert_existing_native("Reload".to_string());
        assert!(p.scripts["Reload"].is_empty());
        assert_eq!(
            p.origin("Reload"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert_eq!(p.remove("Reload"), Some(Vec::new()));
        assert_eq!(p.origin("Reload"), None);
        assert_eq!(p.remove("Clone"), Some(blob));
        assert_eq!(p.origin("Clone"), None);
        assert!(!p.is_empty());
        assert_eq!(p.remove("EnemyAI"), Some(vec![0x42, 0x00, 0x80, 0xBF]));
        assert!(p.is_empty());
    }

    #[test]
    #[cfg(feature = "managed-data")]
    fn enabled_state_tracks_insert_replace_and_remove() {
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields_with_enabled("Disabled".to_string(), Vec::new(), false);
        assert_eq!(pending.is_enabled("Disabled"), Some(false));

        pending.insert_materialized("Disabled".to_string(), vec![1]);
        assert_eq!(pending.is_enabled("Disabled"), Some(true));

        pending.insert_materialized_with_enabled("Disabled".to_string(), vec![2], false);
        assert_eq!(pending.is_enabled("Disabled"), Some(false));
        assert_eq!(pending.remove("Disabled"), Some(vec![2]));
        assert_eq!(pending.is_enabled("Disabled"), None);
    }
}

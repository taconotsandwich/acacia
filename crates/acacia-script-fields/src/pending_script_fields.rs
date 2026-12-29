use acacia_core::__private::collections::{HashMap, HashSet};
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

#[cfg(feature = "managed-data")]
use crate::field_map::LiveScriptFieldTypes;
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
    #[cfg(feature = "managed-data")]
    live_field_scripts: HashMap<String, LiveScriptFieldTypes>,
    disabled_scripts: HashSet<String>,
}

impl acacia_ecs::Component for PendingScriptFields {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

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

    pub fn insert_authored_fields_with_enabled(&mut self, name: String, bytes: Vec<u8>, enabled: bool) {
        #[cfg(feature = "managed-data")]
        {
            self.materialized_scripts.remove(&name);
            self.existing_native_scripts.remove(&name);
            self.live_field_scripts.remove(&name);
        }
        self.set_enabled_state(&name, enabled);
        self.scripts.insert(name, bytes);
    }

    /// Records the fields a running script held, by field name, as authored
    /// fields are, together with each field's previous type in memory only.
    /// A number in them may be infinite or NaN, which an authored record may
    /// not hold.
    #[cfg(feature = "managed-data")]
    pub fn insert_live_fields_with_enabled(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        enabled: bool,
        field_types: LiveScriptFieldTypes,
    ) {
        self.insert_authored_fields_with_enabled(name.clone(), bytes, enabled);
        self.live_field_scripts.insert(name, field_types);
    }

    #[cfg(feature = "managed-data")]
    pub fn insert_materialized(&mut self, name: String, bytes: Vec<u8>) {
        self.insert_materialized_with_enabled(name, bytes, true);
    }

    #[cfg(feature = "managed-data")]
    pub fn insert_materialized_with_enabled(&mut self, name: String, bytes: Vec<u8>, enabled: bool) {
        self.existing_native_scripts.remove(&name);
        self.live_field_scripts.remove(&name);
        self.materialized_scripts.insert(name.clone());
        self.set_enabled_state(&name, enabled);
        self.scripts.insert(name, bytes);
    }

    #[cfg(feature = "managed-data")]
    pub fn insert_existing_native(&mut self, name: String) {
        self.materialized_scripts.remove(&name);
        self.live_field_scripts.remove(&name);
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

    /// Whether the record of `name` holds the fields of a running script.
    #[cfg(feature = "managed-data")]
    pub fn holds_live_fields(&self, name: &str) -> bool {
        self.live_field_scripts.contains_key(name)
    }

    /// The old field types of the running script `name`, when its record holds
    /// live fields.
    #[cfg(feature = "managed-data")]
    pub fn live_field_types(&self, name: &str) -> Option<&LiveScriptFieldTypes> {
        self.live_field_scripts.get(name)
    }

    pub fn remove(&mut self, name: &str) -> Option<Vec<u8>> {
        #[cfg(feature = "managed-data")]
        {
            self.materialized_scripts.remove(name);
            self.existing_native_scripts.remove(name);
            self.live_field_scripts.remove(name);
        }
        self.disabled_scripts.remove(name);
        self.scripts.remove(name)
    }

    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }

    /// Register `PendingScriptFields` on `world` under its shared name.
    ///
    /// The type is declared copy, so cloning an entity that still carries it --
    /// the window between spawn/instantiate and the first attach pass --
    /// deep-copies the map into independent storage through `Clone`.
    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_component::<PendingScriptFields>(PENDING_SCRIPT_FIELDS_COMPONENT_NAME)
    }
}

#[cfg(test)]
#[path = "tests/pending_script_fields/mod.rs"]
mod tests;

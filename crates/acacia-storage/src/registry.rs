use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acacia_core::{PersistenceError, PersistenceFieldSchema, PersistenceTypeSchema, Resource};
use acacia_tree::TreeObject;

#[derive(Default)]
struct RegistryState {
    options: BTreeMap<String, PersistenceTypeSchema>,
    saves: BTreeMap<String, PersistenceTypeSchema>,
}

/// Registry of save and options schemas for reflection, editor settings, and save browsing.
#[derive(Clone, Default)]
pub struct PersistenceRegistry {
    state: Arc<Mutex<RegistryState>>,
}

impl Resource for PersistenceRegistry {}

impl PersistenceRegistry {
    /// Create an empty persistence registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a [`PersistenceTypeSchema`] from a `#[serializable]` [`TreeObject`] type.
    pub fn schema_for<T: TreeObject>(options_type_id: Option<u64>) -> PersistenceTypeSchema {
        let fields = T::FIELDS
            .iter()
            .map(|(name, type_name)| PersistenceFieldSchema::new(*name, *type_name))
            .collect();
        PersistenceTypeSchema::new(T::NAME, T::SIMPLE_NAME, options_type_id, fields)
    }

    /// Register an options type and its schema, also making it visible as a save schema.
    pub fn register_options<T: TreeObject>(
        &self,
        type_id: u64,
        schema: PersistenceTypeSchema,
    ) -> Result<(), PersistenceError> {
        self.register_options_schema(type_id, schema)
    }

    /// Register a save type and its schema.
    pub fn register_save<T: TreeObject>(&self, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        self.register_save_schema(schema)
    }

    /// Register an options schema directly by type id and schema record.
    pub fn register_options_schema(
        &self,
        type_id: u64,
        mut schema: PersistenceTypeSchema,
    ) -> Result<(), PersistenceError> {
        acacia_core::persistence::validate_persistence_name(&schema.name, "A persistence schema name")?;
        if schema.options_type_id.is_none() {
            schema.options_type_id = Some(type_id);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| PersistenceError::InvalidData("persistence registry lock poisoned".to_string()))?;
        let name = schema.name.clone();
        state.options.insert(name.clone(), schema.clone());
        state.saves.entry(name).or_insert(schema);
        Ok(())
    }

    /// Register a save schema directly by schema record.
    pub fn register_save_schema(&self, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        acacia_core::persistence::validate_persistence_name(&schema.name, "A persistence schema name")?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| PersistenceError::InvalidData("persistence registry lock poisoned".to_string()))?;
        state.saves.insert(schema.name.clone(), schema);
        Ok(())
    }

    /// Every registered options schema, sorted by canonical name.
    pub fn get_options_schemas(&self) -> Vec<PersistenceTypeSchema> {
        self.state
            .lock()
            .map(|state| state.options.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Every registered save schema, sorted by canonical name.
    pub fn get_save_schemas(&self) -> Vec<PersistenceTypeSchema> {
        self.state
            .lock()
            .map(|state| state.saves.values().cloned().collect())
            .unwrap_or_default()
    }
}

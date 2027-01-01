//! Persistence schema registry handle for Rust scripts.

use alloc::vec::Vec;

use acacia_core::{PersistenceError, PersistenceTypeSchema};

use acacia_tree::TreeObject;

use super::ReachedStore;

/// The persistence schema registry of the world's persistence store, which
/// [`PersistenceSeam::with_views`](super::PersistenceSeam::with_views) hands the editor.
/// It holds the store, not the world, so it may move to any thread.
#[derive(Clone)]
pub struct PersistenceRegistry {
    store: ReachedStore,
}

impl PersistenceRegistry {
    pub(super) fn new(store: ReachedStore) -> Self {
        Self { store }
    }

    /// Register an options type and its schema.
    pub fn register_options<T: TreeObject>(
        &self,
        type_id: u64,
        schema: PersistenceTypeSchema,
    ) -> Result<(), PersistenceError> {
        self.store.get()?.register_options_schema(type_id, schema)
    }

    /// Register a save type and its schema.
    pub fn register_save<T: TreeObject>(&self, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        self.store.get()?.register_save_schema(schema)
    }

    /// Every registered options schema, sorted by canonical name.
    pub fn get_options_schemas(&self) -> Result<Vec<PersistenceTypeSchema>, PersistenceError> {
        Ok(self.store.get()?.get_options_schemas())
    }

    /// Every registered save schema, sorted by canonical name.
    pub fn get_save_schemas(&self) -> Result<Vec<PersistenceTypeSchema>, PersistenceError> {
        Ok(self.store.get()?.get_save_schemas())
    }
}

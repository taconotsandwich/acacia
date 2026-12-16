//! Persistence schema registry view for Rust scripts.

use alloc::vec::Vec;

use acacia_core::{PersistenceError, PersistenceTypeSchema};
use acacia_ecs::World;

use acacia_tree::TreeObject;

use super::PersistenceSeam;

/// The persistence schema registry of the world's persistence store, from
/// [`ScriptCtx::persistence_registry`](crate::ctx::ScriptCtx::persistence_registry).
pub struct PersistenceRegistry<'a> {
    seam: PersistenceSeam,
    world: &'a World,
}

impl<'a> PersistenceRegistry<'a> {
    pub(super) fn new(seam: PersistenceSeam, world: &'a World) -> Self {
        Self { seam, world }
    }

    /// Register an options type and its schema.
    pub fn register_options<T: TreeObject>(
        &self,
        type_id: u64,
        schema: PersistenceTypeSchema,
    ) -> Result<(), PersistenceError> {
        self.seam.register_options_schema(self.world, type_id, schema)
    }

    /// Register a save type and its schema.
    pub fn register_save<T: TreeObject>(&self, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        self.seam.register_save_schema(self.world, schema)
    }

    /// Every registered options schema, sorted by canonical name.
    pub fn get_options_schemas(&self) -> Result<Vec<PersistenceTypeSchema>, PersistenceError> {
        let mut out = Vec::new();
        self.seam.get_options_schemas(self.world, &mut out)?;
        Ok(out)
    }

    /// Every registered save schema, sorted by canonical name.
    pub fn get_save_schemas(&self) -> Result<Vec<PersistenceTypeSchema>, PersistenceError> {
        let mut out = Vec::new();
        self.seam.get_save_schemas(self.world, &mut out)?;
        Ok(out)
    }
}

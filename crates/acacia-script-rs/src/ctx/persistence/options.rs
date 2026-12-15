//! Options documents for Rust scripts: the managed `Options` calls, on the same
//! store.

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use acacia_ecs::World;

use crate::tree::{self, LoadMode, Table, TreeObject, VERSION_KEY};

use super::{PersistenceError, PersistenceSeam, require_name};

/// The options documents of the world's persistence store, from
/// [`ScriptCtx::options`](crate::ScriptCtx::options).
///
/// A type's document is the value tree it writes, kept under its
/// [`TreeObject::TYPE_ID`], the id the managed `Options` derives from the same
/// name, so either language reads the options the other saved.
///
/// Unlike the managed `Options`, nothing here keeps a live instance: every
/// [`get`](Self::get) reads the store, and no change is announced.
pub struct OptionsStore<'a> {
    seam: PersistenceSeam,
    world: &'a World,
}

impl<'a> OptionsStore<'a> {
    pub(super) fn new(seam: PersistenceSeam, world: &'a World) -> Self {
        Self { seam, world }
    }

    /// The stored options of `T`, read Strict. When none are stored,
    /// `T::default()`, saved first, as the managed `Options.Get` does.
    pub fn get<T: TreeObject>(&self) -> Result<T, PersistenceError> {
        let mut bytes = Vec::new();
        if self.seam.read_options(self.world, T::TYPE_ID, &mut bytes)? {
            return Ok(tree::read(&bytes, LoadMode::Strict)?);
        }
        self.reset()
    }

    /// Save `options` as the options of `T`. Writing runs the type's
    /// before-save hook, hence `&mut`.
    pub fn save<T: TreeObject>(&self, options: &mut T) -> Result<(), PersistenceError> {
        let bytes = tree::write(options)?;
        self.seam.write_options(self.world, T::TYPE_ID, &bytes)
    }

    /// Save `T::default()` as the options of `T` and hand it back.
    pub fn reset<T: TreeObject>(&self) -> Result<T, PersistenceError> {
        let mut defaults = T::default();
        self.save(&mut defaults)?;
        Ok(defaults)
    }

    /// Set the stored field `field` of `options` back to the value
    /// `T::default()` holds there, then save `options`.
    ///
    /// `field` is the stored key, as the managed `Options.Reset(fieldName)`
    /// takes it.
    pub fn reset_field<T: TreeObject>(&self, options: &mut T, field: &str) -> Result<(), PersistenceError> {
        require_name(field, "An options field name")?;
        let mut defaults = tree::write_table(&mut T::default())?;
        let value = defaults
            .remove(field)
            .ok_or_else(|| PersistenceError::InvalidArgument(format!("{} stores no field '{field}'.", T::NAME)))?;
        let mut one = Table::new();
        one.insert(field.to_string(), value);
        // The current version, so an upgrade does not take the one field for an
        // older tree.
        if let Some(version) = defaults.remove(VERSION_KEY) {
            one.insert(VERSION_KEY.to_string(), version);
        }
        tree::read_table_into(&one, options, LoadMode::Strict)?;
        self.save(options)
    }
}

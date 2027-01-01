//! Options documents for Rust scripts: the managed `Options` calls, on the same
//! store.

use alloc::format;
use alloc::string::ToString;
use alloc::sync::Arc;

use acacia_core::OptionsChangedHandle;
use acacia_core::persistence::validate_persistence_name;

use acacia_tree::{LoadMode, Table, TreeObject, VERSION_KEY};

use super::{PersistenceError, RawOptionsChangedHandler, ReachedStore, SaveTask};

/// An options type: what `#[options]` marks, as C#'s `[Options]` does. The
/// options calls take only these types.
pub trait OptionsType: TreeObject {}

/// The options documents of the world's persistence store, from
/// [`ScriptCtx::options`](crate::ctx::ScriptCtx::options).
///
/// A type's document is the value tree it writes, kept under its
/// [`TreeObject::TYPE_ID`], the id the managed `Options` derives from the same
/// name, so either language reads the options the other saved.
///
/// Reads come from the store's cache and never write. A save updates the
/// cache at once, so the next read returns it, and hands back the
/// [`SaveTask`] of the write that puts it on disk. Dropping the task leaves
/// the write running; the engine logs a write that fails.
///
/// The handle holds the store, not the world: clone it and use it on any
/// thread. Every clone reads and saves through the store's one cache.
#[derive(Clone)]
pub struct Options {
    store: ReachedStore,
}

impl Options {
    pub(super) fn new(store: ReachedStore) -> Self {
        Self { store }
    }

    /// The caller's own copy of the stored options of `T`, read Strict, or
    /// `T::default()` when none are stored. Nothing is written, and a change to
    /// the copy reaches the store only through [`Self::save`].
    pub fn get<T: OptionsType>(&self) -> Result<T, PersistenceError> {
        match self.store.get()?.load_options(T::TYPE_ID)? {
            Some(bytes) => Ok(acacia_tree::read(&bytes, LoadMode::Strict)?),
            None => Ok(T::default()),
        }
    }

    /// Save `options` as the options of `T`. Writing runs the type's
    /// before-save hook, hence `&mut`.
    pub fn save<T: OptionsType>(&self, options: &mut T) -> Result<SaveTask<()>, PersistenceError> {
        let bytes = acacia_tree::write(options)?;
        self.store.get()?.save_options(T::TYPE_ID, bytes)
    }

    /// Save `T::default()` as the options of `T`.
    pub fn reset<T: OptionsType>(&self) -> Result<SaveTask<()>, PersistenceError> {
        self.save(&mut T::default())
    }

    /// Set one stored field of `T` back to the value `T::default()` holds
    /// there and save the updated options; [`Self::get`] returns them at once.
    ///
    /// `field_name` is the stored key, as the managed `Options.Reset(fieldName)`
    /// takes it.
    pub fn reset_field<T: OptionsType>(&self, field_name: &str) -> Result<SaveTask<()>, PersistenceError> {
        validate_persistence_name(field_name, "An options field name")?;
        let mut defaults = acacia_tree::write_table(&mut T::default())?;
        let value = defaults
            .remove(field_name)
            .ok_or_else(|| PersistenceError::InvalidArgument(format!("{} stores no field '{field_name}'.", T::NAME)))?;
        let mut one = Table::new();
        one.insert(field_name.to_string(), value);
        // The current version, so an upgrade does not take the one field for an
        // older tree.
        if let Some(version) = defaults.remove(VERSION_KEY) {
            one.insert(VERSION_KEY.to_string(), version);
        }
        let mut current = self.get::<T>()?;
        acacia_tree::read_table_into(&one, &mut current, LoadMode::Strict)?;
        self.save(&mut current)
    }

    /// Subscribe to the saves of `T`, by Rust or C#, resets among them.
    ///
    /// `handler` runs on the script thread in the frame after a save, once for
    /// all the saves of `T` in one frame, with the options as they are when it
    /// runs. Keep the handle to unsubscribe.
    pub fn on_changed<T: OptionsType + 'static>(
        &self,
        handler: impl Fn(&T) + Send + Sync + 'static,
    ) -> Result<OptionsChangedHandle, PersistenceError> {
        let raw: RawOptionsChangedHandler = Arc::new(move |bytes: &[u8]| {
            if let Ok(value) = acacia_tree::read::<T>(bytes, LoadMode::Strict) {
                handler(&value);
            }
        });
        Ok(self.store.get()?.on_options_changed(T::TYPE_ID, raw))
    }

    /// Remove the subscription [`Self::on_changed`] returned `handle` for,
    /// answering whether it was still there. Its handler does not run any more.
    pub fn remove_on_changed(&self, handle: OptionsChangedHandle) -> Result<bool, PersistenceError> {
        Ok(self.store.get()?.remove_options_changed(handle))
    }
}

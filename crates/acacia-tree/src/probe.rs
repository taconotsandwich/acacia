//! The hook probes the `#[serializable]` derive calls, so a type gets its
//! [`SerializationCallbacks`] and [`Upgradable`] hooks when it implements them, as the
//! managed generator finds `ISerializationCallbacks` and `IUpgradable` on a type.
//!
//! A probe call is written against `&Probe<T>`. The impl on `Probe<T>`, gated on the hook
//! trait, matches that receiver as it is; the impl on `&Probe<T>` needs one more autoref, so
//! method lookup takes it only when the gated impl's bound does not hold. That choice is made
//! at a concrete type, which the derive always has.

use crate::codec::TreeCodec;
use crate::error::TreeError;
use crate::reader::TreeReader;
use crate::upgrade::{SerializationCallbacks, Upgradable};
use crate::via_serde;
use acacia_binary::Table;
use core::marker::PhantomData;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The receiver of the probe calls for `T`.
pub struct Probe<T>(pub PhantomData<T>);

/// The before-save and after-load hooks of a type with [`SerializationCallbacks`].
pub trait CallbacksSlot<T> {
    fn before_save(&self, value: &mut T);
    fn after_load(&self, value: &mut T);
}

impl<T: SerializationCallbacks> CallbacksSlot<T> for Probe<T> {
    fn before_save(&self, value: &mut T) {
        value.on_before_save();
    }

    fn after_load(&self, value: &mut T) {
        value.on_after_load();
    }
}

/// The hooks of a type without [`SerializationCallbacks`]: none.
pub trait CallbacksFallback<T> {
    fn before_save(&self, value: &mut T);
    fn after_load(&self, value: &mut T);
}

impl<T> CallbacksFallback<T> for &Probe<T> {
    fn before_save(&self, _: &mut T) {}

    fn after_load(&self, _: &mut T) {}
}

/// The field reads and table end of an [`Upgradable`] type: a stored enum name that is not
/// a member leaves its field for the upgrade, and the upgrade sees every stored key instead
/// of a Strict read rejecting the unknown ones.
pub trait UpgradeSlot<T> {
    fn field<'a, F: TreeCodec>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError>;

    fn serde_field<'a, F: Serialize + DeserializeOwned>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError>;

    #[allow(clippy::too_many_arguments)]
    fn finish<'a>(
        &self,
        reader: &mut TreeReader<'a>,
        value: &mut T,
        from_version: i32,
        table: &'a Table,
        found: usize,
        known: &[&str],
        reference: bool,
    ) -> Result<(), TreeError>;
}

impl<T: Upgradable> UpgradeSlot<T> for Probe<T> {
    fn field<'a, F: TreeCodec>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError> {
        reader.upgradable_field(table, found, key, former, value)
    }

    fn serde_field<'a, F: Serialize + DeserializeOwned>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError> {
        via_serde::read_upgradable_field(reader, table, found, key, former, value)
    }

    fn finish<'a>(
        &self,
        reader: &mut TreeReader<'a>,
        value: &mut T,
        from_version: i32,
        table: &'a Table,
        _: usize,
        _: &[&str],
        reference: bool,
    ) -> Result<(), TreeError> {
        reader.upgrade(value, from_version, table, reference);
        Ok(())
    }
}

/// The field reads and table end of a type without [`Upgradable`]: plain reads, and a
/// Strict read fails on a key no field read.
pub trait UpgradeFallback<T> {
    fn field<'a, F: TreeCodec>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError>;

    fn serde_field<'a, F: Serialize + DeserializeOwned>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError>;

    #[allow(clippy::too_many_arguments)]
    fn finish<'a>(
        &self,
        reader: &mut TreeReader<'a>,
        value: &mut T,
        from_version: i32,
        table: &'a Table,
        found: usize,
        known: &[&str],
        reference: bool,
    ) -> Result<(), TreeError>;
}

impl<T> UpgradeFallback<T> for &Probe<T> {
    fn field<'a, F: TreeCodec>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError> {
        reader.field(table, found, key, former, value)
    }

    fn serde_field<'a, F: Serialize + DeserializeOwned>(
        &self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut F,
    ) -> Result<(), TreeError> {
        via_serde::read_field(reader, table, found, key, former, value)
    }

    fn finish<'a>(
        &self,
        reader: &mut TreeReader<'a>,
        _: &mut T,
        _: i32,
        table: &'a Table,
        found: usize,
        known: &[&str],
        reference: bool,
    ) -> Result<(), TreeError> {
        reader.end_table(table, found, known, reference)
    }
}

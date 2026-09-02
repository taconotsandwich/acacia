//! Registration straight from this binary's record slices, and the staging core
//! both registration paths share.
//!
//! A host learns about a plugin's Rust scripts in one of two shapes. Across the
//! plugin ABI it reads a [`ScriptManifest`](crate::abi::ScriptManifest): the
//! plugin leaks its records into `'static` arrays, publishes a pointer pair per
//! section, and the manifest path turns the pair back into a slice. When plugin
//! and host are one compilation graph there is no boundary to cross - the
//! `#[script]` and `#[data]` derives have already filled the
//! `SCRIPT_RECORD_BUILDERS` and `DATA_RECORD_BUILDERS` slices, so the records
//! can be built and staged where they are and the manifest is pure indirection.
//!
//! Both shapes end at the same place. [`ScriptRecords`] and [`DataRecords`] are
//! the seam: a borrowed run of records whose out-of-line spans are pledged
//! good, obtained either from a manifest section (its caller signed the
//! contract) or from the builder slices (the derive discharges it by
//! construction). Every validation, duplicate check, foreign-claim check and
//! all-or-nothing guarantee lives in the staging core below, so the two paths
//! accept and reject exactly the same records.

use alloc::borrow::ToOwned;

use acacia_core::__private::collections::HashMap;

use acacia_scripting_core::ScriptTypeId;

use crate::abi::{DataRecord, ScriptRecord};

use super::data_registry::build_entry as build_data_entry;
use super::manifest::build_entry;
use super::{
    DataTypeEntry, ForeignClaims, NativeDataRegistry, NativeScriptRegistry, RegistryError,
    ScriptTypeEntry,
};

// The linked-in record slices and the `Vec` the builders are walked into. Both
// arrive with the producer machinery: a host that only consumes manifests links
// this crate without the `plugin` feature and carries no slices to register.
#[cfg(feature = "plugin")]
use alloc::vec::Vec;

#[cfg(feature = "plugin")]
use crate::__private::{DATA_RECORD_BUILDERS, SCRIPT_RECORD_BUILDERS};

/// A borrowed run of [`ScriptRecord`]s whose out-of-line spans are known good:
/// every name, access-name, field-metadata, defaults and layout-claim pointer
/// covers its stated length in readable memory outliving the borrow, and every
/// recorded thunk is the real ABI thunk for the record's representation.
///
/// The pledge has exactly two sources, one per registration path, and the field
/// is visible to the registry module alone so no third one appears: the
/// manifest path builds a run beside its `from_raw_parts`, on the contract its
/// own caller signed, and the linked path builds one from the derive-emitted
/// builders of this very binary.
pub(in crate::registry) struct ScriptRecords<'a>(pub(in crate::registry) &'a [ScriptRecord]);

/// The data-asset twin of [`ScriptRecords`], carrying the same pledge over the
/// spans a [`DataRecord`] names (its type name, field metadata and defaults).
pub(in crate::registry) struct DataRecords<'a>(pub(in crate::registry) &'a [DataRecord]);

impl NativeScriptRegistry {
    /// Validate and own every record in `records` without mutating the registry.
    ///
    /// The staging core both registration paths run. It rejects a record whose
    /// callback mask disagrees with its thunk slots, whose name does not parse,
    /// or whose id is already claimed - by this registry, by this batch, or
    /// through the `foreign` cross-language seam - and hands back the staged
    /// table so the caller commits every record or none.
    pub(in crate::registry) fn stage_records(
        &self,
        records: ScriptRecords<'_>,
        foreign: Option<&dyn ForeignClaims>,
    ) -> Result<HashMap<ScriptTypeId, ScriptTypeEntry>, RegistryError> {
        let mut staged: HashMap<ScriptTypeId, ScriptTypeEntry> = HashMap::new();
        for record in records.0 {
            // SAFETY: `ScriptRecords` pledges every span this record names is
            // readable for its stated length and outlives the call.
            let entry = unsafe { build_entry(record) }?;
            let id = entry.type_id();

            // Rust-vs-Rust duplicate: check both the live table and this batch.
            let existing = self
                .get(id)
                .or_else(|| staged.get(&id))
                .map(|entry| entry.name().as_str().to_owned());
            if let Some(first) = existing {
                return Err(RegistryError::DuplicateScript {
                    id,
                    first,
                    second: entry.name().as_str().to_owned(),
                });
            }

            // Rust-vs-foreign (e.g. C#) collision via the seam.
            if let Some(foreign) = foreign {
                if let Some(claim) = foreign.claimant(id) {
                    return Err(RegistryError::ForeignCollision {
                        id,
                        rust_name: entry.name().as_str().to_owned(),
                        foreign_name: claim.name,
                        foreign_language: claim.language,
                    });
                }
            }

            staged.insert(id, entry);
        }

        Ok(staged)
    }
}

impl NativeDataRegistry {
    /// Validate and own every record in `records` without mutating the registry.
    ///
    /// The data-asset twin of
    /// [`NativeScriptRegistry::stage_records`], and shorter for the same reason
    /// the record is: a data type carries no callback mask and no declared
    /// access, and cross-language claims are a script concern.
    pub(in crate::registry) fn stage_records(
        &self,
        records: DataRecords<'_>,
    ) -> Result<HashMap<ScriptTypeId, DataTypeEntry>, RegistryError> {
        let mut staged = HashMap::new();
        for record in records.0 {
            // SAFETY: `DataRecords` pledges every span this record names is
            // readable for its stated length and outlives the call.
            let entry = unsafe { build_data_entry(record) }?;
            let id = entry.type_id();
            let existing = self
                .get(id)
                .or_else(|| staged.get(&id))
                .map(|entry: &DataTypeEntry| entry.name().as_str().to_owned());
            if let Some(first) = existing {
                return Err(RegistryError::DuplicateDataType {
                    id,
                    first,
                    second: entry.name().as_str().to_owned(),
                });
            }
            staged.insert(id, entry);
        }
        Ok(staged)
    }
}

#[cfg(feature = "plugin")]
impl NativeScriptRegistry {
    /// Register every `#[script]` type linked into this binary.
    ///
    /// The in-graph twin of [`register_manifest`](Self::register_manifest), and
    /// the whole of it: when plugin and host are one graph the manifest only
    /// leaks the same records into `'static` arrays, publishes a pointer pair,
    /// and reads it straight back. This path calls the derive-emitted builders
    /// in [`SCRIPT_RECORD_BUILDERS`] and stages what they return through the
    /// same core, so both paths accept and reject exactly the same records.
    ///
    /// It asks its caller for no contract, and needs none: every element of the
    /// slice is emitted by the `#[script]` derive and returns a record
    /// [`make_record`](crate::__private::make_record) assembled out of this
    /// binary's own `'static` name, field-metadata, defaults and layout-claim
    /// data, so the record-span pledge the staging core rests on is discharged
    /// by construction. Appending a builder by hand is already outside the
    /// contract of the `__private` module, which exists for the derive alone.
    ///
    /// `foreign` is the cross-language collision seam and validation is
    /// all-or-nothing, both exactly as in the manifest path.
    pub fn register_linked(
        &mut self,
        foreign: Option<&dyn ForeignClaims>,
    ) -> Result<(), RegistryError> {
        let staged = self.stage_linked(foreign)?;
        self.by_id.extend(staged);
        Ok(())
    }

    /// Validate and own this binary's linked-in script records without mutating
    /// the registry.
    pub(in crate::registry) fn stage_linked(
        &self,
        foreign: Option<&dyn ForeignClaims>,
    ) -> Result<HashMap<ScriptTypeId, ScriptTypeEntry>, RegistryError> {
        let built: Vec<ScriptRecord> = SCRIPT_RECORD_BUILDERS.iter().map(|build| build()).collect();
        self.stage_records(ScriptRecords(&built), foreign)
    }
}

#[cfg(feature = "plugin")]
impl NativeDataRegistry {
    /// Register every `#[data]` type linked into this binary.
    ///
    /// The data-asset twin of [`NativeScriptRegistry::register_linked`], on the
    /// same reasoning: the builders in [`DATA_RECORD_BUILDERS`] are emitted by
    /// the `#[data]` derive and return records
    /// [`make_data_record`](crate::__private::make_data_record) assembled out
    /// of this binary's own `'static` data. Host boot should use
    /// [`register_linked_native`] when script and data registries are populated
    /// together, so cross-kind identity collisions are caught before either
    /// table changes.
    pub fn register_linked(&mut self) -> Result<(), RegistryError> {
        let staged = self.stage_linked()?;
        self.by_id.extend(staged);
        Ok(())
    }

    /// Validate and own this binary's linked-in data records without mutating
    /// the registry.
    pub(in crate::registry) fn stage_linked(
        &self,
    ) -> Result<HashMap<ScriptTypeId, DataTypeEntry>, RegistryError> {
        let built: Vec<DataRecord> = DATA_RECORD_BUILDERS.iter().map(|build| build()).collect();
        self.stage_records(DataRecords(&built))
    }
}

/// Register both linked-in sections of this binary as one transaction.
///
/// The in-graph twin of
/// [`register_native_manifest`](super::register_native_manifest): it stages the
/// script and data slices through the same two staging paths, then commits both
/// tables through the same cross-kind collision check, so a script and a data
/// type that hash to one id are rejected before either table changes.
#[cfg(feature = "plugin")]
pub fn register_linked_native(
    scripts: &mut NativeScriptRegistry,
    data: &mut NativeDataRegistry,
    foreign: Option<&dyn ForeignClaims>,
) -> Result<(), RegistryError> {
    let staged_scripts = scripts.stage_linked(foreign)?;
    let staged_data = data.stage_linked()?;
    super::data_registry::commit_native(scripts, data, staged_scripts, staged_data)
}

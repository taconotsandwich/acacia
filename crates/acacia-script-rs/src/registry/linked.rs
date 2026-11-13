//! Registration straight from this binary's record slices, and the staging core
//! every registration path shares.
//!
//! Plugin and host are one compilation graph: the `#[script]` and `#[data]`
//! derives have already filled the `SCRIPT_RECORD_BUILDERS` and
//! `DATA_RECORD_BUILDERS` slices, so the records are built and staged where
//! they are.
//!
//! Every path ends at the same place: a borrowed run of records, obtained from
//! the builder slices or handed in by a caller that built its own. Every
//! validation, duplicate check, foreign-claim check and all-or-nothing
//! guarantee lives in the staging core below, so the paths accept and reject
//! exactly the same records.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::{HashMap, HashSet};

use acacia_scripting_core::ScriptTypeId;

use crate::registry::records::{DataRecord, ScriptRecord};

use super::data_registry::build_entry as build_data_entry;
use super::manifest::build_entry;
use super::{
    DataTypeEntry, ForeignClaims, NativeDataRegistry, NativeScriptRegistry, RegistryError,
    ScriptTypeEntry,
};

// The linked-in record slices arrive with the producer machinery: a host that
// only consumes records links this crate without the `plugin` feature and
// carries no slices to register.
#[cfg(feature = "plugin")]
use crate::__private::{DATA_RECORD_BUILDERS, SCRIPT_RECORD_BUILDERS};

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
        records: &[ScriptRecord],
        foreign: Option<&dyn ForeignClaims>,
    ) -> Result<HashMap<ScriptTypeId, ScriptTypeEntry>, RegistryError> {
        let mut staged: HashMap<ScriptTypeId, ScriptTypeEntry> = HashMap::new();
        for record in records {
            let entry = build_entry(record)?;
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
            if let Some(foreign) = foreign
                && let Some(claim) = foreign.claimant(id)
            {
                return Err(RegistryError::ForeignCollision {
                    id,
                    rust_name: entry.name().as_str().to_owned(),
                    foreign_name: claim.name,
                    foreign_language: claim.language,
                });
            }

            staged.insert(id, entry);
        }

        self.check_former_names(&staged, foreign)?;
        Ok(staged)
    }

    /// Reject a staged script's former name that a registered, staged or
    /// foreign script has, or that another Rust script already lists, so a
    /// scene storing it names one script. Scripts are checked in name order.
    fn check_former_names(
        &self,
        staged: &HashMap<ScriptTypeId, ScriptTypeEntry>,
        foreign: Option<&dyn ForeignClaims>,
    ) -> Result<(), RegistryError> {
        let mut listed: HashSet<&str> = self
            .iter()
            .flat_map(ScriptTypeEntry::former_names)
            .map(String::as_str)
            .collect();
        let mut entries: Vec<&ScriptTypeEntry> = staged.values().collect();
        entries.sort_unstable_by(|left, right| left.name().as_str().cmp(right.name().as_str()));
        for entry in entries {
            for former in entry.former_names() {
                let id = ScriptTypeId::from_name(former);
                let claimed = self.contains(id)
                    || staged.contains_key(&id)
                    || foreign.is_some_and(|foreign| foreign.claimant(id).is_some());
                if claimed || !listed.insert(former) {
                    return Err(RegistryError::ClaimedFormerName {
                        script: entry.name().as_str().to_owned(),
                        former: former.clone(),
                    });
                }
            }
        }
        Ok(())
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
        records: &[DataRecord],
    ) -> Result<HashMap<ScriptTypeId, DataTypeEntry>, RegistryError> {
        let mut staged = HashMap::new();
        for record in records {
            let entry = build_data_entry(record)?;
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
    pub fn has_linked_records() -> bool {
        !SCRIPT_RECORD_BUILDERS.is_empty()
    }

    /// Register every `#[script]` type linked into this binary.
    ///
    /// The self-serving twin of
    /// [`register_records`](Self::register_records): it calls the
    /// derive-emitted builders in [`SCRIPT_RECORD_BUILDERS`] and stages what
    /// they return through the same core, so both accept and reject exactly the
    /// same records.
    ///
    /// `foreign` is the cross-language collision seam and validation is
    /// all-or-nothing, both exactly as in the borrowed-records path.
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
        self.stage_records(&built, foreign)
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
        self.stage_records(&built)
    }
}

/// Register both linked-in sections of this binary as one transaction.
///
/// The self-serving twin of
/// [`register_native_records`](super::register_native_records): it stages the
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

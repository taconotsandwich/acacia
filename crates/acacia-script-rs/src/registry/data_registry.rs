//! Host-side registration for plugin-declared Rust data-asset types.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;

use acacia_scripting_core::ScriptTypeId;

use crate::abi::{
    ConstructThunk, DataRecord, DeserializeThunk, DropThunk, ScriptManifest, SCRIPT_ABI_REVISION,
};
use crate::identity::{ScriptName, RUST_PATH_SEPARATOR};

use super::linked::DataRecords;
use super::manifest::{decode_record_fields, read_manifest_str};
use super::{ForeignClaims, NativeScriptRegistry, RegistryError, ScriptFieldInfo, ScriptTypeEntry};

/// A registered Rust data-asset type: the safe host-side mirror of one
/// [`DataRecord`]. It carries only identity, layout, materialization thunks and
/// authored fields because a data type is never dispatched or attached to an
/// ECS node.
pub struct DataTypeEntry {
    name: ScriptName,
    type_id: ScriptTypeId,
    size: usize,
    align: usize,
    construct: ConstructThunk,
    drop_in_place: DropThunk,
    deserialize: DeserializeThunk,
    fields: Vec<ScriptFieldInfo>,
}

impl DataTypeEntry {
    /// The derived `<crate>::<TypeIdent>` name.
    pub fn name(&self) -> &ScriptName {
        &self.name
    }

    /// The type's id in the shared native identity hash space.
    pub fn type_id(&self) -> ScriptTypeId {
        self.type_id
    }

    /// The catalog id written into this Rust data type's `.acaciadata` header.
    pub fn catalog_id(&self) -> String {
        let (crate_name, type_ident) = self
            .name
            .as_str()
            .split_once(RUST_PATH_SEPARATOR)
            .expect("registered data names have exactly two segments");
        format!("{crate_name}.{}", type_ident.to_ascii_lowercase())
    }

    /// `size_of` the data type.
    pub fn size(&self) -> usize {
        self.size
    }

    /// `align_of` the data type.
    pub fn align(&self) -> usize {
        self.align
    }

    /// The default-construct thunk.
    pub fn construct(&self) -> ConstructThunk {
        self.construct
    }

    /// The in-place drop thunk.
    pub fn drop_in_place(&self) -> DropThunk {
        self.drop_in_place
    }

    /// The authored-field deserialize thunk.
    pub fn deserialize(&self) -> DeserializeThunk {
        self.deserialize
    }

    /// The data type's authored `#[field]`s in declaration order.
    pub fn fields(&self) -> &[ScriptFieldInfo] {
        &self.fields
    }
}

/// A host-side table of registered Rust data-asset types.
#[derive(Default)]
pub struct NativeDataRegistry {
    pub(super) by_id: HashMap<ScriptTypeId, DataTypeEntry>,
}

impl NativeDataRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of registered data types.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether no data types are registered.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Whether a data type with `id` is registered.
    pub fn contains(&self, id: ScriptTypeId) -> bool {
        self.by_id.contains_key(&id)
    }

    /// The entry for `id`, if registered.
    pub fn get(&self, id: ScriptTypeId) -> Option<&DataTypeEntry> {
        self.by_id.get(&id)
    }

    /// Iterate over all registered entries in unspecified order.
    pub fn iter(&self) -> impl Iterator<Item = &DataTypeEntry> {
        self.by_id.values()
    }

    /// Register every data type declared in `manifest`.
    ///
    /// Validation is all-or-nothing: on any error the registry is left exactly
    /// as it was. Host boot should use [`register_native_manifest`] when script
    /// and data registries are populated together so cross-kind identity
    /// collisions are checked before either table changes.
    ///
    /// # Safety
    ///
    /// `manifest` must use the current ABI revision for the duration of the
    /// call. `data_records` must point to `data_record_count` initialized
    /// [`DataRecord`]s. Each record's name must reference valid UTF-8 bytes; its
    /// field pointer must cover the declared count, and every field-name and
    /// non-null asset-type span must reference its stated number of readable
    /// bytes. Each non-empty field-defaults span must reference readable bytes;
    /// all spans must outlive the call. Every represented data
    /// type must be `Send + Sync + 'static`, and its recorded size, alignment,
    /// construct, drop and deserialize thunks must describe that representation
    /// exactly. This function retains the thunk pointers, so their code must
    /// remain loaded and callable for the lifetime of the registry and every
    /// object derived from it.
    pub unsafe fn register_manifest(
        &mut self,
        manifest: &ScriptManifest,
    ) -> Result<(), RegistryError> {
        // SAFETY: the caller provides the complete data-section contract above.
        let staged = unsafe { self.stage_manifest(manifest) }?;
        self.by_id.extend(staged);
        Ok(())
    }

    /// Validate and own a manifest's data section without mutating the registry.
    ///
    /// # Safety
    ///
    /// The caller must uphold [`Self::register_manifest`]'s safety contract.
    pub(super) unsafe fn stage_manifest(
        &self,
        manifest: &ScriptManifest,
    ) -> Result<HashMap<ScriptTypeId, DataTypeEntry>, RegistryError> {
        if manifest.abi_revision != SCRIPT_ABI_REVISION {
            return Err(RegistryError::AbiRevisionMismatch {
                expected: SCRIPT_ABI_REVISION,
                found: manifest.abi_revision,
            });
        }
        if manifest.data_record_count == 0 {
            return Ok(HashMap::new());
        }
        if manifest.data_records.is_null() {
            return Err(RegistryError::MalformedManifest {
                reason: "data_record_count > 0 but data_records pointer is null".to_owned(),
            });
        }

        // SAFETY: the caller guarantees the pointer covers the stated count and
        // that every span those records name is readable for its stated length
        // - `DataRecords`' whole pledge.
        let records = DataRecords(unsafe {
            core::slice::from_raw_parts(manifest.data_records, manifest.data_record_count)
        });
        self.stage_records(records)
    }
}

/// Register both native sections of `manifest` as one transaction.
///
/// Script-specific and data-specific validation is delegated to the two
/// registries' staging paths. Before committing either table, this checks the
/// complete existing-plus-staged identity space for a script/data collision.
/// That makes the result independent of which kind appeared in an earlier
/// manifest and leaves both registries untouched on every failure.
///
/// # Safety
///
/// The caller must uphold both [`NativeScriptRegistry::register_manifest`]'s
/// script-section contract and [`NativeDataRegistry::register_manifest`]'s
/// data-section contract. Retained thunk code must remain loaded for every
/// lifetime described by those contracts.
pub unsafe fn register_native_manifest(
    scripts: &mut NativeScriptRegistry,
    data: &mut NativeDataRegistry,
    manifest: &ScriptManifest,
    foreign: Option<&dyn ForeignClaims>,
) -> Result<(), RegistryError> {
    // SAFETY: the caller provides the script-section contract documented above.
    let staged_scripts = unsafe { scripts.stage_manifest(manifest, foreign) }?;
    // SAFETY: the caller provides the data-section contract documented above.
    let staged_data = unsafe { data.stage_manifest(manifest) }?;
    commit_native(scripts, data, staged_scripts, staged_data)
}

/// Commit two staged sections into their registries as one transaction.
///
/// The cross-kind check runs over the complete existing-plus-staged identity
/// space of both kinds, so a script and a data type that hash to one id are
/// rejected whichever section, and whichever registration path, brought them
/// in - and both tables are left untouched when they are.
pub(super) fn commit_native(
    scripts: &mut NativeScriptRegistry,
    data: &mut NativeDataRegistry,
    staged_scripts: HashMap<ScriptTypeId, ScriptTypeEntry>,
    staged_data: HashMap<ScriptTypeId, DataTypeEntry>,
) -> Result<(), RegistryError> {
    for script in scripts.by_id.values().chain(staged_scripts.values()) {
        if let Some(data_type) = data
            .by_id
            .get(&script.type_id)
            .or_else(|| staged_data.get(&script.type_id))
        {
            return Err(cross_kind_collision(script, data_type));
        }
    }

    scripts.by_id.extend(staged_scripts);
    data.by_id.extend(staged_data);
    Ok(())
}

/// Validate one data record and build its safe host-side entry.
///
/// # Safety
///
/// The record's name, field metadata and defaults spans must satisfy
/// [`NativeDataRegistry::register_manifest`]'s contract.
pub(super) unsafe fn build_entry(record: &DataRecord) -> Result<DataTypeEntry, RegistryError> {
    // SAFETY: the caller guarantees a valid name span.
    let name_str =
        unsafe { read_manifest_str(record.name_ptr, record.name_len) }.ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: "data type name pointer is null or not valid UTF-8".to_owned(),
            }
        })?;
    let name = ScriptName::parse(&name_str).map_err(|source| RegistryError::InvalidName {
        raw: name_str,
        source,
    })?;
    // SAFETY: the caller guarantees valid field and defaults spans.
    let fields = unsafe {
        decode_record_fields(
            record.fields,
            record.field_count,
            record.field_defaults,
            record.field_defaults_len,
            "data type",
            name.as_str(),
        )
    }?;
    let type_id = name.type_id();
    Ok(DataTypeEntry {
        name,
        type_id,
        size: record.size,
        align: record.align,
        construct: record.construct,
        drop_in_place: record.drop_in_place,
        deserialize: record.deserialize,
        fields,
    })
}

fn cross_kind_collision(script: &ScriptTypeEntry, data: &DataTypeEntry) -> RegistryError {
    RegistryError::CrossKindCollision {
        id: script.type_id,
        script_name: script.name.as_str().to_owned(),
        data_name: data.name.as_str().to_owned(),
    }
}

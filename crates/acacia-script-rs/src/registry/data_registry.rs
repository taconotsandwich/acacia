//! Host-side registration for plugin-declared Rust data-asset types.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;

use acacia_scripting_core::ScriptTypeId;

use crate::abi::{ConstructThunk, DataRecord, DeserializeThunk, DropThunk, ScriptRecord};
use crate::identity::{ScriptName, RUST_PATH_SEPARATOR};

use super::manifest::decode_record_fields;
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

    /// Register every data type in `records`.
    ///
    /// Validation is all-or-nothing: on any error the registry is left exactly
    /// as it was. Host boot should use [`register_native_records`] when script
    /// and data registries are populated together so cross-kind identity
    /// collisions are checked before either table changes.
    pub fn register_records(&mut self, records: &[DataRecord]) -> Result<(), RegistryError> {
        let staged = self.stage_records(records)?;
        self.by_id.extend(staged);
        Ok(())
    }
}

/// Register both native record runs as one transaction.
///
/// Script-specific and data-specific validation is delegated to the two
/// registries' staging paths. Before committing either table, this checks the
/// complete existing-plus-staged identity space for a script/data collision.
/// That makes the result independent of which kind was registered earlier and
/// leaves both registries untouched on every failure.
pub fn register_native_records(
    scripts: &mut NativeScriptRegistry,
    data: &mut NativeDataRegistry,
    script_records: &[ScriptRecord],
    data_records: &[DataRecord],
    foreign: Option<&dyn ForeignClaims>,
) -> Result<(), RegistryError> {
    let staged_scripts = scripts.stage_records(script_records, foreign)?;
    let staged_data = data.stage_records(data_records)?;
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
pub(super) fn build_entry(record: &DataRecord) -> Result<DataTypeEntry, RegistryError> {
    let name = ScriptName::parse(record.name).map_err(|source| RegistryError::InvalidName {
        raw: record.name.to_owned(),
        source,
    })?;
    let fields = decode_record_fields(
        record.fields,
        record.field_defaults,
        "data type",
        name.as_str(),
    )?;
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

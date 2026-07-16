//! The host-side native-script registry: a *type table* for Rust scripts.
//!
//! [`NativeScriptRegistry`] is plain (non-`repr(C)`) host-side Rust. It holds one
//! [`ScriptTypeEntry`] per registered Rust script type: the script's identity,
//! callback mask, blob-column size/align, lifecycle thunks (construct / drop /
//! clone / deserialize), and declared-access lists. It is a *type* table only -
//! per-instance state lives in the dynamic ECS blob column that
//! [`crate::storage::register_script_components`] registers for each type; that
//! function also fills in each entry's [`ScriptTypeEntry::component_type_id`].
//!
//! [`NativeScriptRegistry::register_manifest`] consumes a [`ScriptManifest`]
//! read across the plugin ABI, validates every record, and either registers all
//! of them or none (validation is all-or-nothing, so a bad manifest leaves the
//! registry untouched). Validation failures are *hard* errors with full context:
//!
//! - The callback mask must agree with the null-ness of every thunk slot
//!   ([`RegistryError::MaskThunkMismatch`], checked both directions).
//! - The name must parse as a valid `<crate>::<TypeIdent>`
//!   ([`RegistryError::InvalidName`]).
//! - Two Rust records that hash to the same [`ScriptTypeId`] are a duplicate;
//!   the error names *both* claimants ([`RegistryError::DuplicateScript`]).
//! - Rust-vs-C# collisions cannot be seen from here (this crate must not depend
//!   on the managed store), so registration takes an optional [`ForeignClaims`]
//!   seam the boot wiring (commit 8) fills with the managed store's names; a
//!   collision names both claimants and both languages
//!   ([`RegistryError::ForeignCollision`]).

use std::collections::HashMap;

use acacia_ecs::{Access, ComponentTypeId};
use acacia_scripting_core::{CallbackMask, ScriptTypeId};

use crate::abi::{
    AccessList, CallbackThunk, CloneThunk, ConstructThunk, DeserializeThunk, DropThunk, FieldKind,
    FieldMeta, ScriptManifest, ScriptRecord, SCRIPT_ABI_VERSION,
};
use crate::identity::{ScriptName, ScriptNameError};
use crate::mask::Callback;

/// One authored `#[field]`'s host-side metadata: the safe mirror of a
/// [`FieldMeta`]. The editor's native behaviour manifest is built from these
/// (Wave S commit 10), so each carries the field's authored key and its
/// validated [`FieldKind`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScriptFieldInfo {
    /// The field's authored key (the struct member name).
    pub name: String,
    /// The field's editor kind, recovered and validated via
    /// [`FieldKind::from_u32`].
    pub kind: FieldKind,
}

/// A claim on a [`ScriptTypeId`] by a *foreign* (non-Rust) scripting language,
/// used to describe the other party in a cross-language collision.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ForeignClaim {
    /// The foreign script's fully-qualified name (e.g. `MyGame.Player`).
    pub name: String,
    /// The foreign language, for the error message (e.g. `"C#"`).
    pub language: &'static str,
}

/// The seam through which the registry learns about script ids already claimed
/// by another language's store.
///
/// The registry cannot see the managed (C#) table - it must not depend on
/// `acacia-scripting-ffi` - so the boot wiring (commit 8) passes an
/// implementation that answers "is this id already claimed, and by whom?". Any
/// `Fn(ScriptTypeId) -> Option<ForeignClaim>` is a valid seam (blanket impl), or
/// use the ready-made [`ForeignClaimTable`].
pub trait ForeignClaims {
    /// If `id` is already claimed by a foreign-language script, return the
    /// claimant for the error message; otherwise `None`.
    fn claimant(&self, id: ScriptTypeId) -> Option<ForeignClaim>;
}

impl<F: Fn(ScriptTypeId) -> Option<ForeignClaim>> ForeignClaims for F {
    fn claimant(&self, id: ScriptTypeId) -> Option<ForeignClaim> {
        self(id)
    }
}

/// A ready-made [`ForeignClaims`] built from a set of already-claimed names.
#[derive(Default, Clone, Debug)]
pub struct ForeignClaimTable {
    by_id: HashMap<ScriptTypeId, ForeignClaim>,
}

impl ForeignClaimTable {
    /// An empty table (claims nothing).
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a claim on `id` by `claim`.
    pub fn insert(&mut self, id: ScriptTypeId, claim: ForeignClaim) {
        self.by_id.insert(id, claim);
    }

    /// Claim a C# script by its dotted name; the id is derived through the
    /// shared cross-language hash space ([`ScriptTypeId::from_name`]).
    pub fn claim_csharp(&mut self, name: impl Into<String>) {
        let name = name.into();
        let id = ScriptTypeId::from_name(&name);
        self.by_id.insert(
            id,
            ForeignClaim {
                name,
                language: "C#",
            },
        );
    }

    /// Number of claimed ids.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

impl ForeignClaims for ForeignClaimTable {
    fn claimant(&self, id: ScriptTypeId) -> Option<ForeignClaim> {
        self.by_id.get(&id).cloned()
    }
}

/// A registered Rust script type: the safe host-side mirror of one
/// [`ScriptRecord`]. Holds no per-instance state.
pub struct ScriptTypeEntry {
    name: ScriptName,
    type_id: ScriptTypeId,
    callback_mask: CallbackMask,
    size: usize,
    align: usize,
    construct: ConstructThunk,
    drop_in_place: DropThunk,
    clone: CloneThunk,
    deserialize: DeserializeThunk,
    callbacks: [Option<CallbackThunk>; 8],
    component_reads: Vec<String>,
    component_writes: Vec<String>,
    resource_reads: Vec<String>,
    resource_writes: Vec<String>,
    fields: Vec<ScriptFieldInfo>,
    default_fields_toml: String,
    component_type_id: Option<ComponentTypeId>,
    resolved_access: Option<Access>,
}

impl ScriptTypeEntry {
    /// The derived `<crate>::<TypeIdent>` name.
    pub fn name(&self) -> &ScriptName {
        &self.name
    }

    /// The script's id in the shared cross-language hash space.
    pub fn type_id(&self) -> ScriptTypeId {
        self.type_id
    }

    /// The callbacks this script implements.
    pub fn callback_mask(&self) -> CallbackMask {
        self.callback_mask
    }

    /// `size_of` the script type (blob-column stride).
    pub fn size(&self) -> usize {
        self.size
    }

    /// `align_of` the script type (blob-column alignment).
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

    /// The deep-clone thunk (prototype instantiation).
    pub fn clone_thunk(&self) -> CloneThunk {
        self.clone
    }

    /// The authored-field deserialize thunk.
    pub fn deserialize(&self) -> DeserializeThunk {
        self.deserialize
    }

    /// The dispatch thunk for `cb`, or `None` if the script does not implement
    /// it (in which case [`Self::callback_mask`] also lacks the bit).
    pub fn callback(&self, cb: Callback) -> Option<CallbackThunk> {
        self.callbacks[callback_index(cb)]
    }

    /// Components the script declared it reads (empty => none).
    pub fn component_reads(&self) -> &[String] {
        &self.component_reads
    }

    /// Components the script declared it writes (empty => none).
    pub fn component_writes(&self) -> &[String] {
        &self.component_writes
    }

    /// Resources the script declared it reads (empty => none).
    pub fn resource_reads(&self) -> &[String] {
        &self.resource_reads
    }

    /// Resources the script declared it writes (empty => none).
    pub fn resource_writes(&self) -> &[String] {
        &self.resource_writes
    }

    /// The script's authored `#[field]`s, in declaration order (empty => the
    /// script has no `#[field]`s). Drives the editor's native behaviour manifest.
    pub fn fields(&self) -> &[ScriptFieldInfo] {
        &self.fields
    }

    /// The default-field payload: the TOML text of a freshly
    /// `Default`-constructed instance's `#[field]`s (empty when the script has no
    /// fields, or none encoded to a default). The editor parses this to seed and
    /// display each field's *honest* default.
    pub fn default_fields_toml(&self) -> &str {
        &self.default_fields_toml
    }

    /// Whether the script declares no access on any axis (an *exclusive*
    /// script). Used by the scheduler in commit 11.
    pub fn is_exclusive(&self) -> bool {
        self.component_reads.is_empty()
            && self.component_writes.is_empty()
            && self.resource_reads.is_empty()
            && self.resource_writes.is_empty()
    }

    /// The host-issued [`ComponentTypeId`] for this script's blob column, or
    /// `None` until [`crate::storage::register_script_components`] assigns it.
    pub fn component_type_id(&self) -> Option<ComponentTypeId> {
        self.component_type_id
    }

    /// This script's resolved [`Access`] - its declared name lists validated and
    /// mapped to the real engine ids ([`ComponentTypeId`]s and resource
    /// [`TypeId`](std::any::TypeId)s), plus the implicit `&mut self` write of its
    /// own column. Built at wiring by [`crate::access::resolve_script_access`] and
    /// consumed by the parallel runner (commit 12) for conflict detection.
    ///
    /// `None` for an *exclusive* script ([`Self::is_exclusive`]): a script with no
    /// declared access is run alone, so no `Access` is built for it. Also `None`
    /// before the resolution pass has run.
    pub fn resolved_access(&self) -> Option<&Access> {
        self.resolved_access.as_ref()
    }
}

/// A host-side table of registered Rust script types (a *type* table only).
#[derive(Default)]
pub struct NativeScriptRegistry {
    by_id: HashMap<ScriptTypeId, ScriptTypeEntry>,
}

impl NativeScriptRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of registered script types.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether no script types are registered.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Whether a script with `id` is registered.
    pub fn contains(&self, id: ScriptTypeId) -> bool {
        self.by_id.contains_key(&id)
    }

    /// The entry for `id`, if registered.
    pub fn get(&self, id: ScriptTypeId) -> Option<&ScriptTypeEntry> {
        self.by_id.get(&id)
    }

    /// Iterate over all registered entries (unspecified order).
    pub fn iter(&self) -> impl Iterator<Item = &ScriptTypeEntry> {
        self.by_id.values()
    }

    /// Register every script declared in `manifest`.
    ///
    /// `foreign` is the optional cross-language collision seam (commit 8 passes
    /// the managed store's claimed names). Validation is all-or-nothing: on any
    /// error the registry is left exactly as it was.
    ///
    /// # Safety
    ///
    /// `manifest` must be a valid ABI-`v1` manifest for the duration of the
    /// call: `records` points to `record_count` initialized [`ScriptRecord`]s;
    /// each `name_ptr`/access-name pointer references `len` valid UTF-8 bytes
    /// that outlive the call; and the recorded thunks are the real ABI thunks.
    /// This function only *reads* the manifest - it never invokes a thunk - so
    /// the thunks need only be valid pointers here.
    pub unsafe fn register_manifest(
        &mut self,
        manifest: &ScriptManifest,
        foreign: Option<&dyn ForeignClaims>,
    ) -> Result<(), RegistryError> {
        if manifest.abi_version != SCRIPT_ABI_VERSION {
            return Err(RegistryError::AbiVersionMismatch {
                expected: SCRIPT_ABI_VERSION,
                found: manifest.abi_version,
            });
        }
        if manifest.record_count == 0 {
            return Ok(());
        }
        if manifest.records.is_null() {
            return Err(RegistryError::MalformedManifest {
                reason: "record_count > 0 but records pointer is null".to_owned(),
            });
        }

        // SAFETY: the caller guarantees `records` points to `record_count`
        // initialized ScriptRecords living for the call.
        let records =
            unsafe { std::slice::from_raw_parts(manifest.records, manifest.record_count) };

        // Validate and stage every record before mutating `self`, so a failure
        // anywhere leaves the registry untouched (all-or-nothing).
        let mut staged: HashMap<ScriptTypeId, ScriptTypeEntry> = HashMap::new();
        for record in records {
            // SAFETY: `record` is a valid ScriptRecord whose name/access
            // pointers are valid per the caller's contract.
            let entry = unsafe { build_entry(record) }?;
            let id = entry.type_id;

            // Rust-vs-Rust duplicate: check both the live table and this batch.
            let existing = self
                .by_id
                .get(&id)
                .or_else(|| staged.get(&id))
                .map(|e| e.name.as_str().to_owned());
            if let Some(first) = existing {
                return Err(RegistryError::DuplicateScript {
                    id,
                    first,
                    second: entry.name.as_str().to_owned(),
                });
            }

            // Rust-vs-foreign (e.g. C#) collision via the seam.
            if let Some(foreign) = foreign {
                if let Some(claim) = foreign.claimant(id) {
                    return Err(RegistryError::ForeignCollision {
                        id,
                        rust_name: entry.name.as_str().to_owned(),
                        foreign_name: claim.name,
                        foreign_language: claim.language,
                    });
                }
            }

            staged.insert(id, entry);
        }

        self.by_id.extend(staged);
        Ok(())
    }

    /// Assign the host-issued [`ComponentTypeId`] for a registered script. Called
    /// by [`crate::storage::register_script_components`] once it has minted the
    /// script's dynamic id. Errors if no script with `script` is registered.
    pub fn assign_component_type_id(
        &mut self,
        script: ScriptTypeId,
        id: ComponentTypeId,
    ) -> Result<(), RegistryError> {
        match self.by_id.get_mut(&script) {
            Some(entry) => {
                entry.component_type_id = Some(id);
                Ok(())
            }
            None => Err(RegistryError::NotRegistered { id: script }),
        }
    }

    /// Store a script's resolved [`Access`] into its entry. Called by
    /// [`crate::access::resolve_script_access`] once it has validated and mapped
    /// the script's declared name lists. Errors if no script with `script` is
    /// registered.
    pub fn assign_resolved_access(
        &mut self,
        script: ScriptTypeId,
        access: Access,
    ) -> Result<(), RegistryError> {
        match self.by_id.get_mut(&script) {
            Some(entry) => {
                entry.resolved_access = Some(access);
                Ok(())
            }
            None => Err(RegistryError::NotRegistered { id: script }),
        }
    }
}

/// Canonical array index for a callback, matching [`Callback::ALL`] order.
const fn callback_index(cb: Callback) -> usize {
    match cb {
        Callback::Awake => 0,
        Callback::OnEnable => 1,
        Callback::Start => 2,
        Callback::Update => 3,
        Callback::FixedUpdate => 4,
        Callback::LateUpdate => 5,
        Callback::OnDisable => 6,
        Callback::OnDestroy => 7,
    }
}

/// The record's thunk slot for `cb`.
fn record_slot(record: &ScriptRecord, cb: Callback) -> Option<CallbackThunk> {
    match cb {
        Callback::Awake => record.awake,
        Callback::OnEnable => record.on_enable,
        Callback::Start => record.start,
        Callback::Update => record.update,
        Callback::FixedUpdate => record.fixed_update,
        Callback::LateUpdate => record.late_update,
        Callback::OnDisable => record.on_disable,
        Callback::OnDestroy => record.on_destroy,
    }
}

/// Validate one record and build its safe host-side entry.
///
/// # Safety
///
/// `record`'s name and access-name pointers must reference valid UTF-8 bytes for
/// their stated lengths (per [`NativeScriptRegistry::register_manifest`]).
unsafe fn build_entry(record: &ScriptRecord) -> Result<ScriptTypeEntry, RegistryError> {
    // SAFETY: caller guarantees name_ptr/name_len describe valid bytes.
    let name_str =
        unsafe { read_manifest_str(record.name_ptr, record.name_len) }.ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: "script name pointer is null or not valid UTF-8".to_owned(),
            }
        })?;
    let name = ScriptName::parse(&name_str).map_err(|source| RegistryError::InvalidName {
        raw: name_str.clone(),
        source,
    })?;

    // Mask must agree with the null-ness of every thunk slot, both directions.
    let mask = CallbackMask(record.callback_mask);
    let mut callbacks: [Option<CallbackThunk>; 8] = [None; 8];
    for cb in Callback::ALL {
        let mask_declares = mask.has(cb.mask_bit());
        let slot = record_slot(record, cb);
        let thunk_present = slot.is_some();
        if mask_declares != thunk_present {
            return Err(RegistryError::MaskThunkMismatch {
                script: name.as_str().to_owned(),
                callback: cb,
                mask_declares,
                thunk_present,
            });
        }
        callbacks[callback_index(cb)] = slot;
    }

    // SAFETY: caller guarantees each access list's names/len describe valid
    // bytes; each helper checks its own count/null invariants.
    let component_reads = unsafe { read_access_list(&record.component_reads) }?;
    let component_writes = unsafe { read_access_list(&record.component_writes) }?;
    let resource_reads = unsafe { read_access_list(&record.resource_reads) }?;
    let resource_writes = unsafe { read_access_list(&record.resource_writes) }?;

    // SAFETY: caller guarantees the field-metadata array and default payload
    // pointers describe valid bytes for their stated lengths; the helpers check
    // their own count/len invariants and validate each kind.
    let fields = unsafe { read_field_metas(record, name.as_str()) }?;
    let default_fields_toml =
        unsafe { read_manifest_str(record.default_fields_ptr, record.default_fields_len) }
            .ok_or_else(|| RegistryError::MalformedManifest {
                reason: format!(
                    "script `{}` default-field payload is null or not valid UTF-8",
                    name.as_str()
                ),
            })?;

    let type_id = name.type_id();
    Ok(ScriptTypeEntry {
        name,
        type_id,
        callback_mask: mask,
        size: record.size,
        align: record.align,
        construct: record.construct,
        drop_in_place: record.drop_in_place,
        clone: record.clone,
        deserialize: record.deserialize,
        callbacks,
        component_reads,
        component_writes,
        resource_reads,
        resource_writes,
        fields,
        default_fields_toml,
        component_type_id: None,
        resolved_access: None,
    })
}

/// Read a record's authored-field metadata into owned [`ScriptFieldInfo`]s,
/// validating every [`FieldKind`] discriminant.
///
/// # Safety
///
/// `record.fields` must point to `record.field_count` valid [`FieldMeta`]s whose
/// name spans are valid UTF-8 (per [`NativeScriptRegistry::register_manifest`]).
unsafe fn read_field_metas(
    record: &ScriptRecord,
    script: &str,
) -> Result<Vec<ScriptFieldInfo>, RegistryError> {
    if record.field_count == 0 {
        return Ok(Vec::new());
    }
    if record.fields.is_null() {
        return Err(RegistryError::MalformedManifest {
            reason: format!("script `{script}` field_count > 0 but fields pointer is null"),
        });
    }
    // SAFETY: caller guarantees `fields` points to `field_count` valid FieldMetas.
    let metas: &[FieldMeta] =
        unsafe { std::slice::from_raw_parts(record.fields, record.field_count) };
    let mut out = Vec::with_capacity(metas.len());
    for meta in metas {
        // SAFETY: each FieldMeta's name span is valid UTF-8 per contract.
        let name = unsafe { read_manifest_str(meta.name_ptr, meta.name_len) }.ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: format!("script `{script}` field name is null or not valid UTF-8"),
            }
        })?;
        let kind =
            FieldKind::from_u32(meta.kind).ok_or_else(|| RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` field `{name}` has unknown field kind {}",
                    meta.kind
                ),
            })?;
        out.push(ScriptFieldInfo { name, kind });
    }
    Ok(out)
}

/// Copy a `(ptr, len)` UTF-8 span into an owned `String`. `len == 0` yields the
/// empty string. Returns `None` for a null pointer (with `len > 0`) or invalid
/// UTF-8.
///
/// # Safety
///
/// When `len > 0`, `ptr` must point to `len` readable bytes.
unsafe fn read_manifest_str(ptr: *const u8, len: usize) -> Option<String> {
    if len == 0 {
        return Some(String::new());
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: caller guarantees `ptr` is valid for `len` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).ok().map(|s| s.to_owned())
}

/// Read a declared-access list into an owned `Vec<String>`.
///
/// # Safety
///
/// `list.names` must point to `list.count` valid [`crate::abi::AccessName`]s
/// whose byte spans are valid UTF-8.
unsafe fn read_access_list(list: &AccessList) -> Result<Vec<String>, RegistryError> {
    if list.count == 0 {
        return Ok(Vec::new());
    }
    if list.names.is_null() {
        return Err(RegistryError::MalformedManifest {
            reason: "access list count > 0 but names pointer is null".to_owned(),
        });
    }
    // SAFETY: caller guarantees `names` points to `count` valid AccessNames.
    let names = unsafe { std::slice::from_raw_parts(list.names, list.count) };
    let mut out = Vec::with_capacity(names.len());
    for entry in names {
        // SAFETY: each AccessName's ptr/len describes valid bytes per contract.
        let name = unsafe { read_manifest_str(entry.ptr, entry.len) }.ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: "declared-access name is null or not valid UTF-8".to_owned(),
            }
        })?;
        out.push(name);
    }
    Ok(out)
}

/// A hard registration failure. Every variant carries enough context to name
/// the offending script(s) and what disagreed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RegistryError {
    /// The manifest was built against a different ABI version.
    AbiVersionMismatch {
        /// The version the host understands ([`SCRIPT_ABI_VERSION`]).
        expected: u32,
        /// The version the plugin declared.
        found: u32,
    },
    /// The manifest's structure was invalid (null pointer where a payload was
    /// promised, non-UTF-8 bytes, etc.).
    MalformedManifest {
        /// What was wrong.
        reason: String,
    },
    /// A record's name did not parse as `<crate>::<TypeIdent>`.
    InvalidName {
        /// The raw name string the record carried.
        raw: String,
        /// Why it was rejected.
        source: ScriptNameError,
    },
    /// A record's callback mask disagreed with its thunk slots for `callback`.
    MaskThunkMismatch {
        /// The offending script's name.
        script: String,
        /// The callback whose mask bit and thunk slot disagreed.
        callback: Callback,
        /// Whether the mask declared the callback.
        mask_declares: bool,
        /// Whether a (non-null) thunk was present.
        thunk_present: bool,
    },
    /// Two Rust script records hash to the same [`ScriptTypeId`].
    DuplicateScript {
        /// The colliding id.
        id: ScriptTypeId,
        /// The name that claimed the id first.
        first: String,
        /// The name that collided with it.
        second: String,
    },
    /// A Rust script collides with a foreign-language script on [`ScriptTypeId`].
    ForeignCollision {
        /// The colliding id.
        id: ScriptTypeId,
        /// The Rust script's name.
        rust_name: String,
        /// The foreign claimant's name.
        foreign_name: String,
        /// The foreign claimant's language.
        foreign_language: &'static str,
    },
    /// [`NativeScriptRegistry::assign_component_type_id`] was called for an id
    /// that is not registered.
    NotRegistered {
        /// The unknown script id.
        id: ScriptTypeId,
    },
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AbiVersionMismatch { expected, found } => write!(
                f,
                "script manifest ABI version mismatch: host understands v{expected}, \
                 plugin was built for v{found}"
            ),
            Self::MalformedManifest { reason } => {
                write!(f, "malformed script manifest: {reason}")
            }
            Self::InvalidName { raw, source } => {
                write!(f, "script name `{raw}` is invalid: {source}")
            }
            Self::MaskThunkMismatch {
                script,
                callback,
                mask_declares,
                thunk_present,
            } => {
                let name = callback.trait_name();
                if *mask_declares && !*thunk_present {
                    write!(
                        f,
                        "script `{script}` declares callback `{name}` in its mask \
                         but its {name} thunk slot is null"
                    )
                } else {
                    // The only other disagreement: thunk present, mask clear.
                    debug_assert!(!*mask_declares && *thunk_present);
                    write!(
                        f,
                        "script `{script}` provides a {name} thunk but its mask \
                         does not declare callback `{name}`"
                    )
                }
            }
            Self::DuplicateScript { id, first, second } => write!(
                f,
                "two Rust scripts collide on script id {}: `{first}` and `{second}` \
                 hash to the same id",
                id.0
            ),
            Self::ForeignCollision {
                id,
                rust_name,
                foreign_name,
                foreign_language,
            } => write!(
                f,
                "Rust script `{rust_name}` collides with {foreign_language} script \
                 `{foreign_name}`: both claim script id {}",
                id.0
            ),
            Self::NotRegistered { id } => {
                write!(f, "no Rust script registered for script id {}", id.0)
            }
        }
    }
}

impl std::error::Error for RegistryError {}

#[cfg(test)]
mod tests;

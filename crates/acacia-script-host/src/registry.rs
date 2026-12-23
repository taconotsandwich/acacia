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
//! [`NativeScriptRegistry::register_records`] consumes a borrowed run of
//! [`crate::registry::records::ScriptRecord`]s, validates every one, and either registers all
//! of them or none (validation is all-or-nothing, so a bad record leaves the
//! registry untouched). Validation failures are *hard* errors with full context:
//!
//! - The callback mask must agree with every thunk slot
//!   ([`RegistryError::MaskThunkMismatch`], checked both directions).
//! - The name must parse as a valid `<crate>::<TypeIdent>`
//!   ([`RegistryError::InvalidName`]).
//! - Two Rust records that hash to the same [`ScriptTypeId`] are a duplicate;
//!   the error names *both* claimants ([`RegistryError::DuplicateScript`]).
//! - Rust-vs-C# collisions cannot be seen from here (this crate must not depend
//!   on the managed store), so registration takes an optional [`ForeignClaims`]
//!   seam the boot wiring fills with the managed store's names; a
//!   collision names both claimants and both languages
//!   ([`RegistryError::ForeignCollision`]).
//!
//! A binary that links its plugin in reaches the same table through
//! `NativeScriptRegistry::register_linked`, which walks the `#[script]`
//! derive's own record slice and stages it through the same core, so both
//! entry points validate identically; see `registry::linked`.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;

use acacia_binary::Value;
use acacia_ecs::{Access, ComponentTypeId};
use {
    acacia_script_fields::{
        ScriptReferenceField, ScriptReferenceFieldRegistry, ScriptReferenceFieldShape, ScriptReferenceValueShape,
    },
    acacia_scripting_core::{CallbackMask, ScriptTypeId},
};

use acacia_script_manifest::{FieldContainer, FieldKind};

use crate::access::{AccessAxis, EventAccessRegistry, ResourceAccessRegistry};
use crate::identity::ScriptName;
use crate::mask::Callback;
use crate::registry::records::{
    CallbackThunk, ConstructThunk, DeserializeThunk, RegisterColumnFn, ScriptPresentation, ScriptRecord,
};

mod data_registry;
mod error;
mod linked;
mod manifest;
pub mod records;

pub use data_registry::{DataTypeEntry, NativeDataRegistry, register_native_records};
pub use error::{RegistryError, ScriptReferenceFieldError};
#[cfg(feature = "plugin")]
pub use linked::register_linked_native;
use manifest::callback_index;

/// One authored `#[field]`'s host-side metadata: the safe mirror of a
/// [`crate::registry::records::FieldMeta`]. The editor's native behaviour manifest is built
/// from these so each carries the field's authored key and its validated
/// [`FieldKind`].
#[derive(Clone, PartialEq, Debug)]
pub struct ScriptFieldInfo {
    pub replication: acacia_script_fields::ReplicationPolicy,
    /// The field's authored key (the struct member name).
    pub name: String,
    /// The field's editor kind. For a list or set field this is the *element*
    /// kind; a dictionary is a [`FieldKind::Table`] of `Key` and `Value`.
    pub kind: FieldKind,
    /// The validated catalog type targeted by an asset reference. Present
    /// exactly when [`Self::kind`] is [`FieldKind::AssetRef`].
    pub asset_type: Option<String>,
    /// Whether the field holds one value of [`Self::kind`] or a collection.
    pub container: FieldContainer,
    /// The field's `Default`-rendered authored value, decoded from the record's
    /// defaults blob and validated against [`Self::kind`] at registration.
    /// `None` when the record shipped no defaults blob. Drives the editor's
    /// native behaviour manifest so a freshly-added script shows its real
    /// defaults instead of zeroes.
    pub default: Option<Value>,
    /// The field's inspector attributes, in the order written, validated at
    /// registration: a range is finite with its minimum at most its maximum,
    /// and no argument repeats.
    pub attributes: &'static [crate::registry::records::FieldAttribute],
    /// The keys the field was authored under before, in the order an authored
    /// read tries them, validated at registration: non-empty, unreserved, and
    /// claimed by no other field's name or former key.
    pub former_names: &'static [&'static str],
    /// A struct field's members, or a dictionary's `Key` and `Value`, validated
    /// like top-level fields, in declaration order; empty for every other kind.
    /// Members carry no default of their own: the struct's default table holds
    /// theirs.
    pub children: Vec<ScriptFieldInfo>,
    /// An enum field's variant names, in declaration order; empty for every
    /// other kind.
    pub variants: &'static [&'static str],
}

/// A registered script's layout claim on one declared access name: the
/// host-side mirror of a [`crate::registry::records::LayoutClaim`], validated at
/// registration (known axis, name present in that axis's access list, no
/// duplicates). Access resolution compares each claim against the host's own
/// layout for the resolved type and rejects the script on mismatch, turning a
/// plugin built against different engine sources into a loud wiring error
/// instead of silent memory corruption.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DeclaredLayoutClaim {
    /// The declared access name the claim attaches to (component name for the
    /// component axes, `base_type_name` for the resource/event axes).
    pub name: String,
    /// Which access axis the claim covers - a resource and an event may share
    /// a base name with different layouts, so a bare name is ambiguous.
    pub axis: AccessAxis,
    /// The plugin's `size_of` for the type behind [`Self::name`].
    pub size: usize,
    /// The plugin's `align_of` for the type behind [`Self::name`].
    pub align: usize,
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
/// `acacia-scripting-ffi` - so the boot wiring passes an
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
        self.by_id.insert(id, ForeignClaim { name, language: "C#" });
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
/// [`crate::registry::records::ScriptRecord`]. Holds no per-instance state.
pub struct ScriptTypeEntry {
    name: ScriptName,
    type_id: ScriptTypeId,
    callback_mask: CallbackMask,
    execution_order: i32,
    size: usize,
    align: usize,
    construct: ConstructThunk,
    behavior: Option<crate::behavior::BehaviorThunk>,
    register_column: RegisterColumnFn,
    deserialize: DeserializeThunk,
    callbacks: [Option<CallbackThunk>; 14],
    network_type_id: u64,
    rpc_methods: Vec<crate::rpc::ScriptRpcMethod>,
    invoke_rpc: Option<crate::rpc::RpcThunk>,
    methods: Vec<String>,
    invoke_method: Option<crate::methods::MethodThunk>,
    component_reads: Vec<String>,
    component_writes: Vec<String>,
    resource_reads: Vec<String>,
    resource_writes: Vec<String>,
    event_reads: Vec<String>,
    fields: Vec<ScriptFieldInfo>,
    field_access: Option<crate::field_access::ScriptFieldAccess>,
    layout_claims: Vec<DeclaredLayoutClaim>,
    presentation: ScriptPresentation,
    requires: Vec<String>,
    former_names: Vec<String>,
    component_type_id: Option<ComponentTypeId>,
    resolved_access: Option<Access>,
}

impl ScriptTypeEntry {
    pub fn behavior(&self) -> Option<crate::behavior::BehaviorThunk> {
        self.behavior
    }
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

    /// The script's authored execution order: lower runs earlier within a
    /// callback phase, `0` is the default, negative values are allowed. Scripts
    /// with equal order fall back to ascending [`Self::type_id`], so dispatch
    /// stays deterministic either way.
    pub fn execution_order(&self) -> i32 {
        self.execution_order
    }

    /// Where the script sits in the editor's Add Component menu.
    pub fn presentation(&self) -> ScriptPresentation {
        self.presentation
    }

    /// The names of the scripts and engine components the script requires on
    /// its entity, in declaration order.
    pub fn requires(&self) -> &[String] {
        &self.requires
    }

    /// The script's former `<crate>::<Type>` names, which scenes may still
    /// store it under, in declaration order.
    pub fn former_names(&self) -> &[String] {
        &self.former_names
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

    pub fn register_column(&self) -> RegisterColumnFn {
        self.register_column
    }

    /// The authored-field deserialize thunk.
    pub fn deserialize(&self) -> DeserializeThunk {
        self.deserialize
    }

    pub fn field_access(&self) -> Option<crate::field_access::ScriptFieldAccess> {
        self.field_access
    }

    /// The dispatch thunk for `cb`, or `None` if the script does not implement
    /// it (in which case [`Self::callback_mask`] also lacks the bit).
    pub fn callback(&self, cb: Callback) -> Option<CallbackThunk> {
        self.callbacks[callback_index(cb)]
    }

    pub fn network_type_id(&self) -> u64 {
        self.network_type_id
    }

    pub fn rpc_methods(&self) -> &[crate::rpc::ScriptRpcMethod] {
        &self.rpc_methods
    }

    pub fn rpc_thunk(&self) -> Option<crate::rpc::RpcThunk> {
        self.invoke_rpc
    }

    /// Methods a timeline method-call clip may fire, in ordinal order.
    pub fn methods(&self) -> &[String] {
        &self.methods
    }

    pub fn has_method(&self, method: &str) -> bool {
        self.methods.binary_search_by(|name| name.as_str().cmp(method)).is_ok()
    }

    pub fn method_thunk(&self) -> Option<crate::methods::MethodThunk> {
        self.invoke_method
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

    /// Event streams the script declared it reads (empty => none). There is no
    /// write axis: a script observes engine events, it does not publish them.
    pub fn event_reads(&self) -> &[String] {
        &self.event_reads
    }

    /// The script's authored `#[field]`s, in declaration order (empty => the
    /// script has no `#[field]`s). Drives the editor's native behaviour manifest.
    pub fn fields(&self) -> &[ScriptFieldInfo] {
        &self.fields
    }

    /// The script's validated layout claims (empty => the record shipped
    /// none). Consumed by [`crate::access::resolve_script_access`], which
    /// compares each claim against the host's layout for the resolved type.
    pub fn layout_claims(&self) -> &[DeclaredLayoutClaim] {
        &self.layout_claims
    }

    /// Whether the script declares no access on any axis (an *exclusive*
    /// script). Used by the scheduler to select exclusive execution.
    pub fn is_exclusive(&self) -> bool {
        self.component_reads.is_empty()
            && self.component_writes.is_empty()
            && self.resource_reads.is_empty()
            && self.resource_writes.is_empty()
            && self.event_reads.is_empty()
    }

    /// The host-issued [`ComponentTypeId`] for this script's blob column, or
    /// `None` until [`crate::storage::register_script_components`] assigns it.
    pub fn component_type_id(&self) -> Option<ComponentTypeId> {
        self.component_type_id
    }

    /// This script's resolved [`Access`] - its declared name lists validated and
    /// mapped to the real engine ids ([`ComponentTypeId`]s and resource
    /// [`TypeId`](core::any::TypeId)s), plus the implicit `&mut self` write of its
    /// own column. Built at wiring by [`crate::access::resolve_script_access`] and
    /// consumed by the parallel runner for conflict detection.
    ///
    /// `None` for an *exclusive* script ([`Self::is_exclusive`]): a script with no
    /// declared access is run alone, so no `Access` is built for it. Also `None`
    /// before the resolution pass has run.
    pub fn resolved_access(&self) -> Option<&Access> {
        self.resolved_access.as_ref()
    }
}

/// A host-side table of registered Rust script types (a *type* table only), plus
/// the host's script-facing resource and event allowlists.
#[derive(Default)]
pub struct NativeScriptRegistry {
    by_id: HashMap<ScriptTypeId, ScriptTypeEntry>,
    resource_access: Arc<ResourceAccessRegistry>,
    event_access: Arc<EventAccessRegistry>,
}

impl NativeScriptRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Install the host's script-facing resource allowlist.
    ///
    /// One table serves both consumers, so a declaration and a live
    /// `cx.resource::<R>()` can never disagree about what a resource name means:
    /// [`resolve_script_access`](crate::access::resolve_script_access) resolves
    /// declared names against it, and every dispatch pass builds its
    /// [`ScriptSeams`](crate::ctx::ScriptSeams) from it. Called once at boot wiring,
    /// before access resolution.
    pub fn set_resource_access(&mut self, resources: ResourceAccessRegistry) {
        self.resource_access = Arc::new(resources);
    }

    /// The host's script-facing resource allowlist (empty until
    /// [`set_resource_access`](Self::set_resource_access) runs).
    pub fn resource_access(&self) -> &Arc<ResourceAccessRegistry> {
        &self.resource_access
    }

    /// Install the host's script-facing event allowlist.
    ///
    /// The event twin of [`set_resource_access`](Self::set_resource_access), and
    /// for the same reason: one table backs both the declared `event_read(..)`
    /// names and a live `Events::read::<E>(cx)`, so the two cannot disagree about what
    /// an event name means. Called once at boot wiring, before access resolution.
    pub fn set_event_access(&mut self, events: EventAccessRegistry) {
        self.event_access = Arc::new(events);
    }

    /// The host's script-facing event allowlist (empty until
    /// [`set_event_access`](Self::set_event_access) runs).
    pub fn event_access(&self) -> &Arc<EventAccessRegistry> {
        &self.event_access
    }

    /// The per-dispatch-pass seams built from this registry's allowlists - the
    /// one place both are handed to a [`ScriptCtx`](crate::ctx::ScriptCtx), so a new
    /// seam cannot be forgotten at one call site.
    pub fn seams(&self) -> crate::ctx::ScriptSeams {
        crate::ctx::ScriptSeams::new(self.resource_access.clone(), self.event_access.clone())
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

    pub fn script_reference_fields(&self) -> Result<ScriptReferenceFieldRegistry, ScriptReferenceFieldError> {
        let mut references = ScriptReferenceFieldRegistry::new();
        let mut entries = self.iter().collect::<Vec<_>>();
        entries.sort_unstable_by(|left, right| left.name().as_str().cmp(right.name().as_str()));
        for script in entries {
            let fields = script
                .fields()
                .iter()
                .filter_map(|field| {
                    let map_value = field.children.get(1).map(|value| value.kind);
                    node_ref_field(
                        &field.name,
                        field.container,
                        field.kind == FieldKind::NodeRef,
                        map_value == Some(FieldKind::NodeRef),
                    )
                })
                .collect();
            references
                .register_script(script.name().as_str(), fields)
                .map_err(|error| ScriptReferenceFieldError::DuplicateScript {
                    script: String::from(script.name().as_str()),
                    detail: error.to_string(),
                })?;
            let renamed = script
                .fields()
                .iter()
                .filter(|field| !field.former_names.is_empty())
                .map(|field| {
                    let former = field.former_names.iter().map(|name| String::from(*name));
                    (field.name.clone(), former.collect())
                })
                .collect();
            references.register_former_keys(script.name().as_str(), renamed);
            references.register_former_script_names(script.name().as_str(), script.former_names.clone());
        }
        Ok(references)
    }

    /// Register every script in `records`.
    ///
    /// `foreign` is the optional cross-language collision seam (boot wiring passes
    /// the managed store's claimed names). Validation is all-or-nothing: on any
    /// error the registry is left exactly as it was.
    ///
    /// Validation and staging are the shared core's: every record is checked and
    /// owned before anything is committed, so a failure anywhere leaves the
    /// registry untouched.
    pub fn register_records(
        &mut self,
        records: &[ScriptRecord],
        foreign: Option<&dyn ForeignClaims>,
    ) -> Result<(), RegistryError> {
        let staged = self.stage_records(records, foreign)?;
        self.by_id.extend(staged);
        Ok(())
    }

    /// Assign the host-issued [`ComponentTypeId`] for a registered script. Called
    /// by [`crate::storage::register_script_components`] once it has minted the
    /// script's dynamic id. Errors if no script with `script` is registered.
    pub(crate) fn assign_component_type_id(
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
    pub(crate) fn assign_resolved_access(&mut self, script: ScriptTypeId, access: Access) -> Result<(), RegistryError> {
        match self.by_id.get_mut(&script) {
            Some(entry) => {
                entry.resolved_access = Some(access);
                Ok(())
            }
            None => Err(RegistryError::NotRegistered { id: script }),
        }
    }
}

/// The remap entry of a field that holds node references, or `None` when it
/// holds none. `node_ref` says the field's own kind is a node reference and
/// `map_value_node_ref` that a dictionary's value is: the value itself is the
/// id, for a list or set each element is, and for a dictionary each value is.
/// A dictionary key is never a node reference; registration rejects one.
pub(crate) fn node_ref_field(
    name: &str,
    container: FieldContainer,
    node_ref: bool,
    map_value_node_ref: bool,
) -> Option<ScriptReferenceField> {
    let direct = ScriptReferenceValueShape::Direct;
    let shape = match container {
        FieldContainer::Single if node_ref => ScriptReferenceFieldShape::Value(direct),
        FieldContainer::List | FieldContainer::Set if node_ref => ScriptReferenceFieldShape::Sequence(direct),
        FieldContainer::Dictionary if map_value_node_ref => ScriptReferenceFieldShape::Dictionary {
            key: None,
            value: Some(direct),
        },
        _ => return None,
    };
    Some(ScriptReferenceField {
        name: String::from(name),
        shape,
    })
}

#[cfg(test)]
#[path = "tests/registry/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/registry/type_id_golden.rs"]
mod type_id_golden;

//! Macro support runtime: what the `#[script]`, `#[data]` and `#[options]`
//! macros emit paths into.
//!
//! Everything here is an implementation detail of the derive crates
//! (`acacia-script-rs-derive`, `acacia-net-derive`). The macros funnel *all*
//! generated paths through `::acacia_script_host::export::*`, which names
//! these items one by one, so a downstream plugin crate needs only a dependency
//! on `acacia-script-rs` (not on `linkme`, not on the ABI internals). Engine
//! crates that declare slice elements by hand name this module directly.
//!
//! # The three pieces
//!
//! - **Registration slices.** [`SCRIPT_RECORD_BUILDERS`] is a `linkme`
//!   distributed slice of *builder function pointers*. Each `#[script]` type
//!   registers one builder into it; the builder is a plain (non-`const`)
//!   function so it can use autoref-specialization probes (below) that `const`
//!   evaluation cannot. [`DATA_RECORD_BUILDERS`] is its data-asset twin, one
//!   builder per plugin-declared data type. The host walks both slices once,
//!   calls every builder, and registers the records they return.
//! - **Callback probes.** For each of the eight lifecycle traits there is a
//!   [`Probe`]-based autoref-specialization pair (`…Slot` / `…SlotFallback`)
//!   that resolves, at the *concrete* script type, to `Some(thunk)` when the
//!   type implements the trait and `None` when it does not - never naming the
//!   trait method in the `None` path. The mask is derived from the same slots
//!   in [`make_record`], so mask and slots can never disagree.
//! - **Construction and fields.** Safe per-type functions construct owned values
//!   and deserialize authored fields before values enter their typed columns.
//!
//! The autoref-specialization trick (dtolnay): a method call on `Probe<T>`
//! prefers the by-`&self` impl on `Probe<T>` (one autoref, gated on `T: Trait`)
//! over the by-`&self` impl on `&Probe<T>` (two autorefs, unconditional). When
//! `T: Trait` holds the first wins and yields `Some`; otherwise only the second
//! applies and yields `None`. Impl coherence makes the probe *exact*: every impl
//! of a callback trait is visible crate-globally at monomorphization.

use alloc::boxed::Box;
use core::any::Any;
use core::marker::PhantomData;

use linkme::distributed_slice;

// Derive macros emit paths into this module.
#[doc(hidden)]
pub use ::alloc::{string::String, vec::Vec};

use crate::callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit,
    OnApplicationResumed, OnApplicationSuspended, OnDestroy, OnDisable, OnEnable, OnLowMemory, Start, Update,
};
use crate::ctx::ScriptCtx;
pub use crate::field_access::{CaptureScriptFields, ScriptFieldAccess, ScriptFieldValues};
pub use crate::inspector_keys::field_drawer_identity;
use crate::mask::Callback;

// Re-export the third-party crate and ABI types the generated code names, so a
// plugin crate depends only on `acacia-script-rs`. The `#[script]` expansion
// passes `crate = ::acacia_script_host::export::linkme` to linkme's element
// macro, so linkme's own generated code resolves through this re-export too.
pub use crate::registry::records::{
    AccessList, AccessName, CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_EVENT_READ,
    CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, CallbackStatus, CallbackThunk, ConstructThunk, DataRecord,
    DeserializeStatus, DeserializeThunk, FieldAttribute, FieldMeta, InspectorArgument, InspectorAttribute,
    InspectorValue, LayoutClaim, OptCallbackThunk, ScriptPresentation, ScriptRecord,
};

// What `call_read(..)` and `call_write(..)` expand through: the call types'
// claims and the merge that folds them into the record's access lists.
pub use crate::access::{AccessDeclaration, CallAccess, layout_claim};
pub use ::linkme;
#[cfg(feature = "plugin")]
pub use acacia_script_manifest::editor::EditorWindowInstances;
pub use acacia_script_manifest::{FieldContainer, FieldKind};
pub use acacia_tree;

// The authored-value tree and its binary encoding, re-exported so a plugin
// crate that builds authored fields by hand (the editor gizmo bridge) names them
// through `__private` without its own `acacia-binary` dependency.
pub use acacia_binary::binary_value::encode_table;
pub use acacia_binary::{Table, Value};
pub use acacia_dylib::guard_entry_point;
pub use acacia_script_fields::ReplicationPolicy;
pub use acacia_scripting_core::ScriptTypeId;

// The authored-`#[field]` deserialization surface the derive emits paths into:
// the per-type `DeserializeFields` impl it generates, the `FieldValue` bound it
// requires of each `#[field]`'s type (the unsupported-type compile probe), the
// thunk it registers, the scripting-core parse view / error the two use, and the
// default-field payload builder the derive fills from a `Default` instance.
pub use crate::fields::{
    AuthoredFieldError, AuthoredScriptFields, DeserializeFields, FieldElement, FieldTable, FieldValue,
    enum_to_authored, field_deserialize_thunk, read_enum_field, read_enum_list, read_table, read_table_into,
    read_table_list, table_to_authored,
};

// The reference `#[field]` type, re-exported so the derive names it (and any
// author-supplied default expression that mentions it) through `__private`.
pub use crate::reference::NodeId;

// The engine `Component` trait, re-exported so the `#[script]` expansion can emit
// `impl Component for <Script>` naming only `acacia-script-rs`. A script struct
// *is* its ECS component (its blob column stores the struct directly), so it
// carries the same `name() -> &str` seam engine components use; `ScriptCtx`'s
// typed component access resolves that name to the host-issued id without ever
// running `ComponentTypeId::of` plugin-side. See [`crate::ctx`].
pub use acacia_ecs::{Component, ComponentClone, EnableableComponent};

// The engine asset traits, re-exported so the `#[data]` expansion can emit
// `Resource` and `Asset` impls naming only `acacia-script-rs`. A data type is a
// loadable asset, and its `Asset::TYPE_NAME` is the catalog id the host derives
// from the same registered data identity.
pub use acacia_core::{Asset, Resource};

/// The distributed slice of per-script record builders. `#[script]` appends one
/// builder; the host walks the whole slice at registration time.
///
/// The element is a builder *function pointer* rather than a `ScriptRecord`
/// value because a record's callback slots are computed by autoref probes,
/// which are not `const`-evaluable - so the record is assembled at runtime, once.
#[distributed_slice]
pub static SCRIPT_RECORD_BUILDERS: [fn() -> ScriptRecord] = [..];

/// The distributed slice of per-data-type record builders, the data-asset twin
/// of [`SCRIPT_RECORD_BUILDERS`]. The `#[data]` attribute appends one builder;
/// the host walks the whole slice at registration time.
///
/// The two slices are independent: a plugin may declare only scripts, only data
/// types, or both, and registration takes whichever slices are non-empty.
#[distributed_slice]
pub static DATA_RECORD_BUILDERS: [fn() -> DataRecord] = [..];

/// The distributed slice of `#[options]` schema builders.
#[distributed_slice]
pub static OPTIONS_SCHEMA_BUILDERS: [fn() -> crate::ctx::PersistenceTypeSchema] = [..];

/// The distributed slice of `#[project_settings("key")]` claims.
#[distributed_slice]
pub static PROJECT_SETTINGS_CLAIMS: [fn() -> acacia_app::RustProjectSettingsClaim<'static>] = [..];

pub use acacia_app::RustProjectSettingsClaim;

/// Build the [`crate::ctx::PersistenceTypeSchema`] for a `#[serializable]` `#[options]` type.
pub fn build_options_schema<T: acacia_tree::TreeObject>() -> crate::ctx::PersistenceTypeSchema {
    let fields = T::FIELDS
        .iter()
        .map(|(name, type_name)| crate::ctx::PersistenceFieldSchema::new(*name, *type_name))
        .collect();
    crate::ctx::PersistenceTypeSchema::new(T::NAME, T::SIMPLE_NAME, Some(T::TYPE_ID), fields)
}

/// Build the [`acacia_app::RustProjectSettingsClaim`] for a `#[data]`
/// `#[project_settings("key")]` type, validating tables strictly with
/// `acacia_tree::read_data_asset`.
pub fn build_project_settings_claim<T: crate::ctx::ProjectSettingsType>()
-> acacia_app::RustProjectSettingsClaim<'static> {
    fn validate<T: acacia_tree::TreeObject>(table: &acacia_binary::Table) -> Result<(), alloc::string::String> {
        acacia_tree::read_data_asset::<T>(table)
            .map(|_| ())
            .map_err(|error| alloc::string::ToString::to_string(&error))
    }
    acacia_app::RustProjectSettingsClaim {
        key: T::KEY,
        type_name: T::NAME,
        header: T::SIMPLE_NAME,
        validate: validate::<T>,
    }
}

/// Assemble one script's [`ScriptRecord`] from its name, resolved callback
/// slots, and declared-access lists.
///
/// The callback mask is derived here *from the slots* (a bit is set exactly when
/// its slot is `Some`), so the mask and the slots are single-sourced and can
/// never drift - the very invariant the host registry re-checks and rejects.
/// `slots` and the mask iteration are both in [`Callback::ALL`] order.
///
/// `T: Clone` is required (alongside `Default`) because the record carries a
/// deep-clone thunk: the blob column storing `T` is deep-copied, not
/// bitwise-copied, when a prototype is instantiated. `Send + Sync + 'static` is
/// required because each script instance is stored in lifetime-erased,
/// thread-safe ECS column storage.
///
/// `deserialize` is passed in rather than derived from `T` so this function
/// stays free of a `DeserializeFields` bound: the `#[script]` derive supplies
/// the real [`field_deserialize_thunk::<T>`], while hand-built records (tests,
/// and any script with no `#[field]` machinery) can pass the no-op
/// [`deserialize_thunk::<T>`].
///
/// `fields` is the script's authored-field metadata (a `'static` [`FieldMeta`]
/// array in `#[field]` declaration order, [`EMPTY_FIELDS`] when it has none).
/// Missing authored values are not materialized into metadata: the construct
/// thunk applies the script's real `Default`, then deserialization overlays only
/// explicit values.
///
/// The record's `execution_order`, published field defaults, layout claims,
/// menu presentation, requirements and former names start at their neutral
/// values (`0`, none, none, the default place, none, none); the `#[script]`
/// derive assigns them onto the returned record after this call, so
/// hand-built records (tests, field-less scripts) need not mention them.
pub fn make_record<T: Default + Clone + Send + Sync + 'static>(
    name: &'static str,
    deserialize: DeserializeThunk,
    slots: [OptCallbackThunk; 14],
    access: [AccessList; 5],
    fields: &'static [FieldMeta],
) -> ScriptRecord {
    let mut mask: u32 = 0;
    for (i, cb) in Callback::ALL.iter().enumerate() {
        if slots[i].is_some() {
            mask |= cb.mask_bit();
        }
    }

    ScriptRecord {
        name,
        callback_mask: mask,
        execution_order: 0,
        size: core::mem::size_of::<T>(),
        align: core::mem::align_of::<T>(),
        construct: construct_thunk::<T>,
        behavior: None,
        register_column: register_column::<T>,
        deserialize,
        awake: slots[0],
        on_enable: slots[1],
        start: slots[2],
        update: slots[3],
        fixed_update: slots[4],
        late_update: slots[5],
        on_disable: slots[6],
        on_destroy: slots[7],
        on_application_quit: slots[8],
        on_application_focus_gained: slots[9],
        on_application_focus_lost: slots[10],
        on_application_suspended: slots[11],
        on_application_resumed: slots[12],
        on_low_memory: slots[13],
        network_type_id: acacia_scripting_core::ScriptTypeId::from_name(name).value(),
        rpc_methods: &[],
        invoke_rpc: None,
        methods: &[],
        invoke_method: None,
        component_reads: access[0],
        component_writes: access[1],
        resource_reads: access[2],
        resource_writes: access[3],
        event_reads: access[4],
        fields,
        field_access: None,
        field_defaults: &[],
        layout_claims: &[],
        presentation: ScriptPresentation::NONE,
        requires: &[],
        former_names: &[],
    }
}

/// Assemble one data type's [`DataRecord`] from its name, deserialize thunk and
/// authored-field metadata.
///
/// The data-asset counterpart of [`make_record`], and shorter for the reasons
/// the record itself is: a data type is deserialized from a file, never
/// attached to a node, so there are no callback slots to probe, no mask to
/// derive, and no declared-access lists to carry.
///
/// The bound drops `Clone`, which [`make_record`] demands only because a script
/// record carries a deep-clone thunk for the archetype blob column prototype
/// instantiation copies. A data instance is never such a column, so `Default`
/// (for the construct thunk) plus `Send + Sync + 'static` is the whole
/// requirement.
///
/// `deserialize` is passed in rather than derived from `T` for the same reason
/// as in [`make_record`]: the real [`field_deserialize_thunk::<T>`] when the
/// macro has a `DeserializeFields` impl to name, the no-op
/// [`deserialize_thunk::<T>`] otherwise.
///
/// The record's published field defaults start at their neutral value (none);
/// the `#[data]` macro assigns them onto the returned record after this call,
/// so hand-built records need not mention them.
pub fn make_data_record<T: Default + Send + Sync + 'static>(
    name: &'static str,
    deserialize: DeserializeThunk,
    fields: &'static [FieldMeta],
) -> DataRecord {
    DataRecord {
        name,
        size: core::mem::size_of::<T>(),
        align: core::mem::align_of::<T>(),
        construct: construct_thunk::<T>,
        deserialize,
        fields,
        field_defaults: &[],
    }
}

/// Render a script's `#[field]` defaults as the `'static` AVAL table payload a
/// [`ScriptRecord`] points at. The derive builds `entries` from the script
/// type's `Default` (one entry per `#[field]`, keyed by its unique field name,
/// via [`FieldValue::to_authored`]), and the blob is leaked deliberately: it
/// must outlive every host read of the record, which lasts the whole process.
/// Called at most once per script type, from its record builder.
///
/// # Panics
///
/// Panics if a default holds a string or list longer than `u32::MAX`, which
/// the payload's length prefixes cannot represent. The builder has no error
/// channel, and it already runs the type's `Default`, which may panic too.
pub fn leak_field_defaults(entries: Vec<(String, Value)>) -> &'static [u8] {
    let table: Table = entries.into_iter().collect();
    let bytes = encode_table(&table).expect("a `#[field]` default must fit the payload's u32 length prefixes");
    Vec::leak(bytes)
}

/// The empty authored-field metadata array (a script with no `#[field]`s).
pub const EMPTY_FIELDS: &[FieldMeta] = &[];

pub fn field_access<T>() -> ScriptFieldAccess
where
    T: CaptureScriptFields + DeserializeFields + Default + Clone + Send + Sync + 'static,
{
    ScriptFieldAccess {
        capture: crate::field_access::capture::<T>,
        prepare: crate::field_access::prepare::<T>,
    }
}

/// Borrow a `'static` [`AccessName`] array as an [`AccessList`].
pub const fn access_list(names: &'static [AccessName]) -> AccessList {
    names
}

pub fn construct_thunk<T: Default + Send + Sync + 'static>() -> Box<dyn Any + Send + Sync> {
    Box::new(T::default())
}

pub fn register_column<T: Clone + Send + Sync + 'static>(
    world: &mut acacia_ecs::World,
    id: acacia_ecs::ComponentTypeId,
    name: &'static str,
) {
    world.component_registry_mut().register_typed_by_id::<T>(id, name);
    world.component_registry_mut().register_dynamic_enablement(id);
}

pub fn deserialize_thunk<T: 'static>(instance: &mut dyn Any, _payload: &[u8]) -> DeserializeStatus {
    if instance.is::<T>() {
        DeserializeStatus::OK
    } else {
        DeserializeStatus::INSTANCE_TYPE_MISMATCH
    }
}

/// The autoref-specialization carrier. `#[script]` writes
/// `Probe::<Ty>(PhantomData).<cb>_slot()` for each callback `cb`; method
/// resolution picks the gated `…Slot` impl when `Ty` implements the trait and
/// the unconditional `…SlotFallback` impl otherwise.
pub struct Probe<T>(pub PhantomData<T>);
pub use crate::behavior::export::{BehaviorSlot, BehaviorSlotFallback, behavior_thunk};
pub use crate::methods::export::{MethodSlot, MethodSlotFallback};

pub trait RpcSlot {
    fn rpc_slot(&self) -> (&'static [crate::rpc::ScriptRpcMethod], Option<crate::rpc::RpcThunk>);
}

pub trait RpcSlotFallback {
    fn rpc_slot(&self) -> (&'static [crate::rpc::ScriptRpcMethod], Option<crate::rpc::RpcThunk>);
}

impl<T: crate::rpc::ScriptRpcMethods + 'static> RpcSlot for Probe<T> {
    fn rpc_slot(&self) -> (&'static [crate::rpc::ScriptRpcMethod], Option<crate::rpc::RpcThunk>) {
        (T::rpc_methods(), Some(rpc_thunk::<T>))
    }
}

impl<T> RpcSlotFallback for &Probe<T> {
    fn rpc_slot(&self) -> (&'static [crate::rpc::ScriptRpcMethod], Option<crate::rpc::RpcThunk>) {
        (&[], None)
    }
}

fn rpc_thunk<T: crate::rpc::ScriptRpcMethods + 'static>(
    instance: &mut dyn Any,
    ctx: &mut ScriptCtx<'_>,
    method: u64,
    arguments: &[u8],
) -> CallbackStatus {
    let Some(instance) = instance.downcast_mut::<T>() else {
        return CallbackStatus::FAULT;
    };
    match guard_entry_point("script RPC", || instance.invoke_rpc(ctx, method, arguments)) {
        Ok(Ok(())) => CallbackStatus::OK,
        _ => CallbackStatus::FAULT,
    }
}

/// Generate, for one callback trait, its dispatch thunk plus the autoref
/// `…Slot` / `…SlotFallback` probe pair. All three items live in this module so
/// the emitted code is a single method call per callback.
macro_rules! define_callback_probe {
    ($trait:ident, $method:ident, $thunk:ident, $slot_trait:ident, $fallback_trait:ident, $slot_method:ident) => {
        pub fn $thunk<T: $trait + 'static>(inst: &mut dyn Any, ctx: &mut ScriptCtx) -> CallbackStatus {
            let Some(instance) = inst.downcast_mut::<T>() else {
                return CallbackStatus::FAULT;
            };
            let outcome = guard_entry_point(concat!("script callback ", stringify!($trait)), || {
                instance.$method(ctx)
            });
            if outcome.is_ok() {
                CallbackStatus::OK
            } else {
                CallbackStatus::FAULT
            }
        }

        /// The "implemented" arm: gated on `T: $trait`, one autoref from
        /// `Probe<T>`, yields `Some(thunk)`.
        pub trait $slot_trait {
            /// Resolve this callback's slot to `Some(thunk)`.
            fn $slot_method(&self) -> OptCallbackThunk;
        }
        impl<T: $trait + 'static> $slot_trait for Probe<T> {
            fn $slot_method(&self) -> OptCallbackThunk {
                Some($thunk::<T> as CallbackThunk)
            }
        }

        /// The "unimplemented" arm: unconditional, two autorefs from `Probe<T>`,
        /// yields `None` and never names the trait method.
        pub trait $fallback_trait {
            /// Resolve this callback's slot to `None`.
            fn $slot_method(&self) -> OptCallbackThunk;
        }
        impl<T> $fallback_trait for &Probe<T> {
            fn $slot_method(&self) -> OptCallbackThunk {
                None
            }
        }
    };
}

define_callback_probe!(Awake, awake, awake_thunk, AwakeSlot, AwakeSlotFallback, awake_slot);
define_callback_probe!(
    OnEnable,
    on_enable,
    on_enable_thunk,
    OnEnableSlot,
    OnEnableSlotFallback,
    on_enable_slot
);
define_callback_probe!(Start, start, start_thunk, StartSlot, StartSlotFallback, start_slot);
define_callback_probe!(
    Update,
    update,
    update_thunk,
    UpdateSlot,
    UpdateSlotFallback,
    update_slot
);
define_callback_probe!(
    FixedUpdate,
    fixed_update,
    fixed_update_thunk,
    FixedUpdateSlot,
    FixedUpdateSlotFallback,
    fixed_update_slot
);
define_callback_probe!(
    LateUpdate,
    late_update,
    late_update_thunk,
    LateUpdateSlot,
    LateUpdateSlotFallback,
    late_update_slot
);
define_callback_probe!(
    OnDisable,
    on_disable,
    on_disable_thunk,
    OnDisableSlot,
    OnDisableSlotFallback,
    on_disable_slot
);
define_callback_probe!(
    OnDestroy,
    on_destroy,
    on_destroy_thunk,
    OnDestroySlot,
    OnDestroySlotFallback,
    on_destroy_slot
);
define_callback_probe!(
    OnApplicationQuit,
    on_application_quit,
    on_application_quit_thunk,
    OnApplicationQuitSlot,
    OnApplicationQuitSlotFallback,
    on_application_quit_slot
);
define_callback_probe!(
    OnApplicationFocusGained,
    on_application_focus_gained,
    on_application_focus_gained_thunk,
    OnApplicationFocusGainedSlot,
    OnApplicationFocusGainedSlotFallback,
    on_application_focus_gained_slot
);
define_callback_probe!(
    OnApplicationFocusLost,
    on_application_focus_lost,
    on_application_focus_lost_thunk,
    OnApplicationFocusLostSlot,
    OnApplicationFocusLostSlotFallback,
    on_application_focus_lost_slot
);
define_callback_probe!(
    OnApplicationSuspended,
    on_application_suspended,
    on_application_suspended_thunk,
    OnApplicationSuspendedSlot,
    OnApplicationSuspendedSlotFallback,
    on_application_suspended_slot
);
define_callback_probe!(
    OnApplicationResumed,
    on_application_resumed,
    on_application_resumed_thunk,
    OnApplicationResumedSlot,
    OnApplicationResumedSlotFallback,
    on_application_resumed_slot
);
define_callback_probe!(
    OnLowMemory,
    on_low_memory,
    on_low_memory_thunk,
    OnLowMemorySlot,
    OnLowMemorySlotFallback,
    on_low_memory_slot
);

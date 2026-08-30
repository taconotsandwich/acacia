//! Macro support runtime: the `__private` module the `#[script]` and
//! `export_scripts!` macros emit paths into.
//!
//! Everything here is an implementation detail of the derive crate
//! (`acacia-script-rs-derive`). It is `#[doc(hidden)]` and carries no
//! stability guarantee - a script author never names anything in this module
//! directly, and the macros funnel *all* generated paths through
//! `::acacia_script_rs::__private::*` so a downstream plugin crate needs only a
//! dependency on `acacia-script-rs` (not on `linkme`, not on the ABI internals).
//!
//! # The three pieces
//!
//! - **Registration slices.** [`SCRIPT_RECORD_BUILDERS`] is a `linkme`
//!   distributed slice of *builder function pointers*. Each `#[script]` type
//!   registers one builder into it; the builder is a plain (non-`const`)
//!   function so it can use autoref-specialization probes (below) that `const`
//!   evaluation cannot. [`DATA_RECORD_BUILDERS`] is its data-asset twin, one
//!   builder per plugin-declared data type. [`scripts_manifest`] walks both
//!   slices once, calls every builder, and hands back a `'static`
//!   [`ScriptManifest`] pointer - exactly what the `_acacia_scripts` symbol
//!   `export_scripts!` emits returns.
//! - **Callback probes.** For each of the eight lifecycle traits there is a
//!   [`Probe`]-based autoref-specialization pair (`…Slot` / `…SlotFallback`)
//!   that resolves, at the *concrete* script type, to `Some(thunk)` when the
//!   type implements the trait and `None` when it does not - never naming the
//!   trait method in the `None` path. The mask is derived from the same slots
//!   in [`make_record`], so mask and slots can never disagree.
//! - **Fixed thunks.** [`construct_thunk`], [`drop_thunk`], and
//!   [`deserialize_thunk`] are the always-present `extern "C"` thunks every
//!   record carries.
//!
//! The autoref-specialization trick (dtolnay): a method call on `Probe<T>`
//! prefers the by-`&self` impl on `Probe<T>` (one autoref, gated on `T: Trait`)
//! over the by-`&self` impl on `&Probe<T>` (two autorefs, unconditional). When
//! `T: Trait` holds the first wins and yields `Some`; otherwise only the second
//! applies and yields `None`. Impl coherence makes the probe *exact*: every impl
//! of a callback trait is visible crate-globally at monomorphization.

#![allow(clippy::missing_safety_doc)]

use core::ffi::c_void;
use core::marker::PhantomData;

use linkme::distributed_slice;

// Derive macros emit paths into this module.
#[doc(hidden)]
pub use ::alloc::{string::String, vec::Vec};

use crate::callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost,
    OnApplicationQuit, OnDestroy, OnDisable, OnEnable, Start, Update,
};
use crate::ctx::ScriptCtx;
use crate::mask::Callback;

// Re-export the third-party crate and ABI types the generated code names, so a
// plugin crate depends only on `acacia-script-rs`. The `#[script]` expansion
// passes `crate = ::acacia_script_rs::__private::linkme` to linkme's element
// macro, so linkme's own generated code resolves through this re-export too.
pub use crate::abi::{
    AccessList, AccessName, CallbackStatus, CallbackThunk, CloneThunk, ConstructThunk, DataRecord,
    DeserializeStatus, DeserializeThunk, DropThunk, FieldKind, FieldMeta, LayoutClaim,
    OptCallbackThunk, ScriptManifest, ScriptRecord, CLAIM_AXIS_EVENT_READ,
    CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, FIELD_FLAG_LIST, SCRIPT_ABI_REVISION,
};
pub use ::linkme;

// The authored-value model and its binary encoding, re-exported so the derive's
// generated defaults builder names them through `__private` (the same reason the
// field traits below are re-exported).
pub use acacia_dylib::guard_entry_point;
pub use acacia_scripting_core::field_tlv::{encode_fields, AuthoredValue};

// The authored-`#[field]` deserialization surface the derive emits paths into:
// the per-type `DeserializeFields` impl it generates, the `FieldValue` bound it
// requires of each `#[field]`'s type (the unsupported-type compile probe), the
// thunk it registers, the scripting-core parse view / error the two use, and the
// default-field payload builder the derive fills from a `Default` instance.
pub use crate::fields::{
    field_deserialize_thunk, AuthoredFieldError, AuthoredScriptFields, DeserializeFields,
    FieldElement, FieldValue,
};

// The reference `#[field]` type, re-exported so the derive names it (and any
// author-supplied default expression that mentions it) through `__private`.
pub use crate::reference::NodeRef;

// The engine `Component` trait, re-exported so the `#[script]` expansion can emit
// `impl Component for <Script>` naming only `acacia-script-rs`. A script struct
// *is* its ECS component (its blob column stores the struct directly), so it
// carries the same `name() -> &str` seam engine components use; `ScriptCtx`'s
// typed component access resolves that name to the host-issued id without ever
// running `ComponentTypeId::of` plugin-side. See [`crate::ctx`].
pub use acacia_ecs::Component;

// The engine asset traits, re-exported so the `#[data]` expansion can emit
// `Resource` and `Asset` impls naming only `acacia-script-rs`. A data type is a
// loadable asset, and its `Asset::TYPE_NAME` is the catalog id the host derives
// from the same registered data identity.
pub use acacia_core::{Asset, Resource};

/// The distributed slice of per-script record builders. `#[script]` appends one
/// builder; [`scripts_manifest`] walks the whole slice at manifest time.
///
/// The element is a builder *function pointer* rather than a `ScriptRecord`
/// value because a record's callback slots are computed by autoref probes,
/// which are not `const`-evaluable - so the record is assembled at runtime, once.
#[distributed_slice]
pub static SCRIPT_RECORD_BUILDERS: [fn() -> ScriptRecord] = [..];

/// The distributed slice of per-data-type record builders, the data-asset twin
/// of [`SCRIPT_RECORD_BUILDERS`]. The `#[data]` attribute appends one builder;
/// [`scripts_manifest`] walks the whole slice at manifest time.
///
/// The two slices are independent: a plugin may declare only scripts, only data
/// types, or both, and the manifest carries whichever sections are non-empty.
#[distributed_slice]
pub static DATA_RECORD_BUILDERS: [fn() -> DataRecord] = [..];

/// Build (once) and return a pointer to the process-wide `'static`
/// [`ScriptManifest`] for this plugin, by walking [`SCRIPT_RECORD_BUILDERS`]
/// and [`DATA_RECORD_BUILDERS`].
///
/// `export_scripts!` emits the `_acacia_scripts` symbol as a thin wrapper
/// around this. The manifest and its record arrays are leaked deliberately:
/// they must outlive every host read of the manifest, which lasts the whole
/// process.
pub fn scripts_manifest() -> *const ScriptManifest {
    use acacia_core::__private::sync::Once;

    static MANIFEST: Once<ScriptManifest> = Once::new();
    MANIFEST.get_or_init(|| {
        let records: Vec<ScriptRecord> =
            SCRIPT_RECORD_BUILDERS.iter().map(|build| build()).collect();
        let data_records: Vec<DataRecord> =
            DATA_RECORD_BUILDERS.iter().map(|build| build()).collect();
        if records.is_empty() && data_records.is_empty() {
            return ScriptManifest::EMPTY;
        }
        let (record_count, records) = leak_section(records);
        let (data_record_count, data_records) = leak_section(data_records);
        ScriptManifest {
            abi_revision: SCRIPT_ABI_REVISION,
            record_count,
            records,
            data_record_count,
            data_records,
        }
    }) as *const ScriptManifest
}

/// Leak one built record array into the `(count, pointer)` pair a
/// [`ScriptManifest`] section is, keeping the ABI's "pointer is null when the
/// count is zero" encoding that [`ScriptManifest::EMPTY`] establishes - a
/// zero-length `Vec::leak` would hand back a dangling non-null pointer instead.
///
/// The sections are leaked independently so that neither empties the other: a
/// plugin that declares data types but no scripts still publishes its data
/// records.
fn leak_section<T: 'static>(built: Vec<T>) -> (usize, *const T) {
    if built.is_empty() {
        return (0, core::ptr::null());
    }
    let leaked: &'static [T] = Vec::leak(built);
    (leaked.len(), leaked.as_ptr())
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
/// The record's `execution_order`, published field defaults, and layout claims
/// start at their neutral values (`0`, none, none); the `#[script]` derive
/// assigns all three onto the returned record after this call, so hand-built
/// records (tests, field-less scripts) need not mention them.
pub fn make_record<T: Default + Clone + Send + Sync + 'static>(
    name: &'static str,
    deserialize: DeserializeThunk,
    slots: [OptCallbackThunk; 11],
    access: [AccessList; 5],
    fields: &'static [FieldMeta],
) -> ScriptRecord {
    let mut mask: u16 = 0;
    for (i, cb) in Callback::ALL.iter().enumerate() {
        if slots[i].is_some() {
            mask |= cb.mask_bit();
        }
    }

    ScriptRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        callback_mask: mask,
        execution_order: 0,
        size: core::mem::size_of::<T>(),
        align: core::mem::align_of::<T>(),
        construct: construct_thunk::<T>,
        drop_in_place: drop_thunk::<T>,
        clone: clone_thunk::<T>,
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
        component_reads: access[0],
        component_writes: access[1],
        resource_reads: access[2],
        resource_writes: access[3],
        event_reads: access[4],
        fields: fields.as_ptr(),
        field_count: fields.len(),
        field_defaults: core::ptr::null(),
        field_defaults_len: 0,
        layout_claims: core::ptr::null(),
        layout_claim_count: 0,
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
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        size: core::mem::size_of::<T>(),
        align: core::mem::align_of::<T>(),
        construct: construct_thunk::<T>,
        drop_in_place: drop_thunk::<T>,
        deserialize,
        fields: fields.as_ptr(),
        field_count: fields.len(),
        field_defaults: core::ptr::null(),
        field_defaults_len: 0,
    }
}

/// Render a script's `#[field]` defaults as the `'static` field-TLV blob a
/// [`ScriptRecord`] points at. The derive builds `entries` from the script
/// type's `Default` (one entry per `#[field]`, via
/// [`FieldValue::to_authored`]), and the blob is leaked deliberately: it must
/// outlive every host read of the manifest, which lasts the whole process -
/// exactly like the manifest itself in [`scripts_manifest`]. Called at most
/// once per script type (from its record builder, which the manifest walk runs
/// once).
pub fn leak_field_defaults(entries: Vec<(String, AuthoredValue)>) -> &'static [u8] {
    Vec::leak(encode_fields(&entries))
}

/// Build one [`LayoutClaim`] for the declared name `name` on `axis` (one of the
/// `CLAIM_AXIS_*` constants), recording `T`'s size and alignment **in the
/// calling compilation graph** - which is the whole point: the derive expands
/// this in the plugin, so the claim carries the plugin's layout for the host to
/// verify against its own.
pub const fn layout_claim<T>(name: &'static str, axis: usize) -> LayoutClaim {
    LayoutClaim {
        name: access_name(name),
        axis,
        size: core::mem::size_of::<T>(),
        align: core::mem::align_of::<T>(),
    }
}

/// Wrap a `'static` field key, its [`FieldKind`], list-ness, and optional asset
/// target as a [`FieldMeta`] (a `const` the generated per-type static array is
/// built from). For a `Vec<T>` field, the kind and asset target are `T`'s and
/// `list` is `true`.
pub const fn field_meta(
    name: &'static str,
    kind: FieldKind,
    list: bool,
    asset_type: Option<&'static str>,
) -> FieldMeta {
    let (asset_type_ptr, asset_type_len) = match asset_type {
        Some(asset_type) => (asset_type.as_ptr(), asset_type.len()),
        None => (core::ptr::null(), 0),
    };
    FieldMeta {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        asset_type_ptr,
        asset_type_len,
        kind: kind as u32,
        flags: if list { FIELD_FLAG_LIST } else { 0 },
    }
}

/// The empty authored-field metadata array (a script with no `#[field]`s).
pub const EMPTY_FIELDS: &[FieldMeta] = &[];

/// Wrap a `'static` name string as an [`AccessName`] (a `const` the generated
/// per-axis static arrays are built from).
pub const fn access_name(s: &'static str) -> AccessName {
    AccessName {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

/// Wrap a `'static` [`AccessName`] array as an [`AccessList`].
pub const fn access_list(names: &'static [AccessName]) -> AccessList {
    AccessList {
        names: names.as_ptr(),
        count: names.len(),
    }
}

/// The empty declared-access list (an axis with no declared access).
pub const EMPTY_ACCESS: AccessList = AccessList::EMPTY;

/// Default-construct a `T` into caller-provided storage. The always-present
/// construct thunk; requires `T: Default` (the `#[script]` requirement).
pub unsafe extern "C" fn construct_thunk<T: Default>(dst: *mut c_void) {
    // SAFETY: `dst` points to `size_of::<T>()` bytes aligned to `align_of::<T>()`
    // per the ABI; `write` initializes without dropping uninitialized memory.
    unsafe { core::ptr::write(dst as *mut T, T::default()) }
}

/// Drop a `T` in place. The always-present drop thunk.
pub unsafe extern "C" fn drop_thunk<T>(inst: *mut c_void) {
    // SAFETY: `inst` points to a live, initialized `T` per the ABI.
    unsafe { core::ptr::drop_in_place(inst as *mut T) }
}

/// Deep-clone a `T` from `src` into caller-provided storage. The always-present
/// clone thunk; requires `T: Clone` (the second `#[script]` requirement). Backs
/// the dynamic component's clone glue so prototype instantiation deep-copies the
/// script blob column instead of aliasing the source's heap allocations.
pub unsafe extern "C" fn clone_thunk<T: Clone>(src: *const c_void, dst: *mut c_void) {
    // SAFETY: `src` points to a live, initialized `T`; `dst` points to
    // `size_of::<T>()` bytes aligned to `align_of::<T>()` per the ABI. We read a
    // shared reference to clone `src` (never moving out of it), then `write` the
    // clone into `dst` without dropping the uninitialized destination bytes.
    unsafe {
        let cloned = (*(src as *const T)).clone();
        core::ptr::write(dst as *mut T, cloned);
    }
}

/// The no-op authored-field deserialize thunk: applies nothing and reports
/// success, leaving every field at its `Default`.
///
/// Real `#[script]`-derived records carry [`field_deserialize_thunk`], which
/// reads each `#[field]` from the authored payload. This no-op is for records
/// that carry no field machinery - hand-built manifests in tests, and any
/// callsite that has no `DeserializeFields` impl to name.
pub unsafe extern "C" fn deserialize_thunk<T>(
    _inst: *mut c_void,
    _payload: *const u8,
    _payload_len: usize,
) -> DeserializeStatus {
    DeserializeStatus::OK
}

/// The autoref-specialization carrier. `#[script]` writes
/// `Probe::<Ty>(PhantomData).<cb>_slot()` for each callback `cb`; method
/// resolution picks the gated `…Slot` impl when `Ty` implements the trait and
/// the unconditional `…SlotFallback` impl otherwise.
pub struct Probe<T>(pub PhantomData<T>);

/// Generate, for one callback trait, its dispatch thunk plus the autoref
/// `…Slot` / `…SlotFallback` probe pair. All three items live in this module so
/// the emitted code is a single method call per callback.
macro_rules! define_callback_probe {
    ($trait:ident, $method:ident, $thunk:ident, $slot_trait:ident, $fallback_trait:ident, $slot_method:ident) => {
        /// Dispatch thunk: cast `inst` to the concrete type and call its method.
        ///
        /// The guard catches in the plugin image, before a user panic can cross
        /// the dylib boundary into the host's separately linked Rust runtime.
        pub unsafe extern "C" fn $thunk<T: $trait>(
            inst: *mut c_void,
            ctx: *mut ScriptCtx,
        ) -> CallbackStatus {
            let outcome =
                guard_entry_point(concat!("script callback ", stringify!($trait)), || {
                    // SAFETY: `inst` is a `*mut T` and `ctx` a live `ScriptCtx`,
                    // per the ABI. The trait bound guarantees the method exists.
                    unsafe { (&mut *(inst as *mut T)).$method(&mut *ctx) }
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
        impl<T: $trait> $slot_trait for Probe<T> {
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

define_callback_probe!(
    Awake,
    awake,
    awake_thunk,
    AwakeSlot,
    AwakeSlotFallback,
    awake_slot
);
define_callback_probe!(
    OnEnable,
    on_enable,
    on_enable_thunk,
    OnEnableSlot,
    OnEnableSlotFallback,
    on_enable_slot
);
define_callback_probe!(
    Start,
    start,
    start_thunk,
    StartSlot,
    StartSlotFallback,
    start_slot
);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A data type with no script beside it. This crate's own test binary
    /// declares no `#[script]`, so registering one data builder produces the
    /// exact asymmetry the manifest walk has to survive: an empty script
    /// section and a populated data section.
    #[derive(Default)]
    struct OnlyData;

    fn build_only_data() -> DataRecord {
        make_data_record::<OnlyData>(
            "acacia_script_rs::OnlyData",
            deserialize_thunk::<OnlyData>,
            EMPTY_FIELDS,
        )
    }

    #[distributed_slice(DATA_RECORD_BUILDERS)]
    static ONLY_DATA_BUILDER: fn() -> DataRecord = build_only_data;

    #[test]
    fn manifest_publishes_data_records_without_any_scripts() {
        // SAFETY: `scripts_manifest` returns a pointer to a `'static` manifest.
        let manifest = unsafe { &*scripts_manifest() };

        assert_eq!(manifest.record_count, 0);
        assert!(manifest.records.is_null());
        assert_eq!(manifest.data_record_count, 1);
        assert!(!manifest.data_records.is_null());

        // SAFETY: the section holds exactly `data_record_count` records, and
        // the name span points into a `'static` str of that length.
        let name = unsafe {
            let record = &*manifest.data_records;
            core::slice::from_raw_parts(record.name_ptr, record.name_len)
        };
        assert_eq!(name, b"acacia_script_rs::OnlyData");
    }

    #[test]
    fn an_empty_section_is_a_null_pointer_not_a_dangling_one() {
        let (count, ptr) = leak_section(Vec::<DataRecord>::new());
        assert_eq!(count, 0);
        assert!(ptr.is_null());
    }
}

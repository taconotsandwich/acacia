//! The Rust-script plugin ABI.
//!
//! A Rust-script plugin rides the existing `[native_plugins]` vehicle: in dev it
//! is a `cdylib`; in release it is a dependency in the embedded host graph.
//! A script plugin exports exactly one symbol,
//! [`SCRIPTS_MANIFEST_SYMBOL`] (`_acacia_scripts`), whose signature is
//! [`ScriptsManifestFn`]. It returns a pointer to a `'static` [`ScriptManifest`]
//! that the plugin-side derive macro emits as a static.
//!
//! # Boundary rules
//!
//! - Everything that crosses the dylib boundary is `#[repr(C)]`. No trait
//!   objects and no `dyn` ever cross - per-callback dispatch goes through
//!   `extern "C"` function-pointer *thunks* the derive macro generates. Each
//!   thunk catches user panics inside the plugin image; see *Callback panics*.
//! - A [`ScriptCtx`] never crosses the ABI *by value*; it crosses only as an
//!   opaque `*mut ScriptCtx` that a thunk casts back to `&mut ScriptCtx` before
//!   calling the script's trait method. Both the plugin and the host link the
//!   same `acacia-script-rs`, so the pointee layout is identical on both sides -
//!   which makes that layout, and the meaning of every field in it, part of this
//!   contract: changing either bumps [`SCRIPT_ABI_REVISION`].
//! - A callback thunk slot is *null exactly when* the script does not implement
//!   that callback trait. [`ScriptRecord::callback_mask`] must agree with the
//!   null-ness of every slot; the host [`crate::registry`] rejects any manifest
//!   where they disagree.
//! - Every represented script type is `Send + Sync + 'static`, and each record's
//!   layout and lifecycle thunks exactly describe that type. The official derive
//!   and record builder enforce these bounds at compile time.
//!
//! # Callback panics (the ABI-level decision)
//!
//! **A script callback that panics must not abort the process, and must not
//! poison the other scripts dispatched in the same pass.** This mirrors the C#
//! model exactly: an ordinary exception thrown from a managed lifecycle callback
//! is caught, logged, and dispatch *continues* - the throwing script is not
//! disabled and its siblings still run (the managed "Tier 1" policy, in
//! `acacia-scripting-ffi`'s dispatch guards). Nothing about a Rust script's
//! `panic!` is more fatal than a C# `throw`, so the two get the same treatment.
//!
//! That decision forces the callback thunk ABI: [`CallbackThunk`] is a
//! non-unwinding `extern "C"` function returning [`CallbackStatus`]. Catching in
//! the host is too late because a dylib links another Rust runtime; the plugin's
//! thunk catches before the panic leaves its image and reports a fault status.
//! The host turns that status into a logged, skipped callback (see
//! `crate::invoke`). The always-present lifecycle thunks
//! (construct / drop / clone / deserialize) stay `extern "C"`: those run the
//! script's *data* machinery (`Default`/`Clone`/`drop`/field decode), never user
//! callback bodies, and a panic in them is a genuine bug for which abort is the
//! correct, conservative outcome - a half-constructed or half-dropped instance
//! must never be caught and reused.
//!
//! # Contract
//!
//! [`ScriptRecord`] contains the complete
//! storage layout, lifecycle and callback thunks, declared component/resource
//! access, authored-field metadata plus the script's authored-field *defaults*
//! (a field-TLV blob rendered from the type's `Default`), its
//! [`execution_order`](ScriptRecord::execution_order), and its declared-access
//! [`LayoutClaim`]s (the sizes/alignments the plugin compiled its declared
//! resource/event types with, verified host-side at access resolution).
//! [`DataRecord`] is that same contract narrowed to a plugin's *data-asset*
//! types: layout, lifecycle thunks and authored fields, with nothing for
//! dispatch, because a data type is deserialized from a file rather than
//! attached to a node. The host accepts only manifests whose
//! [`ScriptManifest::abi_revision`] is [`SCRIPT_ABI_REVISION`]. A plugin built
//! against any other layout is rejected.

use core::ffi::c_void;
use core::mem::{align_of, size_of};

use crate::ctx::{AssetSeam, CommandSeam, ScriptCtx};

mod data_record;

pub use data_record::DataRecord;

/// Fingerprint of the one supported script ABI layout. Change this value when a
/// boundary type changes; the host rejects every other revision.
pub const SCRIPT_ABI_REVISION: u32 = 0x7C21_4E9B;

/// The one symbol a script plugin exports, NUL-terminated for `dlsym`. Distinct
/// from acacia-dylib's `_acacia_manifest`.
pub const SCRIPTS_MANIFEST_SYMBOL: &[u8] = b"_acacia_scripts\0";

/// [`SCRIPTS_MANIFEST_SYMBOL`] without the trailing NUL, for diagnostics.
pub const SCRIPTS_MANIFEST_SYMBOL_STR: &str = "_acacia_scripts";

/// Signature of the exported [`SCRIPTS_MANIFEST_SYMBOL`] getter. Returns a
/// pointer to a `'static` manifest baked into the plugin. The generated entry
/// point catches inside the plugin and returns null after a fault.
pub type ScriptsManifestFn = unsafe extern "C" fn() -> *const ScriptManifest;

/// A per-callback dispatch thunk: `(instance, ctx)`.
///
/// The derive macro emits, for a script `S` implementing callback `cb`:
/// `unsafe extern "C" fn(inst, ctx) -> CallbackStatus { ... }`.
/// `instance` is a `*mut S` erased to `*mut c_void`; `ctx` is the host's live
/// [`ScriptCtx`] passed opaquely by pointer.
///
/// The thunk catches inside the plugin image and returns [`CallbackStatus::FAULT`]
/// instead of allowing a panic to cross the dylib boundary.
pub type CallbackThunk =
    unsafe extern "C" fn(instance: *mut c_void, ctx: *mut ScriptCtx) -> CallbackStatus;

/// Result of one plugin callback entry point.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallbackStatus(pub u32);

impl CallbackStatus {
    /// The callback returned normally.
    pub const OK: Self = Self(0);

    /// The plugin-side entry guard caught a panic.
    pub const FAULT: Self = Self(1);

    /// Whether the callback returned normally.
    pub fn is_ok(self) -> bool {
        self == Self::OK
    }
}

/// A callback slot: `Some` when the script implements the callback, `None`
/// (a null pointer, via the fn-pointer null niche) when it does not.
pub type OptCallbackThunk = Option<CallbackThunk>;

/// Default-initializes one instance into caller-provided, correctly-aligned,
/// [`ScriptRecord::size`]-byte storage. Emitted as
/// `unsafe extern "C" fn(dst) { dst.cast::<S>().write(S::default()) }`.
pub type ConstructThunk = unsafe extern "C" fn(dst: *mut c_void);

/// Drops one instance in place. Emitted as
/// `unsafe extern "C" fn(inst) { core::ptr::drop_in_place(inst.cast::<S>()) }`.
pub type DropThunk = unsafe extern "C" fn(instance: *mut c_void);

/// Clones one instance: reads the live `src` and writes an independent clone
/// into uninitialized, correctly-aligned, [`ScriptRecord::size`]-byte `dst`.
/// Emitted as
/// `unsafe extern "C" fn(src, dst) { dst.cast::<S>().write((*src.cast::<S>()).clone()) }`.
///
/// A script struct may own heap data (a `String`/`Vec` field), so an archetype
/// blob column cannot be bitwise-copied when a prototype is instantiated. This
/// thunk is registered as the dynamic component's clone glue so the
/// engine's `clone_entity_recursive` deep-copies each script column instead of
/// aliasing the source allocation. `#[script]` therefore requires `Clone`.
pub type CloneThunk = unsafe extern "C" fn(src: *const c_void, dst: *mut c_void);

/// Applies an authored field payload onto an already-constructed instance.
///
/// `payload`/`payload_len` describe the byte span interpreted by the plugin's
/// authored-field decoder. Returns [`DeserializeStatus`] (`OK` = applied).
pub type DeserializeThunk = unsafe extern "C" fn(
    instance: *mut c_void,
    payload: *const u8,
    payload_len: usize,
) -> DeserializeStatus;

/// Result of a [`DeserializeThunk`] call. `0` is success; the non-zero codes
/// classify a failure without changing the ABI (the struct stays `u32`-sized).
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DeserializeStatus(pub u32);

impl DeserializeStatus {
    /// The authored payload was applied successfully (or there was nothing to
    /// apply). The instance is fully initialized and ready to attach.
    pub const OK: Self = Self(0);

    /// The payload was not a decodable authored-field table (not UTF-8, or not a
    /// valid value table). No fields were applied; the instance keeps its
    /// `Default` values and must not be attached.
    pub const INVALID_PAYLOAD: Self = Self(1);

    /// A specific authored field's value did not match its declared field type
    /// (wrong kind, out of range, non-finite, or wrong arity). The instance is
    /// in a partially-applied state and must not be attached.
    pub const FIELD_TYPE_MISMATCH: Self = Self(2);

    /// Whether the status is success.
    pub fn is_ok(self) -> bool {
        self.0 == 0
    }
}

/// One declared-access name: a UTF-8 byte span (pointer + length). Never
/// NUL-terminated - component/resource names are arbitrary UTF-8, so an explicit
/// length is the honest, embedded-NUL-safe encoding.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AccessName {
    /// Pointer to the first byte of the name.
    pub ptr: *const u8,
    /// Number of bytes in the name.
    pub len: usize,
}

// SAFETY: AccessName is a plain (pointer, length) pair into immutable static
// bytes baked into the plugin binary; it is never mutated and its pointee is
// never freed while the manifest is live. Send/Sync let the macro place arrays
// of it in `static`s.
unsafe impl Send for AccessName {}
unsafe impl Sync for AccessName {}

/// A declared-access list: an array of [`AccessName`]. `count == 0` means the
/// script declares no access on this axis (the pointer may be null). *Every*
/// list empty => an *exclusive* script.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AccessList {
    /// Pointer to the first [`AccessName`], or null when `count == 0`.
    pub names: *const AccessName,
    /// Number of names in the list.
    pub count: usize,
}

impl AccessList {
    /// The empty list (no declared access on this axis).
    pub const EMPTY: Self = Self {
        names: core::ptr::null(),
        count: 0,
    };
}

// SAFETY: AccessList points only at immutable static AccessName arrays baked
// into the plugin; see AccessName. Needed so the macro can emit it in statics.
unsafe impl Send for AccessList {}
unsafe impl Sync for AccessList {}

/// The editor-facing *kind* of an authored `#[field]`: the compact tag the
/// derive stamps into each [`FieldMeta`] so the host can recover the field's
/// editor type without reparsing the Rust type. Crosses the ABI as its `u32`
/// discriminant ([`FieldMeta::kind`]); the host validates it with
/// [`FieldKind::from_u32`] before trusting it.
///
/// One variant per supported [`crate::fields::FieldValue`] type. The narrow
/// integers (`i8`/`i16`/`u8`/`u16`) are distinct here so the manifest is exact,
/// even though the editor's field vocabulary widens them to its 32-bit editors.
/// `NodeRef`/`AssetRef` are the two reference kinds: both are
/// authored as an inline id string, so they ride the same field payload path as
/// a `String`, and the host maps them to the editor's node/asset pickers.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldKind {
    /// `bool`.
    Bool = 0,
    /// `i8` (widened to a 32-bit signed editor).
    I8 = 1,
    /// `i16` (widened to a 32-bit signed editor).
    I16 = 2,
    /// `i32`.
    I32 = 3,
    /// `i64`.
    I64 = 4,
    /// `u8` (widened to a 32-bit unsigned editor).
    U8 = 5,
    /// `u16` (widened to a 32-bit unsigned editor).
    U16 = 6,
    /// `u32`.
    U32 = 7,
    /// `u64`.
    U64 = 8,
    /// `f32`.
    F32 = 9,
    /// `f64`.
    F64 = 10,
    /// `char` (authored as a single-character string).
    Char = 11,
    /// `String`.
    String = 12,
    /// `glam::Vec2`.
    Vec2 = 13,
    /// `glam::Vec3`.
    Vec3 = 14,
    /// `glam::Vec4`.
    Vec4 = 15,
    /// `glam::Quat`.
    Quat = 16,
    /// A node reference ([`crate::NodeRef`]): an authored node UUID.
    NodeRef = 17,
    /// An asset reference (`acacia_core::AssetRef<T>`): an authored asset UUID.
    AssetRef = 18,
}

impl FieldKind {
    /// The highest valid discriminant, so [`Self::from_u32`] can range-check.
    const MAX: u32 = Self::AssetRef as u32;

    /// Recover a [`FieldKind`] from the raw `u32` a [`FieldMeta`] carries, or
    /// `None` for an out-of-range value (a corrupt or newer-than-understood
    /// manifest). The host rejects `None` rather than transmuting blindly.
    pub fn from_u32(value: u32) -> Option<Self> {
        if value > Self::MAX {
            return None;
        }
        // SAFETY: `FieldKind` is `#[repr(u32)]` with contiguous discriminants
        // `0..=MAX`; `value` is within that range, so the transmute names a
        // valid variant. The range check above is the only guard the ABI needs.
        Some(unsafe { core::mem::transmute::<u32, Self>(value) })
    }
}

/// [`FieldMeta::flags`] bit: the field holds a `Vec` of [`FieldMeta::kind`]
/// rather than a single value.
///
/// List-ness is a *flag* and not nineteen more [`FieldKind`] variants because
/// the two axes really are independent - element type and arity - and keeping
/// them independent means every consumer that already maps a kind to an editor
/// type keeps working, gaining one orthogonal question to ask instead of a
/// doubled match.
pub const FIELD_FLAG_LIST: u32 = 1 << 0;

/// Every [`FieldMeta::flags`] bit this ABI revision defines. The host rejects a
/// manifest that sets any other bit rather than silently ignoring it.
pub const FIELD_FLAGS_KNOWN: u32 = FIELD_FLAG_LIST;

/// One authored `#[field]`'s metadata: its authored key (a UTF-8 byte span, like
/// [`AccessName`]), its referenced asset catalog type when applicable, its
/// element [`FieldKind`], and its flags. The derive emits a
/// `static [FieldMeta; N]` per declared type in `#[field]` declaration order;
/// [`ScriptRecord::fields`] or [`DataRecord::fields`] points at it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FieldMeta {
    /// Pointer to the first byte of the field's authored key.
    pub name_ptr: *const u8,
    /// Number of bytes in the key.
    pub name_len: usize,
    /// Pointer to the referenced asset type's catalog name, or null when this
    /// field is not a [`FieldKind::AssetRef`].
    pub asset_type_ptr: *const u8,
    /// Number of bytes in the referenced asset type's catalog name, or zero
    /// when this field is not a [`FieldKind::AssetRef`].
    pub asset_type_len: usize,
    /// The field's [`FieldKind`] as its raw `u32` discriminant - the *element*
    /// kind when [`FIELD_FLAG_LIST`] is set. The host validates it with
    /// [`FieldKind::from_u32`].
    pub kind: u32,
    /// Field flags: [`FIELD_FLAG_LIST`], or `0`. Occupies the padding `kind`
    /// left behind, so carrying it costs nothing on a 64-bit target.
    pub flags: u32,
}

// SAFETY: FieldMeta is a (pointer, length) pair into immutable plugin
// bytes plus a plain integer; never mutated. Send/Sync let the derive place a
// `static [FieldMeta; N]` in the plugin.
unsafe impl Send for FieldMeta {}
unsafe impl Sync for FieldMeta {}

// Compile-time ABI drift guard, on the same target-relative terms as
// DataRecord: four pointer-sized words for the two spans, plus the two u32
// words for kind and flags.
const _: () = {
    assert!(size_of::<FieldMeta>() == 4 * PTR + 8);
    assert!(align_of::<FieldMeta>() == PTR);
};

/// [`LayoutClaim::axis`] value: the claim names an entry of the component
/// `read(..)` list.
pub const CLAIM_AXIS_COMPONENT_READ: usize = 0;
/// [`LayoutClaim::axis`] value: the claim names an entry of the component
/// `write(..)` list.
pub const CLAIM_AXIS_COMPONENT_WRITE: usize = 1;
/// [`LayoutClaim::axis`] value: the claim names an entry of the
/// `resource_read(..)` list.
pub const CLAIM_AXIS_RESOURCE_READ: usize = 2;
/// [`LayoutClaim::axis`] value: the claim names an entry of the
/// `resource_write(..)` list.
pub const CLAIM_AXIS_RESOURCE_WRITE: usize = 3;
/// [`LayoutClaim::axis`] value: the claim names an entry of the
/// `event_read(..)` list.
pub const CLAIM_AXIS_EVENT_READ: usize = 4;
/// One past the highest valid [`LayoutClaim::axis`] value; the host rejects a
/// claim whose axis is not below this.
pub const CLAIM_AXIS_COUNT: usize = 5;

/// One declared-access *layout claim*: the size and alignment the plugin's own
/// compilation graph computed for a type it declared access to, keyed by the
/// declared name and the axis it appears on.
///
/// The access seams hand a script an **erased** address it casts to its own
/// `&R` / `&[E]` / `&mut T`, which is sound only while the plugin and the host
/// compiled the *same* type layout. A claim makes the plugin's half of that
/// assumption explicit and checkable: the derive records
/// `size_of`/`align_of` **in the plugin's graph** for each type named on the
/// resource/event axes, and the host verifies each claim against its own layout
/// for that name when it resolves the script's access - turning "plugin built
/// against different engine sources" from silent memory corruption into a hard
/// boot error. A claim's `name` must appear in the record's access list for
/// `axis`; a claim for an undeclared name is a malformed manifest.
///
/// Matching sizes do not *prove* identical layouts (field order could differ at
/// equal size), so the runtime resolve seams keep their own last-line check;
/// this claim is the cross-boundary half that also covers hand-written
/// manifests.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LayoutClaim {
    /// The declared name the claim is about (must appear in the access list
    /// selected by [`axis`](Self::axis)).
    pub name: AccessName,
    /// Which declared-access list the name is on: one of the `CLAIM_AXIS_*`
    /// constants. Pointer-sized so the struct stays a flat multiple of the
    /// pointer width on every target.
    pub axis: usize,
    /// `size_of` the type in the plugin's compilation graph.
    pub size: usize,
    /// `align_of` the type in the plugin's compilation graph.
    pub align: usize,
}

// SAFETY: LayoutClaim is an AccessName (a pointer into immutable static plugin
// bytes) plus plain integers; never mutated. Send/Sync let the derive place a
// `static [LayoutClaim; N]` in the plugin.
unsafe impl Send for LayoutClaim {}
unsafe impl Sync for LayoutClaim {}

/// One script type's complete manifest record. The represented type must be
/// `Send + Sync + 'static`, and its size, alignment, and lifecycle thunks must
/// describe it exactly. The plugin emits these as a `'static` array; the host
/// mirrors each into a [`crate::registry::ScriptTypeEntry`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ScriptRecord {
    /// Pointer to the derived `<crate>::<TypeIdent>` name (UTF-8 bytes).
    pub name_ptr: *const u8,
    /// Byte length of the name.
    pub name_len: usize,
    /// Callback mask bits (an [`acacia_scripting_core::CallbackMask`] value).
    /// Must agree with the null-ness of the eleven thunk slots below.
    pub callback_mask: u16,
    /// The script's execution order: lower runs earlier within a stage, `0` is
    /// the default, negative is allowed. Scripts with equal order run in
    /// ascending script-type-id order. Mirrors the managed per-type
    /// `execution_order`. Its 4-byte alignment leaves two bytes of padding
    /// after `callback_mask`, and the pair still lands inside one 4-byte-aligned
    /// unit, so carrying it costs four bytes on no target.
    pub execution_order: i32,
    /// `size_of` the script type - blob-column stride.
    pub size: usize,
    /// `align_of` the script type - blob-column alignment.
    pub align: usize,
    /// Default-construct thunk. Always non-null.
    pub construct: ConstructThunk,
    /// In-place drop thunk. Always non-null.
    pub drop_in_place: DropThunk,
    /// Deep-clone thunk backing prototype instantiation. Always non-null.
    pub clone: CloneThunk,
    /// Authored-field deserialize thunk. Always non-null.
    pub deserialize: DeserializeThunk,
    /// `Awake` thunk, or null.
    pub awake: OptCallbackThunk,
    /// `OnEnable` thunk, or null.
    pub on_enable: OptCallbackThunk,
    /// `Start` thunk, or null.
    pub start: OptCallbackThunk,
    /// `Update` thunk, or null.
    pub update: OptCallbackThunk,
    /// `FixedUpdate` thunk, or null.
    pub fixed_update: OptCallbackThunk,
    /// `LateUpdate` thunk, or null.
    pub late_update: OptCallbackThunk,
    /// `OnDisable` thunk, or null.
    pub on_disable: OptCallbackThunk,
    /// `OnDestroy` thunk, or null.
    pub on_destroy: OptCallbackThunk,
    /// `OnApplicationQuit` thunk, or null.
    pub on_application_quit: OptCallbackThunk,
    /// `OnApplicationFocusGained` thunk, or null.
    pub on_application_focus_gained: OptCallbackThunk,
    /// `OnApplicationFocusLost` thunk, or null.
    pub on_application_focus_lost: OptCallbackThunk,
    /// Components the script declares it reads.
    pub component_reads: AccessList,
    /// Components the script declares it writes.
    pub component_writes: AccessList,
    /// Resources the script declares it reads.
    pub resource_reads: AccessList,
    /// Resources the script declares it writes.
    pub resource_writes: AccessList,
    /// Event streams the script declares it reads. Read-only by design: a script
    /// observes engine events, it does not publish them, so there is no matching
    /// write list.
    pub event_reads: AccessList,
    /// Pointer to the first [`FieldMeta`] (authored-field metadata, in
    /// declaration order). Valid to read for exactly `field_count` elements; when
    /// `field_count == 0` it may be a dangling (empty-slice) pointer the host must
    /// not dereference.
    pub fields: *const FieldMeta,
    /// Number of authored `#[field]`s described by `fields`.
    pub field_count: usize,
    /// Pointer to the script's authored-field *defaults*: a field-TLV V1 blob
    /// (the same wire format the deserialize thunk consumes) whose keys are the
    /// script's `#[field]` names and whose values render the type's `Default`.
    /// Null when the script publishes no defaults (`field_defaults_len == 0`);
    /// the derive publishes an entry for every `#[field]`. The host decodes and
    /// validates the blob at registration - a key naming no declared field, or
    /// a value that fails the field's own strict reader, is a malformed
    /// manifest - and mirrors each entry into its field metadata for the
    /// editor.
    pub field_defaults: *const u8,
    /// Byte length of `field_defaults` (`0` = no defaults published).
    pub field_defaults_len: usize,
    /// Pointer to the first [`LayoutClaim`], or null when
    /// `layout_claim_count == 0`. The derive emits one claim per distinct
    /// `(axis, name)` on the resource/event axes; hand-written manifests may
    /// also claim component-axis names.
    pub layout_claims: *const LayoutClaim,
    /// Number of layout claims described by `layout_claims`.
    pub layout_claim_count: usize,
}

// SAFETY: ScriptRecord holds only raw pointers into immutable plugin data
// and plain integers / fn pointers; it is never mutated across threads. Send/Sync
// let the macro place a `static [ScriptRecord; N]` in the plugin.
unsafe impl Send for ScriptRecord {}
unsafe impl Sync for ScriptRecord {}

/// The manifest container: a layout revision plus a pointer to the record
/// array. The plugin's [`SCRIPTS_MANIFEST_SYMBOL`] getter returns a pointer to a
/// `'static` instance of this.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ScriptManifest {
    /// Must equal [`SCRIPT_ABI_REVISION`]; the host rejects mismatches.
    pub abi_revision: u32,
    /// Number of records in `records`.
    pub record_count: usize,
    /// Pointer to the first [`ScriptRecord`], or null when `record_count == 0`.
    pub records: *const ScriptRecord,
    /// Number of records in `data_records`.
    pub data_record_count: usize,
    /// Pointer to the first [`DataRecord`], or null when
    /// `data_record_count == 0`.
    pub data_records: *const DataRecord,
}

impl ScriptManifest {
    /// An empty manifest (declares no scripts).
    pub const EMPTY: Self = Self {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: 0,
        records: core::ptr::null(),
        data_record_count: 0,
        data_records: core::ptr::null(),
    };
}

// SAFETY: ScriptManifest holds one raw pointer into an immutable static record
// array plus plain integers; never mutated across threads. Send/Sync let the
// macro emit it as the `static` the getter returns.
unsafe impl Send for ScriptManifest {}
unsafe impl Sync for ScriptManifest {}

/// Pointer width on the target. Every ABI struct size is pinned as a multiple
/// of this so the assertions hold on 64- and 32-bit targets alike.
const PTR: usize = size_of::<usize>();

// Compile-time ABI drift guard. Any accidental field add/remove/reorder that
// changes a struct's size fails the build loudly, here, rather than corrupting
// the boundary at runtime. Sizes are pinned relative to pointer width so the
// guard is correct on every target (incl. 32-bit wasm).
const _: () = {
    assert!(size_of::<AccessName>() == 2 * PTR);
    assert!(size_of::<AccessList>() == 2 * PTR);
    // LayoutClaim is an AccessName (2 pointers) plus three pointer-sized words.
    assert!(size_of::<LayoutClaim>() == 5 * PTR);
    // ScriptRecord occupies 35 pointer-sized slots plus 8 bytes: the
    // `callback_mask: u16` + `execution_order: i32` pair packs into one 8-byte
    // unit on 64-bit and two 4-byte units on 32-bit, so the `+ 8` term is
    // target-independent.
    assert!(size_of::<ScriptRecord>() == 35 * PTR + 8);
    assert!(size_of::<ScriptManifest>() == 5 * PTR);

    assert!(align_of::<AccessName>() == PTR);
    assert!(align_of::<AccessList>() == PTR);
    assert!(align_of::<LayoutClaim>() == PTR);
    assert!(align_of::<ScriptRecord>() == PTR);
    assert!(align_of::<ScriptManifest>() == PTR);

    // The null-niche optimization is load-bearing: a null callback slot is
    // bit-for-bit a null pointer, which is exactly the "callback unimplemented"
    // encoding the boundary relies on.
    assert!(size_of::<OptCallbackThunk>() == PTR);
    assert!(size_of::<CallbackThunk>() == PTR);
    assert!(size_of::<ConstructThunk>() == PTR);
    assert!(size_of::<DropThunk>() == PTR);
    assert!(size_of::<CloneThunk>() == PTR);
    assert!(size_of::<DeserializeThunk>() == PTR);
    assert!(size_of::<CallbackStatus>() == size_of::<u32>());
    assert!(size_of::<DeserializeStatus>() == size_of::<u32>());

    // The command seam a `ScriptCtx` reaches through its `ScriptSeams` is seven
    // function pointers and nothing else: a plugin calling a verb must land in
    // the host's queue, so a silently-reordered or resized seam would be a
    // wrong-slot call. `#[repr(C)]` pins the order; this pins the size.
    assert!(size_of::<CommandSeam>() == 7 * PTR);
    assert!(align_of::<CommandSeam>() == PTR);

    // The asset seam, on the same terms: eleven function pointers, ordered by
    // `#[repr(C)]`, sized here. A plugin loading an asset must land in the
    // host's handle table, and a wrong-slot call there would hand a script a
    // handle that stands for nothing.
    assert!(size_of::<AssetSeam>() == 11 * PTR);
    assert!(align_of::<AssetSeam>() == PTR);
};

#[cfg(test)]
#[path = "tests/abi/mod.rs"]
mod tests;

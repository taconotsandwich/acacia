//! The versioned Rust-script plugin ABI (`v1`).
//!
//! A Rust-script plugin rides the existing `[native_plugins]` vehicle: in dev it
//! is a `cdylib` that hot-reloads, in release a `staticlib` that is force-linked.
//! A script plugin exports exactly **one** versioned symbol,
//! [`SCRIPTS_MANIFEST_SYMBOL`] (`_acacia_scripts_v1`), whose signature is
//! [`ScriptsManifestFn`]. It returns a pointer to a `'static` [`ScriptManifest`]
//! that the plugin-side derive macro (commit 3) emits as a static.
//!
//! # Boundary rules
//!
//! - Everything that crosses the dylib boundary is `#[repr(C)]`. No trait
//!   objects and no `dyn` ever cross - per-callback dispatch goes through
//!   `extern "C-unwind"` function-pointer *thunks* the derive macro generates
//!   (the unwinding ABI is load-bearing; see *Callback panics* below).
//! - A [`ScriptCtx`] never crosses the ABI *by value*; it crosses only as an
//!   opaque `*mut ScriptCtx` that a thunk casts back to `&mut ScriptCtx` before
//!   calling the script's trait method. Both the plugin and the host link the
//!   same `acacia-script-rs`, so the pointee layout is identical on both sides.
//! - A callback thunk slot is *null exactly when* the script does not implement
//!   that callback trait. [`ScriptRecord::callback_mask`] must agree with the
//!   null-ness of every slot; the host [`crate::registry`] rejects any manifest
//!   where they disagree.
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
//! That decision forces the callback thunk ABI: [`CallbackThunk`] is
//! `extern "C-unwind"`, **not** `extern "C"`. A plain `extern "C"` frame that a
//! Rust panic unwinds through is instant, non-catchable process abort; the
//! `-unwind` variant instead lets the panic propagate across the thunk back into
//! the host, where the dispatcher wraps every invocation in
//! [`std::panic::catch_unwind`] and turns a caught panic into a logged,
//! skipped callback (see `crate::invoke`). The always-present lifecycle thunks
//! (construct / drop / clone / deserialize) stay `extern "C"`: those run the
//! script's *data* machinery (`Default`/`Clone`/`drop`/field decode), never user
//! callback bodies, and a panic in them is a genuine bug for which abort is the
//! correct, conservative outcome - a half-constructed or half-dropped instance
//! must never be caught and reused.
//!
//! # Version stays `v1` across the pre-release
//!
//! Every field a later commit needs is present in `v1`, so that commit 11
//! (declared-access scheduling) needs no ABI bump. Commit 4 *did* add one
//! field - the [`CloneThunk`] the prototype-clone path needs (a script struct
//! may own heap data, so a bitwise column copy would be unsound). Because this
//! is a pre-release branch and no plugin ABI has shipped, that addition reuses
//! version `1` rather than minting `2`: there is no old binary to stay
//! compatible with. The forward-declared fields below still need no future
//! bump:
//!
//! - The blob-column size/align a script's storage needs ([`ScriptRecord::size`]
//!   / [`ScriptRecord::align`]) - consumed in commit 4.
//! - The deserialize thunk that applies authored field values onto an instance.
//!   The field-payload *format* arrives in commit 6; the signature here is
//!   deliberately format-agnostic (instance pointer + opaque byte payload +
//!   length, returning a [`DeserializeStatus`]) so commit 6 changes no ABI.
//! - The four declared-access name lists (component reads/writes, resource
//!   reads/writes). An empty list means "no declared access on that axis"; a
//!   script with all four empty is an *exclusive* script. Used from commit 11,
//!   present in the struct now.
//! - The authored-field *metadata* table ([`ScriptRecord::fields`]) and the
//!   default-field payload ([`ScriptRecord::default_fields_ptr`]). The derive
//!   emits, per `#[script]`, one [`FieldMeta`] per `#[field]` (its authored key
//!   and [`FieldKind`]) plus a TOML text blob holding the field values of a
//!   freshly `Default`-constructed instance. The host mirrors both into its
//!   registry ([`crate::registry`]); the editor's native behaviour manifest is
//!   extracted from that mirror (Wave S commit 10). Additive `v1` fields - a
//!   plugin built before they existed cannot exist (pre-release), so no bump.

use core::ffi::c_void;
use core::mem::{align_of, size_of};

use crate::ctx::ScriptCtx;

/// The script-plugin ABI version. Baked into both the exported symbol name
/// ([`SCRIPTS_MANIFEST_SYMBOL`]) and every [`ScriptManifest::abi_version`]; the
/// host refuses to register a manifest whose version does not match.
pub const SCRIPT_ABI_VERSION: u32 = 1;

/// The one symbol a script plugin exports, NUL-terminated for `dlsym`. Distinct
/// from acacia-dylib's `_acacia_manifest`: this is a *new* symbol, versioned in
/// its own name so a future ABI break is a link-time miss, not silent UB.
pub const SCRIPTS_MANIFEST_SYMBOL: &[u8] = b"_acacia_scripts_v1\0";

/// [`SCRIPTS_MANIFEST_SYMBOL`] without the trailing NUL, for diagnostics.
pub const SCRIPTS_MANIFEST_SYMBOL_STR: &str = "_acacia_scripts_v1";

/// Signature of the exported [`SCRIPTS_MANIFEST_SYMBOL`] getter. Returns a
/// pointer to a `'static` manifest baked into the plugin. `C-unwind` matches the
/// existing `_acacia_manifest` convention so the host loader may `catch_unwind`
/// around the call.
pub type ScriptsManifestFn = unsafe extern "C-unwind" fn() -> *const ScriptManifest;

/// A per-callback dispatch thunk: `(instance, ctx)`.
///
/// The derive macro emits, for a script `S` implementing callback `cb`:
/// `unsafe extern "C-unwind" fn(inst, ctx) { (&mut *inst.cast::<S>()).cb(&mut *ctx) }`.
/// `instance` is a `*mut S` erased to `*mut c_void`; `ctx` is the host's live
/// [`ScriptCtx`] passed opaquely by pointer.
///
/// The ABI is `C-unwind` (not `C`) *on purpose*: a `panic!` inside the script's
/// callback must be able to unwind across this thunk so the host can
/// [`catch_unwind`](std::panic::catch_unwind) it and continue - the same
/// log-and-continue policy C# gives a thrown exception. See the module docs
/// (*Callback panics*).
pub type CallbackThunk = unsafe extern "C-unwind" fn(instance: *mut c_void, ctx: *mut ScriptCtx);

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
/// thunk is registered as the dynamic component's clone glue (commit 4) so the
/// engine's `clone_entity_recursive` deep-copies each script column instead of
/// aliasing the source allocation. `#[script]` therefore requires `Clone`.
pub type CloneThunk = unsafe extern "C" fn(src: *const c_void, dst: *mut c_void);

/// Applies an authored field payload onto an already-constructed instance.
///
/// The payload's byte format is defined in commit 6; this signature is
/// intentionally format-agnostic - `payload`/`payload_len` describe an opaque
/// byte span the plugin's own decoder interprets - so commit 6 needs no ABI
/// change. Returns [`DeserializeStatus`] (`OK` = applied).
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
    /// valid TOML table). No fields were applied; the instance keeps its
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
/// script declares no access on this axis (the pointer may be null). All four
/// lists empty => an *exclusive* script.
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
/// `NodeRef`/`AssetRef` are the two reference kinds (Wave S commit 10): both are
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

/// One authored `#[field]`'s metadata: its authored key (a UTF-8 byte span, like
/// [`AccessName`]) and its [`FieldKind`]. The derive emits a `static [FieldMeta;
/// N]` per script in `#[field]` declaration order; [`ScriptRecord::fields`]
/// points at it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FieldMeta {
    /// Pointer to the first byte of the field's authored key.
    pub name_ptr: *const u8,
    /// Number of bytes in the key.
    pub name_len: usize,
    /// The field's [`FieldKind`] as its raw `u32` discriminant. The host
    /// validates it with [`FieldKind::from_u32`].
    pub kind: u32,
}

// SAFETY: FieldMeta is a (pointer, length) pair into immutable static plugin
// bytes plus a plain integer; never mutated. Send/Sync let the derive place a
// `static [FieldMeta; N]` in the plugin.
unsafe impl Send for FieldMeta {}
unsafe impl Sync for FieldMeta {}

/// One script type's manifest record. Every field a later commit needs is here
/// in `v1` (see the module docs). The plugin emits these as a `'static` array;
/// the host mirrors each into a [`crate::registry::ScriptTypeEntry`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ScriptRecord {
    /// Pointer to the derived `<crate>::<TypeIdent>` name (UTF-8 bytes).
    pub name_ptr: *const u8,
    /// Byte length of the name.
    pub name_len: usize,
    /// Callback mask bits (an [`acacia_scripting_core::CallbackMask`] value).
    /// Must agree with the null-ness of the eight thunk slots below.
    pub callback_mask: u8,
    /// `size_of` the script type - blob-column stride (commit 4).
    pub size: usize,
    /// `align_of` the script type - blob-column alignment (commit 4).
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
    /// Components the script declares it reads (commit 11).
    pub component_reads: AccessList,
    /// Components the script declares it writes (commit 11).
    pub component_writes: AccessList,
    /// Resources the script declares it reads (commit 11).
    pub resource_reads: AccessList,
    /// Resources the script declares it writes (commit 11).
    pub resource_writes: AccessList,
    /// Pointer to the first [`FieldMeta`] (authored-field metadata, in
    /// declaration order). Valid to read for exactly `field_count` elements; when
    /// `field_count == 0` it may be a dangling (empty-slice) pointer the host must
    /// not dereference (Wave S commit 10).
    pub fields: *const FieldMeta,
    /// Number of authored `#[field]`s described by `fields`.
    pub field_count: usize,
    /// Pointer to the default-field TOML payload: the authored-field table of a
    /// freshly `Default`-constructed instance, so the editor seeds and displays
    /// each field's *honest* default (the value `T::default()` gives, not a
    /// type-generic zero). Valid for exactly `default_fields_len` bytes; when that
    /// is `0` (a field-less script, or every field at an unencodable value) it may
    /// be a dangling pointer the host must not dereference.
    pub default_fields_ptr: *const u8,
    /// Number of bytes in the default-field TOML payload.
    pub default_fields_len: usize,
}

// SAFETY: ScriptRecord holds only raw pointers into immutable static plugin data
// and plain integers / fn pointers; it is never mutated across threads. Send/Sync
// let the macro place a `static [ScriptRecord; N]` in the plugin.
unsafe impl Send for ScriptRecord {}
unsafe impl Sync for ScriptRecord {}

/// The manifest container: a versioned header plus a pointer to the record
/// array. The plugin's [`SCRIPTS_MANIFEST_SYMBOL`] getter returns a pointer to a
/// `'static` instance of this.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ScriptManifest {
    /// Must equal [`SCRIPT_ABI_VERSION`]; the host rejects mismatches.
    pub abi_version: u32,
    /// Number of records in `records`.
    pub record_count: usize,
    /// Pointer to the first [`ScriptRecord`], or null when `record_count == 0`.
    pub records: *const ScriptRecord,
}

impl ScriptManifest {
    /// A versioned, empty manifest (declares no scripts).
    pub const EMPTY: Self = Self {
        abi_version: SCRIPT_ABI_VERSION,
        record_count: 0,
        records: core::ptr::null(),
    };
}

// SAFETY: ScriptManifest holds one raw pointer into an immutable static record
// array plus plain integers; never mutated across threads. Send/Sync let the
// macro emit it as the `static` the getter returns.
unsafe impl Send for ScriptManifest {}
unsafe impl Sync for ScriptManifest {}

/// Pointer width on the target. All ABI struct sizes below are pinned as
/// multiples of this so the assertions hold on 64- and 32-bit targets alike.
const PTR: usize = size_of::<usize>();

// Compile-time ABI drift guard. Any accidental field add/remove/reorder that
// changes a struct's size fails the build loudly, here, rather than corrupting
// the boundary at runtime. Sizes are pinned relative to pointer width so the
// guard is correct on every target (incl. 32-bit wasm).
const _: () = {
    assert!(size_of::<AccessName>() == 2 * PTR);
    assert!(size_of::<AccessList>() == 2 * PTR);
    // FieldMeta is (ptr, len, u32) = 2 pointers plus a `u32` that pads out to a
    // third pointer slot on every target (align == PTR), so 3 * PTR both on
    // 64-bit hosts and 32-bit wasm.
    assert!(size_of::<FieldMeta>() == 3 * PTR);
    // ScriptRecord grew by four pointer-sized fields (fields ptr + count,
    // default-fields ptr + len) over the 25-pointer commit-4 layout.
    assert!(size_of::<ScriptRecord>() == 29 * PTR);
    assert!(size_of::<ScriptManifest>() == 3 * PTR);

    assert!(align_of::<AccessName>() == PTR);
    assert!(align_of::<AccessList>() == PTR);
    assert!(align_of::<FieldMeta>() == PTR);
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
    assert!(size_of::<DeserializeStatus>() == size_of::<u32>());
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_version_is_one() {
        assert_eq!(SCRIPT_ABI_VERSION, 1);
    }

    #[test]
    fn symbol_name_encodes_the_abi_version() {
        assert_eq!(SCRIPTS_MANIFEST_SYMBOL_STR, "_acacia_scripts_v1");
        assert_eq!(SCRIPTS_MANIFEST_SYMBOL, b"_acacia_scripts_v1\0");
        // The version in the symbol name and the const must never drift apart.
        assert!(SCRIPTS_MANIFEST_SYMBOL_STR.ends_with(&format!("_v{SCRIPT_ABI_VERSION}")));
    }

    #[test]
    fn record_size_and_align_pinned() {
        // Concrete pins for the 64-bit host, complementing the target-relative
        // const assertions above. 232 = 200 (v1 through commit 4: the clone
        // thunk) + 32 for Wave S commit 10's four field-metadata pointers
        // (fields ptr + count, default-fields ptr + len).
        assert_eq!(size_of::<ScriptRecord>(), 232);
        assert_eq!(align_of::<ScriptRecord>(), 8);
    }

    #[test]
    fn field_meta_size_and_align_pinned() {
        // (ptr, len, u32) padded to three pointer slots on the 64-bit host.
        assert_eq!(size_of::<FieldMeta>(), 24);
        assert_eq!(align_of::<FieldMeta>(), 8);
    }

    #[test]
    fn field_kind_round_trips_through_u32() {
        // Every discriminant `0..=MAX` recovers its variant, and the first
        // out-of-range value is rejected rather than transmuted.
        for raw in 0..=FieldKind::MAX {
            let kind = FieldKind::from_u32(raw).expect("in-range kind");
            assert_eq!(kind as u32, raw);
        }
        assert_eq!(FieldKind::from_u32(FieldKind::MAX + 1), None);
        assert_eq!(FieldKind::Bool as u32, 0);
        assert_eq!(FieldKind::AssetRef as u32, FieldKind::MAX);
    }

    #[test]
    fn manifest_size_and_align_pinned() {
        assert_eq!(size_of::<ScriptManifest>(), 24);
        assert_eq!(align_of::<ScriptManifest>(), 8);
    }

    #[test]
    fn access_list_and_name_size_pinned() {
        assert_eq!(size_of::<AccessList>(), 16);
        assert_eq!(size_of::<AccessName>(), 16);
    }

    #[test]
    fn null_callback_slot_is_a_null_pointer() {
        let none: OptCallbackThunk = None;
        // SAFETY: OptCallbackThunk and usize are both pointer-sized (pinned by
        // the const assertions); this reads the slot's raw representation.
        let raw: usize = unsafe { core::mem::transmute::<OptCallbackThunk, usize>(none) };
        assert_eq!(raw, 0, "a None callback slot must be a null pointer");
    }

    #[test]
    fn some_callback_slot_is_the_fn_address() {
        // The thunk ABI is `C-unwind` (so a script panic can be caught host-side,
        // not abort the process); the `-unwind` variant is the same pointer size
        // as plain `C`, so the null-niche layout the boundary relies on is
        // unchanged - this test and the `size_of` pins above still hold.
        unsafe extern "C-unwind" fn noop(_: *mut c_void, _: *mut ScriptCtx) {}
        let f: CallbackThunk = noop;
        let some: OptCallbackThunk = Some(f);
        // SAFETY: pointer-sized transmute, as above.
        let raw: usize = unsafe { core::mem::transmute::<OptCallbackThunk, usize>(some) };
        assert_ne!(raw, 0);
        assert_eq!(raw, f as usize);
    }

    #[test]
    fn clone_thunk_is_a_pointer_sized_fn() {
        // The clone thunk is an always-present slot (like construct/drop), not an
        // Option, so it is bit-for-bit the function address. Pinning its size
        // guards the `25 * PTR` record layout that adds it.
        unsafe extern "C" fn noop_clone(_: *const c_void, _: *mut c_void) {}
        let f: CloneThunk = noop_clone;
        assert_eq!(size_of::<CloneThunk>(), size_of::<usize>());
        // A fn pointer casts directly to its non-null code address.
        assert_ne!(f as usize, 0);
    }

    #[test]
    fn deserialize_status_ok_is_zero() {
        assert_eq!(DeserializeStatus::OK, DeserializeStatus(0));
        assert!(DeserializeStatus::OK.is_ok());
        assert!(!DeserializeStatus(1).is_ok());
    }

    #[test]
    fn empty_manifest_const_is_versioned_and_empty() {
        assert_eq!(ScriptManifest::EMPTY.abi_version, SCRIPT_ABI_VERSION);
        assert_eq!(ScriptManifest::EMPTY.record_count, 0);
        assert!(ScriptManifest::EMPTY.records.is_null());
    }

    #[test]
    fn empty_access_list_const_is_empty() {
        assert_eq!(AccessList::EMPTY.count, 0);
        assert!(AccessList::EMPTY.names.is_null());
    }
}

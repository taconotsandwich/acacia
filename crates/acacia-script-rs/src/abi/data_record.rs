//! The data-asset record: what one plugin-declared data type looks like where
//! it crosses the plugin boundary, beside the
//! [`ScriptRecord`](super::ScriptRecord)s of the same
//! [`ScriptManifest`](super::ScriptManifest).

use core::mem::{align_of, size_of};

use super::{ConstructThunk, DeserializeThunk, DropThunk, FieldMeta, PTR};

/// One data-asset type's complete manifest record: everything the host needs to
/// materialize an instance of a plugin-declared data type from its authored
/// payload. The represented type must be `Send + Sync + 'static`, and its size,
/// alignment and thunks must describe it exactly; the plugin emits these as a
/// `'static` array beside its [`ScriptRecord`](super::ScriptRecord)s.
///
/// This is the data-relevant *subset* of
/// [`ScriptRecord`](super::ScriptRecord), and deliberately no more. A data type
/// is never attached to a node and never dispatched, so it carries no callback
/// slots and no mask to keep honest with them; it never runs inside a stage, so
/// it has no execution order, no declared component/resource/event access and
/// no [`LayoutClaim`](super::LayoutClaim)s to verify; and it is never a blob
/// column that prototype instantiation deep-copies, so it needs no clone thunk.
/// What is left is the whole path from a file to a value: default-construct,
/// overlay the authored payload, drop.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DataRecord {
    /// Pointer to the derived `<crate>::<TypeIdent>` name (UTF-8 bytes).
    pub name_ptr: *const u8,
    /// Byte length of the name.
    pub name_len: usize,
    /// `size_of` the data type - the storage one instance occupies.
    pub size: usize,
    /// `align_of` the data type - the alignment that storage must have.
    pub align: usize,
    /// Default-construct thunk. Always non-null.
    pub construct: ConstructThunk,
    /// In-place drop thunk. Always non-null.
    pub drop_in_place: DropThunk,
    /// Authored-field deserialize thunk: applies one authored payload onto a
    /// constructed instance. Always non-null.
    pub deserialize: DeserializeThunk,
    /// Pointer to the first [`FieldMeta`] (authored-field metadata, in
    /// declaration order). Valid to read for exactly `field_count` elements; when
    /// `field_count == 0` it may be a dangling (empty-slice) pointer the host must
    /// not dereference.
    pub fields: *const FieldMeta,
    /// Number of authored `#[field]`s described by `fields`.
    pub field_count: usize,
    /// Pointer to the type's authored-field *defaults*: a field-TLV V1 blob (the
    /// same wire format the deserialize thunk consumes) whose keys are the
    /// type's `#[field]` names and whose values render its `Default`. Null
    /// exactly when `field_defaults_len == 0`. The host decodes and validates the
    /// blob at registration and mirrors each entry into its field metadata, so
    /// the editor can show an unauthored field's real default.
    pub field_defaults: *const u8,
    /// Byte length of `field_defaults` (`0` = no defaults published).
    pub field_defaults_len: usize,
}

// SAFETY: DataRecord holds only raw pointers into immutable plugin data and
// plain integers / fn pointers; it is never mutated across threads. Send/Sync
// let the macro place a `static [DataRecord; N]` in the plugin.
unsafe impl Send for DataRecord {}
unsafe impl Sync for DataRecord {}

// Compile-time ABI drift guard, on the same terms as the block in the parent
// module: an accidental field add/remove/reorder that changes this record's
// size fails the build loudly, here, rather than corrupting the boundary at
// runtime. The size is pinned relative to pointer width so the guard is correct
// on every target (incl. 32-bit wasm).
const _: () = {
    // DataRecord is eleven pointer-sized words and nothing else: two for the
    // name span, two for the size/align pair, three fn pointers, two for the
    // field-metadata span, two for the defaults span. No sub-word member, so
    // unlike ScriptRecord there is no packed remainder term.
    assert!(size_of::<DataRecord>() == 11 * PTR);
    assert!(align_of::<DataRecord>() == PTR);
};

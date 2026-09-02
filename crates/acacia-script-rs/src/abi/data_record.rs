//! The data-asset record: what one plugin-declared data type looks like where
//! it crosses the plugin boundary, beside the
//! [`ScriptRecord`](super::ScriptRecord)s of the same
//! [`ScriptManifest`](super::ScriptManifest).

use super::{ConstructThunk, DeserializeThunk, DropThunk, FieldMeta};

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
#[derive(Clone, Copy, Debug)]
pub struct DataRecord {
    /// The derived `<crate>::<TypeIdent>` name.
    pub name: &'static str,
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
    /// The type's authored-field metadata, in `#[field]` declaration order
    /// (empty when the type declares none).
    pub fields: &'static [FieldMeta],
    /// The type's authored-field *defaults*: a field-TLV V1 blob (the same wire
    /// format the deserialize thunk consumes) whose keys are the type's
    /// `#[field]` names and whose values render its `Default`. Empty when no
    /// defaults are published. The host decodes and validates the blob at
    /// registration and mirrors each entry into its field metadata, so the
    /// editor can show an unauthored field's real default.
    pub field_defaults: &'static [u8],
}

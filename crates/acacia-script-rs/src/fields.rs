//! `#[field]` deserialization: authored binary values -> typed Rust field values.
//!
//! Two traits bridge the ABI's opaque byte payload to concrete script fields:
//!
//! - [`FieldValue`] is implemented once per *supported field type* (the scalar
//!   numbers, `bool`, `char`, `String`, and the glam vectors). Each impl reads
//!   one value from an [`AuthoredScriptFields`] table by key, delegating to that
//!   type's strict reader in `acacia-scripting-core`. A `#[field]` whose type is
//!   not one of these fails to compile, with a message from the
//!   `#[diagnostic::on_unimplemented]` below - the "probe" that keeps unsupported
//!   `#[field]` types an honest compile error rather than a runtime surprise.
//! - [`DeserializeFields`] is implemented *per script type* by the `#[script]`
//!   derive: its body reads each declared `#[field]` through [`FieldValue`] and
//!   assigns it onto `self`, leaving non-`#[field]` members at their `Default`.
//!
//! [`field_deserialize_thunk`] is the always-present `extern "C"` thunk the
//! derive registers into a script's [`ScriptRecord`](crate::abi::ScriptRecord):
//! it parses the payload, runs the type's [`DeserializeFields`] impl, and maps
//! the outcome onto a [`DeserializeStatus`].

use core::ffi::c_void;

use acacia_core::{AssetRef, Resource};
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

// Re-exported (not merely imported) so the derive can name these through
// `__private` without a direct scripting-core path in generated code.
pub use acacia_scripting_core::authored_fields::{AuthoredFieldError, AuthoredScriptFields};

use crate::abi::{DeserializeStatus, FieldKind};
use crate::reference::NodeRef;

/// A Rust type that can be read from an authored script-field table and declares
/// its [`FieldKind`].
///
/// Implemented for exactly the supported `#[field]` types. The
/// `on_unimplemented` note is what a script author sees if they mark a field of
/// an unsupported type with `#[field]`. [`KIND`](FieldValue::KIND) lets the
/// derive stamp the field's type into the manifest. An absent authored value
/// deliberately remains absent: construction applies the script type's real
/// `Default` before this reader overlays explicitly authored values.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a supported `#[field]` type",
    label = "unsupported `#[field]` type",
    note = "supported `#[field]` types are the scalar numbers (i8, i16, i32, i64, u8, u16, u32, u64, f32, f64), bool, char, String, the glam vectors Vec2, Vec3, Vec4 and Quat, and the references NodeRef and AssetRef<T>",
    note = "collection fields are not yet supported as `#[field]`"
)]
pub trait FieldValue: Sized {
    /// This type's editor field kind, stamped into the manifest by the derive.
    const KIND: FieldKind;

    /// Read this type's value for `key`, or `None` if the field was not authored
    /// (in which case the member keeps its `Default`). A present-but-invalid
    /// value is a hard [`AuthoredFieldError`].
    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError>;
}

/// Implement [`FieldValue`] for a scalar/vector type: a strict reader and its
/// [`FieldKind`].
macro_rules! field_value {
    ($ty:ty, $reader:ident, $kind:ident) => {
        impl FieldValue for $ty {
            const KIND: FieldKind = FieldKind::$kind;

            fn read_authored(
                fields: &AuthoredScriptFields,
                key: &str,
            ) -> Result<Option<Self>, AuthoredFieldError> {
                fields.$reader(key)
            }
        }
    };
}

field_value!(bool, read_bool, Bool);
field_value!(i8, read_i8, I8);
field_value!(i16, read_i16, I16);
field_value!(i32, read_i32, I32);
field_value!(i64, read_i64, I64);
field_value!(u8, read_u8, U8);
field_value!(u16, read_u16, U16);
field_value!(u32, read_u32, U32);
field_value!(u64, read_u64, U64);
field_value!(f32, read_f32, F32);
field_value!(f64, read_f64, F64);
field_value!(char, read_char, Char);
field_value!(String, read_string, String);
field_value!(Vec2, read_vec2, Vec2);
field_value!(Vec3, read_vec3, Vec3);
field_value!(Vec4, read_vec4, Vec4);
field_value!(Quat, read_quat, Quat);

/// A node reference: authored as the target node's UUID string, resolved to a
/// live entity at play time via
/// [`ScriptCtx::resolve_node`](crate::ScriptCtx::resolve_node).
impl FieldValue for NodeRef {
    const KIND: FieldKind = FieldKind::NodeRef;

    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError> {
        Ok(read_ref_uuid(fields, key, "NodeRef")?.map(NodeRef::from_uuid))
    }
}

/// An asset reference: the handle *is* the asset id, so the deserialized value is
/// already the usable handle - there is no separate runtime resolution step.
/// Authored as the asset's UUID string, exactly like [`NodeRef`].
impl<T: Resource> FieldValue for AssetRef<T> {
    const KIND: FieldKind = FieldKind::AssetRef;

    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError> {
        Ok(read_ref_uuid(fields, key, "AssetRef")?.map(AssetRef::from_uuid))
    }
}

/// Read a reference field's authored UUID: absent -> `None` (keep the default),
/// an empty string -> the nil UUID (an explicit "unset"), a valid UUID string ->
/// that id, anything else -> a hard [`AuthoredFieldError::TypeMismatch`].
fn read_ref_uuid(
    fields: &AuthoredScriptFields,
    key: &str,
    expected: &'static str,
) -> Result<Option<Uuid>, AuthoredFieldError> {
    match fields.read_string(key)? {
        None => Ok(None),
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(Some(Uuid::nil()));
            }
            Uuid::parse_str(trimmed)
                .map(Some)
                .map_err(|error| AuthoredFieldError::TypeMismatch {
                    field: key.to_owned(),
                    expected,
                    detail: format!("expected a UUID, found {trimmed:?}: {error}"),
                })
        }
    }
}

/// A script type that can apply an authored field table onto itself.
///
/// The `#[script]` derive emits one impl per script type; a script with no
/// `#[field]` members gets an impl whose body reads nothing and returns `Ok`.
/// The method name is deliberately prefixed to avoid colliding with any inherent
/// method a script author might write.
pub trait DeserializeFields {
    /// Read every declared `#[field]` from `fields` and assign it onto `self`.
    /// Members without a `#[field]` marker are left untouched (i.e. `Default`).
    fn acacia_deserialize_fields(
        &mut self,
        fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError>;
}

/// Map a deserialization error onto its ABI status code.
fn status_for(error: &AuthoredFieldError) -> DeserializeStatus {
    match error {
        AuthoredFieldError::InvalidPayload(_) => DeserializeStatus::INVALID_PAYLOAD,
        AuthoredFieldError::TypeMismatch { .. } => DeserializeStatus::FIELD_TYPE_MISMATCH,
    }
}

/// The always-present authored-field deserialize thunk, monomorphized per script
/// type. Registered into the script's [`ScriptRecord`](crate::abi::ScriptRecord)
/// by the derive; the attach router calls it on a freshly-constructed instance
/// before the instance enters its blob column.
///
/// # Safety
///
/// `instance` must point to a live, initialized `T` (the router default-
/// constructs it first). When `payload_len > 0`, `payload` must point to
/// `payload_len` readable bytes. The payload must contain an explicit field-TLV
/// V1 header, including when the authored table has no entries.
pub unsafe extern "C" fn field_deserialize_thunk<T: DeserializeFields>(
    instance: *mut c_void,
    payload: *const u8,
    payload_len: usize,
) -> DeserializeStatus {
    let bytes: &[u8] = if payload_len == 0 || payload.is_null() {
        &[]
    } else {
        // SAFETY: the caller guarantees `payload` is valid for `payload_len`
        // bytes (the ABI contract); the borrow does not outlive this call.
        unsafe { core::slice::from_raw_parts(payload, payload_len) }
    };

    let fields = match AuthoredScriptFields::parse(bytes) {
        Ok(fields) => fields,
        Err(error) => return status_for(&error),
    };

    // SAFETY: `instance` is a live, initialized `T` per the ABI contract, and
    // the router holds it uniquely for the duration of this call.
    let instance = unsafe { &mut *instance.cast::<T>() };
    match instance.acacia_deserialize_fields(&fields) {
        Ok(()) => DeserializeStatus::OK,
        Err(error) => status_for(&error),
    }
}

#[cfg(test)]
mod tests;

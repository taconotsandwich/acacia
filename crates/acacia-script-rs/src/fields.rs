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
use acacia_scripting_core::field_tlv::AuthoredValue;
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

// Re-exported (not merely imported) so the derive can name these through
// `__private` without a direct scripting-core path in generated code.
pub use acacia_scripting_core::authored_fields::{AuthoredFieldError, AuthoredScriptFields};

use crate::abi::{DeserializeStatus, FieldKind};
use crate::reference::NodeRef;

/// A Rust type that can be read from an authored script-field table, and that
/// declares its editor [`FieldKind`] plus a binary authored-value form.
///
/// Implemented for exactly the `#[field]` types v1 supports. The
/// `on_unimplemented` note is what a script author sees if they mark a field of
/// an unsupported type with `#[field]`. The [`KIND`](FieldValue::KIND) and
/// [`to_authored_value`](FieldValue::to_authored_value) members let the derive
/// stamp each field's kind into the manifest and serialize a `Default` instance
/// into the record's default-field payload - so the editor
/// shows each field's honest default and the same value round-trips back through
/// [`read_authored`](FieldValue::read_authored) at play time.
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

    /// This value's binary authored form - the inverse of
    /// [`read_authored`](FieldValue::read_authored):
    /// `read_authored(to_authored_value(v)) == Some(v)` for every supported type.
    /// Used to serialize a `Default`-constructed instance into the record's
    /// default-field payload.
    fn to_authored_value(&self) -> AuthoredValue;
}

/// Implement [`FieldValue`] for a scalar/vector type: a strict reader, its
/// [`FieldKind`], and a TOML writer (`$self => $expr`, with `$self: &Self`).
macro_rules! field_value {
    ($ty:ty, $reader:ident, $kind:ident, $self:ident => $to_authored:expr) => {
        impl FieldValue for $ty {
            const KIND: FieldKind = FieldKind::$kind;

            fn read_authored(
                fields: &AuthoredScriptFields,
                key: &str,
            ) -> Result<Option<Self>, AuthoredFieldError> {
                fields.$reader(key)
            }

            fn to_authored_value(&self) -> AuthoredValue {
                let $self = self;
                $to_authored
            }
        }
    };
}

field_value!(bool, read_bool, Bool, v => AuthoredValue::Bool(*v));
field_value!(i8, read_i8, I8, v => AuthoredValue::Integer(*v as i64));
field_value!(i16, read_i16, I16, v => AuthoredValue::Integer(*v as i64));
field_value!(i32, read_i32, I32, v => AuthoredValue::Integer(*v as i64));
field_value!(i64, read_i64, I64, v => AuthoredValue::Integer(*v));
field_value!(u8, read_u8, U8, v => AuthoredValue::Integer(*v as i64));
field_value!(u16, read_u16, U16, v => AuthoredValue::Integer(*v as i64));
field_value!(u32, read_u32, U32, v => AuthoredValue::Integer(*v as i64));
field_value!(u64, read_u64, U64, v => u64_to_authored(*v));
field_value!(f32, read_f32, F32, v => AuthoredValue::Float(*v as f64));
field_value!(f64, read_f64, F64, v => AuthoredValue::Float(*v));
field_value!(char, read_char, Char, v => AuthoredValue::Str(v.to_string()));
field_value!(String, read_string, String, v => AuthoredValue::Str(v.clone()));
field_value!(Vec2, read_vec2, Vec2, v => floats_to_authored(&[v.x, v.y]));
field_value!(Vec3, read_vec3, Vec3, v => floats_to_authored(&[v.x, v.y, v.z]));
field_value!(Vec4, read_vec4, Vec4, v => floats_to_authored(&[v.x, v.y, v.z, v.w]));
field_value!(Quat, read_quat, Quat, v => floats_to_authored(&[v.x, v.y, v.z, v.w]));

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

    fn to_authored_value(&self) -> AuthoredValue {
        ref_uuid_to_authored(self.uuid())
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

    fn to_authored_value(&self) -> AuthoredValue {
        ref_uuid_to_authored(self.uuid())
    }
}

/// A `u64` too large for the payload's `i64` integer is written as a decimal string,
/// which `read_u64` accepts back - so the round-trip survives the full range.
fn u64_to_authored(value: u64) -> AuthoredValue {
    match i64::try_from(value) {
        Ok(signed) => AuthoredValue::Integer(signed),
        Err(_) => AuthoredValue::Str(value.to_string()),
    }
}

/// A glam vector's components as a binary float array - the form `read_vec*`/
/// `read_quat` parse back.
fn floats_to_authored(components: &[f32]) -> AuthoredValue {
    AuthoredValue::Array(
        components
            .iter()
            .map(|component| AuthoredValue::Float(*component as f64))
            .collect(),
    )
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

/// The inverse: a reference's UUID as its authored string form (nil -> `""`).
fn ref_uuid_to_authored(id: Uuid) -> AuthoredValue {
    if id.is_nil() {
        AuthoredValue::Str(String::new())
    } else {
        AuthoredValue::Str(id.to_string())
    }
}

/// Accumulates a script's authored-field defaults and leaks their binary payload.
///
/// The `#[script]` derive drives this from a freshly `Default`-constructed
/// instance: one [`field`](DefaultFieldsBuilder::field) call per `#[field]`, then
/// [`finish`](DefaultFieldsBuilder::finish). The bytes must outlive every host
/// read of the manifest (the whole process), so they are leaked deliberately,
/// exactly like the manifest's names and access lists.
pub struct DefaultFieldsBuilder {
    fields: Vec<(String, AuthoredValue)>,
}

impl DefaultFieldsBuilder {
    /// Start with an empty default table.
    pub fn new() -> Self {
        Self { fields: Vec::new() }
    }

    /// Record `value` (a `Default` instance's field) under its authored `key`.
    pub fn field<V: FieldValue>(&mut self, key: &str, value: &V) {
        self.fields
            .push((key.to_owned(), value.to_authored_value()));
    }

    /// Serialize the accumulated defaults to leaked binary bytes, or the
    /// empty slice when no field was recorded (a field-less script).
    pub fn finish(mut self) -> &'static [u8] {
        if self.fields.is_empty() {
            return &[];
        }
        self.fields.sort_by(|left, right| left.0.cmp(&right.0));
        Vec::leak(acacia_scripting_core::field_tlv::encode_fields(
            &self.fields,
        ))
    }
}

impl Default for DefaultFieldsBuilder {
    fn default() -> Self {
        Self::new()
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

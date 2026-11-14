//! `#[field]` deserialization: authored binary values -> typed Rust field values.
//!
//! Three traits bridge the ABI's opaque byte payload to concrete script fields:
//!
//! - [`FieldValue`] is implemented once per *supported field type* (the scalar
//!   numbers, `bool`, `char`, `String`, the glam vectors, the two reference
//!   kinds, `#[serializable]` structs and unit enums, and a `Vec`, set or map
//!   of those). Each impl reads one value from an
//!   [`AuthoredScriptFields`] table by key, delegating to that type's strict
//!   reader in `acacia-scripting-core`. A `#[field]` whose type is not one of
//!   these fails to compile, with a message from the
//!   `#[diagnostic::on_unimplemented]` below - the "probe" that keeps unsupported
//!   `#[field]` types an honest compile error rather than a runtime surprise.
//! - [`FieldElement`] marks the subset of those types allowed *inside* a
//!   collection. It is the whole of the collection rule: `Vec<T>`, a set of `T`
//!   and a map of `K` to `V` are [`FieldValue`]s exactly when their elements are
//!   [`FieldElement`]s, and no collection is ever a [`FieldElement`], so
//!   `Vec<Vec<f32>>` fails the same clean trait resolution a bare unsupported
//!   scalar fails.
//! - [`DeserializeFields`] is implemented *per script type* by the `#[script]`
//!   derive: its body reads each declared `#[field]` through [`FieldValue`] and
//!   assigns it onto `self`, leaving non-`#[field]` members at their `Default`.
//!
//! [`field_deserialize_thunk`] is the always-present `extern "C"` thunk the
//! derive registers into a script's [`ScriptRecord`](crate::registry::records::ScriptRecord):
//! it parses the payload, runs the type's [`DeserializeFields`] impl, and maps
//! the outcome onto a [`DeserializeStatus`].
//!
//! # Where a list's memory comes from
//!
//! Decoding runs *inside* the plugin, in [`field_deserialize_thunk`], which the
//! plugin's own copy of this code monomorphizes for its script type. Every
//! allocation a decoded field owns - a `String`'s buffer, a `Vec`'s buffer, and
//! the `String`s inside a `Vec<String>` - is therefore allocated by the plugin's
//! allocator and later freed by the plugin's `drop_in_place` thunk. The host
//! hands the thunk nothing but a borrowed byte span and never constructs a
//! collection on the plugin's behalf, so adding `Vec` fields does not add a
//! cross-allocator free.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::any::Any;

use acacia_binary::Value;
use acacia_core::{Asset, AssetRef};
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

// Re-exported (not merely imported) so the derive can name these through
// `__private` without a direct scripting-core path in generated code.
pub use acacia_scripting_core::authored_fields::{AuthoredFieldError, AuthoredScriptFields};

use crate::reference::NodeRef;
use crate::registry::records::{DeserializeStatus, FieldContainer, FieldKind, FieldMeta};

mod collections;
mod nested;

pub use nested::{
    FieldTable, enum_to_authored, read_enum_field, read_enum_list, read_table, read_table_into,
    read_table_list, table_to_authored,
};

/// A Rust type that can be read from an authored script-field table and declares
/// its [`FieldKind`].
///
/// Implemented for exactly the supported `#[field]` types. The
/// `on_unimplemented` note is what a script author sees if they mark a field of
/// an unsupported type with `#[field]`. [`KIND`](FieldValue::KIND) and
/// [`CONTAINER`](FieldValue::CONTAINER) and [`ASSET_TYPE`](FieldValue::ASSET_TYPE)
/// let the derive stamp the field's type into the manifest. An absent authored
/// value deliberately remains absent:
/// construction applies the script type's real `Default` before this reader
/// overlays explicitly authored values.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a supported `#[field]` type",
    label = "unsupported `#[field]` type",
    note = "supported `#[field]` types are the scalar numbers (i8, i16, i32, i64, u8, u16, u32, u64, f32, f64), bool, char, String, the glam vectors Vec2, Vec3, Vec4 and Quat, and the references NodeRef and AssetRef<T>",
    note = "a `#[serializable]` struct whose members are all supported `#[field]` types, and a `#[serializable]` unit enum, are supported too",
    note = "a `Vec<T>`, `BTreeSet<T>`, `HashSet<T>`, `BTreeMap<K, V>` or `HashMap<K, V>` of those is also supported; no other collection is"
)]
pub trait FieldValue: Sized {
    /// This type's editor field kind, stamped into the manifest by the derive.
    /// For a `Vec<T>` or a set this is `T`'s kind, with [`Self::CONTAINER`]
    /// carrying the arity; a map is a [`FieldKind::Table`] of `Key` and
    /// `Value`.
    const KIND: FieldKind;

    /// The catalog type an asset-reference field targets. Non-reference fields
    /// carry no asset type; a `Vec<T>` forwards its element's value.
    const ASSET_TYPE: Option<&'static str> = None;

    /// Whether this field holds one value of [`Self::KIND`] or a collection.
    /// The derive stamps it into the record's
    /// [`FieldMeta::container`](crate::registry::records::FieldMeta::container).
    const CONTAINER: FieldContainer = FieldContainer::Single;

    /// The members of a `#[serializable]` struct field, in declaration order;
    /// empty for every other kind. A `Vec<T>` or a set forwards its element's
    /// members; a map lists its `Key` and `Value`.
    const CHILDREN: &'static [FieldMeta] = &[];

    /// The member names of a `#[serializable]` unit enum field, in declaration
    /// order; empty for every other kind. A `Vec<T>` or a set forwards its
    /// element's.
    const VARIANTS: &'static [&'static str] = &[];

    /// Read this type's value for `key`, or `None` if the field was not authored
    /// (in which case the member keeps its `Default`). A present-but-invalid
    /// value is a hard [`AuthoredFieldError`].
    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError>;

    /// Overlay the value authored for `key` onto `self`, reading from the first
    /// of `former_keys` that was authored when `key` was not. A field left
    /// unauthored keeps its value. A struct field overlays member by member,
    /// so one authored member leaves the others alone.
    fn read_authored_into(
        &mut self,
        fields: &AuthoredScriptFields,
        key: &str,
        former_keys: &[&str],
    ) -> Result<(), AuthoredFieldError> {
        if let Some(value) = Self::read_authored(fields, fields.stored_key(key, former_keys))? {
            *self = value;
        }
        Ok(())
    }

    /// Render this value as its authored form - the exact inverse of
    /// [`read_authored`](Self::read_authored): encoding the result and reading
    /// it back yields the original value. The derive uses this to publish a
    /// script's `#[field]` defaults (rendered from its `Default`) into the
    /// manifest. A value the strict reader would reject - a non-finite float, a
    /// NaN vector component - encodes as-is here and is rejected by the host's
    /// registration-time validation instead, so an unauthorable default is a
    /// loud manifest error rather than a silent drop.
    fn to_authored(&self) -> Value;
}

/// A [`FieldValue`] that may also appear as the element of a `Vec`, a set or a
/// map field.
///
/// Implemented for every supported scalar, reference, struct and enum kind, and
/// deliberately for nothing else - in particular not for a collection, which is
/// what makes `Vec<Vec<T>>` a compile error rather than a wire format nobody
/// designed.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a supported `#[field]` element type",
    label = "unsupported collection `#[field]` element",
    note = "a collection `#[field]` element must be one of the supported scalar, reference, `#[serializable]` struct or `#[serializable]` unit enum `#[field]` types",
    note = "nested collections (a `Vec` of `Vec`) are not supported"
)]
pub trait FieldElement: FieldValue {
    /// Read a whole authored array of `Self` for `key`, or `None` if the field
    /// was not authored. An authored empty array reads as `Some(vec![])`.
    fn read_authored_list(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Vec<Self>>, AuthoredFieldError>;
}

/// A `Vec<T>` field: an authored array of `T`, decoded element by element with
/// exactly `T`'s own strict rules.
///
/// The whole `Vec`, and everything it owns, is allocated here - i.e. inside the
/// plugin, by the plugin's allocator - and freed by the same plugin's drop
/// thunk. See the module docs.
impl<T: FieldElement> FieldValue for Vec<T> {
    const KIND: FieldKind = T::KIND;
    const ASSET_TYPE: Option<&'static str> = T::ASSET_TYPE;
    const CONTAINER: FieldContainer = FieldContainer::List;
    const CHILDREN: &'static [FieldMeta] = T::CHILDREN;
    const VARIANTS: &'static [&'static str] = T::VARIANTS;

    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError> {
        T::read_authored_list(fields, key)
    }

    fn to_authored(&self) -> Value {
        Value::Array(self.iter().map(T::to_authored).collect())
    }
}

/// Implement [`FieldValue`] and [`FieldElement`] for a scalar/vector type: a
/// strict reader, the matching list reader, its [`FieldKind`], and the encoder
/// inverse (`|$this| $encode` is the `to_authored` body).
macro_rules! field_value {
    ($ty:ty, $reader:ident, $kind:ident, |$this:ident| $encode:expr) => {
        impl FieldValue for $ty {
            const KIND: FieldKind = FieldKind::$kind;

            fn read_authored(
                fields: &AuthoredScriptFields,
                key: &str,
            ) -> Result<Option<Self>, AuthoredFieldError> {
                fields.$reader(key)
            }

            fn to_authored(&self) -> Value {
                let $this = self;
                $encode
            }
        }

        impl FieldElement for $ty {
            fn read_authored_list(
                fields: &AuthoredScriptFields,
                key: &str,
            ) -> Result<Option<Vec<Self>>, AuthoredFieldError> {
                fields.read_list::<Self>(key)
            }
        }
    };
}

field_value!(bool, read_bool, Bool, |v| Value::Boolean(*v));
field_value!(i8, read_i8, I8, |v| Value::Integer(i64::from(*v)));
field_value!(i16, read_i16, I16, |v| Value::Integer(i64::from(*v)));
field_value!(i32, read_i32, I32, |v| Value::Integer(i64::from(*v)));
field_value!(i64, read_i64, I64, |v| Value::Integer(*v));
field_value!(u8, read_u8, U8, |v| Value::Integer(i64::from(*v)));
field_value!(u16, read_u16, U16, |v| Value::Integer(i64::from(*v)));
field_value!(u32, read_u32, U32, |v| Value::Integer(i64::from(*v)));
// A u64 above i64::MAX cannot ride the Integer variant; its reader accepts a
// decimal string for exactly that range, so the encoder emits one there.
field_value!(u64, read_u64, U64, |v| match i64::try_from(*v) {
    Ok(n) => Value::Integer(n),
    Err(_) => Value::String(v.to_string()),
});
field_value!(f32, read_f32, F32, |v| Value::Float(f64::from(*v)));
field_value!(f64, read_f64, F64, |v| Value::Float(*v));
field_value!(char, read_char, Char, |v| Value::String(v.to_string()));
field_value!(String, read_string, String, |v| Value::String(v.clone()));
field_value!(Vec2, read_vec2, Vec2, |v| authored_components(&[v.x, v.y]));
field_value!(Vec3, read_vec3, Vec3, |v| authored_components(&[
    v.x, v.y, v.z
]));
field_value!(Vec4, read_vec4, Vec4, |v| authored_components(&[
    v.x, v.y, v.z, v.w
]));
field_value!(Quat, read_quat, Quat, |v| authored_components(&[
    v.x, v.y, v.z, v.w
]));

/// A vector/quaternion's authored form: an array of its components as floats
/// (`[x, y, z]` / `[x, y, z, w]`), matching what the strict readers accept.
fn authored_components(components: &[f32]) -> Value {
    Value::Array(
        components
            .iter()
            .map(|&c| Value::Float(f64::from(c)))
            .collect(),
    )
}

/// A reference's authored form: its UUID as a hyphenated string, with the nil
/// UUID rendered as the empty string - the same "unset" spelling
/// [`parse_ref_uuid`] maps back to nil, so the round-trip is exact.
fn authored_ref_uuid(id: Uuid) -> Value {
    Value::String(if id.is_nil() {
        String::new()
    } else {
        id.to_string()
    })
}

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

    fn to_authored(&self) -> Value {
        authored_ref_uuid(self.uuid())
    }
}

impl FieldElement for NodeRef {
    fn read_authored_list(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Vec<Self>>, AuthoredFieldError> {
        Ok(read_ref_uuid_list(fields, key, "NodeRef")?
            .map(|ids| ids.into_iter().map(NodeRef::from_uuid).collect()))
    }
}

/// An asset reference: the handle *is* the asset id, so the deserialized value is
/// already the usable handle - there is no separate runtime resolution step.
/// Authored as the asset's UUID string, exactly like [`NodeRef`].
impl<T: Asset> FieldValue for AssetRef<T> {
    const KIND: FieldKind = FieldKind::AssetRef;
    const ASSET_TYPE: Option<&'static str> = Some(T::TYPE_NAME);

    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError> {
        Ok(read_ref_uuid(fields, key, "AssetRef")?.map(AssetRef::from_uuid))
    }

    fn to_authored(&self) -> Value {
        authored_ref_uuid(self.uuid())
    }
}

impl<T: Asset> FieldElement for AssetRef<T> {
    fn read_authored_list(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Vec<Self>>, AuthoredFieldError> {
        Ok(read_ref_uuid_list(fields, key, "AssetRef")?
            .map(|ids| ids.into_iter().map(AssetRef::from_uuid).collect()))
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
        Some(text) => Ok(Some(parse_ref_uuid(&text, key.to_owned(), expected)?)),
    }
}

/// The list form: the references are authored as an array of id strings, so the
/// array itself is read as a `Vec<String>` (a non-string element is reported by
/// that reader) and each entry is then parsed by the same rules as the scalar.
fn read_ref_uuid_list(
    fields: &AuthoredScriptFields,
    key: &str,
    expected: &'static str,
) -> Result<Option<Vec<Uuid>>, AuthoredFieldError> {
    let Some(texts) = fields.read_list::<String>(key)? else {
        return Ok(None);
    };
    texts
        .into_iter()
        .enumerate()
        // `key[index]` is the element label scripting-core's own element readers
        // report, so a bad reference reads like any other bad element.
        .map(|(index, text)| parse_ref_uuid(&text, format!("{key}[{index}]"), expected))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// An authored id string -> a UUID: empty (after trimming) is the nil UUID, an
/// explicit "unset"; anything unparseable is a hard mismatch against `field`.
fn parse_ref_uuid(
    text: &str,
    field: String,
    expected: &'static str,
) -> Result<Uuid, AuthoredFieldError> {
    let trimmed = text.trim_ascii();
    if trimmed.is_empty() {
        return Ok(Uuid::nil());
    }
    Uuid::parse_str(trimmed).map_err(|error| AuthoredFieldError::TypeMismatch {
        field,
        expected,
        detail: format!("expected a UUID, found {trimmed:?}: {error}"),
    })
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

pub fn field_deserialize_thunk<T: DeserializeFields + 'static>(
    instance: &mut dyn Any,
    payload: &[u8],
) -> DeserializeStatus {
    let Some(instance) = instance.downcast_mut::<T>() else {
        return DeserializeStatus::INSTANCE_TYPE_MISMATCH;
    };
    let fields = match AuthoredScriptFields::parse(payload) {
        Ok(fields) => fields,
        Err(error) => return status_for(&error),
    };
    match instance.acacia_deserialize_fields(&fields) {
        Ok(()) => DeserializeStatus::OK,
        Err(error) => status_for(&error),
    }
}

#[cfg(test)]
#[path = "tests/fields/mod.rs"]
mod tests;

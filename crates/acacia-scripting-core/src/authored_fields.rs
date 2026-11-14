//! Strict, typed reading of a Rust script's authored `#[field]` values.
//!
//! When a `.acacia` node file carries `[node.scripts."<crate>::<Type>"]` tables,
//! the pack and staging pipeline encodes each script's field sub-table as an
//! AVAL payload with a table at the root
//! ([`acacia_binary::binary_value::encode_table`]; the `[__acacia]` metadata
//! stripped, the `enabled` flag carried separately) and stages those bytes into
//! [`PendingScriptFields`](crate::pending_script_fields::PendingScriptFields).
//! The Rust-script attach router (in `acacia-script-rs`) hands those bytes to a
//! script type's deserialize thunk, which reads each declared `#[field]` out of
//! this view and assigns it onto a freshly-constructed instance.
//!
//! Decoding here uses [`acacia_binary::binary_value::decode_table`] alone and
//! never parses TOML: TOML is an authoring-time surface, and the shipping runtime
//! reads typed bytes like every other engine payload. The decode is strict: a
//! duplicate or unsorted key makes the whole payload invalid.
//!
//! This is the Rust-native counterpart of the managed (C#) field-map path
//! ([`crate::field_map`]): same *observable* semantics, but it materializes typed
//! Rust values directly rather than a binary blob for the C# `FieldScanner`.
//!
//! # Semantics (mirrors the C# authored-field policy)
//!
//! - **Absent field** -> `Ok(None)`: the member keeps its `Default` value; not an
//!   error (a script need not author every field).
//! - **Present, well-typed** -> `Ok(Some(value))`.
//! - **Present, wrong type / out of range / non-finite / wrong arity** -> a hard
//!   [`AuthoredFieldError::TypeMismatch`]. Authoring a value the field cannot hold
//!   is a load-time error, never a silent coercion.
//! - **Unknown keys** (present in the table but not read by any `#[field]`) are
//!   simply never looked up, hence ignored.
//!
//! The readable types are the scalar numbers, `bool`, `char`, `String`, the glam
//! vectors `Vec2`/`Vec3`/`Vec4`/`Quat`, and - through [`Self::read_list`] - a
//! `Vec` of any of those. Script reference wrappers decode their serialized
//! string form through these primitives.
//!
//! # Lists
//!
//! A list field is authored as a plain array whose every element is the
//! element type's own authored form, so `Vec<f32>` reads `[1.0, 2.5]` and
//! `Vec<Vec3>` reads `[[1, 2, 3], [4, 5, 6]]`. The encoding needs nothing new:
//! [`Value::Array`] carries a tag per element, so an *empty* array is a
//! complete, decodable value on its own - nothing has to recover an element
//! type the authored text never spelled. An empty array reads as
//! `Some(vec![])`, which stays distinct from an absent field's `None` (keep the
//! member's `Default`). The reader, not the encoding, enforces homogeneity by
//! decoding every element as the declared `T`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use glam::{Quat, Vec2, Vec3, Vec4};

use acacia_binary::binary_value::decode_table;
use acacia_binary::{Table, Value};

mod nested;
mod values;

pub use values::AuthoredElement;
use values::{
    Slot, bool_value, bounded_int_value, char_value, f32_value, finite_float_value, kind_of,
    mismatch, number_array_value, string_value, u64_value,
};

/// Why reading an authored script field failed.
#[derive(Debug, Clone, PartialEq)]
pub enum AuthoredFieldError {
    /// The staged blob was not a decodable binary field payload.
    InvalidPayload(String),
    /// An authored field's value did not match its declared Rust type.
    TypeMismatch {
        /// The field key as authored. An element of a list field is reported as
        /// `key[index]`.
        field: String,
        /// The Rust type the field expected (e.g. `"i32"`, `"Vec3"`).
        expected: &'static str,
        /// A human-readable explanation of the mismatch.
        detail: String,
    },
}

impl fmt::Display for AuthoredFieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPayload(reason) => {
                write!(
                    f,
                    "authored script fields are not a valid payload: {reason}"
                )
            }
            Self::TypeMismatch {
                field,
                expected,
                detail,
            } => write!(
                f,
                "authored script field `{field}` is not a valid `{expected}`: {detail}"
            ),
        }
    }
}

impl core::error::Error for AuthoredFieldError {}

/// A parsed, read-only view of one script's authored field table.
///
/// Built once per attach via [`AuthoredScriptFields::parse`]; each `#[field]` is
/// then read by key through the typed `read_*` accessors.
#[derive(Debug, Clone, Default)]
pub struct AuthoredScriptFields {
    fields: Table,
}

impl AuthoredScriptFields {
    /// Parse a staged AVAL payload whose root value is the field table.
    pub fn parse(bytes: &[u8]) -> Result<Self, AuthoredFieldError> {
        let fields =
            decode_table(bytes).map_err(|e| AuthoredFieldError::InvalidPayload(e.to_string()))?;
        Ok(Self { fields })
    }

    /// Whether the table has no entries.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Number of authored entries (including keys no `#[field]` reads).
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Whether `key` was authored: under exactly `key`, or for a struct field
    /// as one of its literal dotted member keys (`key.hp`).
    pub fn contains(&self, key: &str) -> bool {
        self.fields.contains_key(key) || self.dotted(key).next().is_some()
    }

    /// The key a renamed field is read from: `key` when it was authored, else the
    /// first of `former_keys` that was, else `key`. A value under `key` wins over
    /// one under a former key.
    pub fn stored_key<'a>(&self, key: &'a str, former_keys: &[&'a str]) -> &'a str {
        if self.contains(key) {
            return key;
        }
        former_keys
            .iter()
            .copied()
            .find(|former| self.contains(former))
            .unwrap_or(key)
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.fields.get(key)
    }

    /// Read `key` through `read`, or `None` when the field was not authored.
    fn read_with<T>(
        &self,
        key: &str,
        read: impl FnOnce(&Value, Slot<'_>) -> Result<T, AuthoredFieldError>,
    ) -> Result<Option<T>, AuthoredFieldError> {
        match self.get(key) {
            None => Ok(None),
            Some(value) => read(value, Slot::Field(key)).map(Some),
        }
    }

    // ---- Lists ------------------------------------------------------------

    /// Read a `Vec<T>` field: an authored array whose every element is a valid
    /// `T`, decoded by exactly the rules `T`'s scalar reader applies.
    ///
    /// An empty array is a valid, complete list and reads as `Some(vec![])` -
    /// deliberately distinct from an absent field's `None`. A non-array value is
    /// a hard mismatch; so is any single element the reader rejects, reported
    /// against `key[index]`.
    pub fn read_list<T: AuthoredElement>(
        &self,
        key: &str,
    ) -> Result<Option<Vec<T>>, AuthoredFieldError> {
        let items = match self.get(key) {
            None => return Ok(None),
            Some(Value::Array(items)) => items,
            Some(other) => {
                return Err(mismatch(
                    Slot::Field(key),
                    T::LIST_TYPE,
                    format!(
                        "expected an array of {}, found {}",
                        T::ELEMENT_TYPE,
                        kind_of(other)
                    ),
                ));
            }
        };
        let mut out = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            out.push(T::read_element(item, key, index)?);
        }
        Ok(Some(out))
    }

    // ---- Booleans / text --------------------------------------------------

    /// Read a `bool` field.
    pub fn read_bool(&self, key: &str) -> Result<Option<bool>, AuthoredFieldError> {
        self.read_with(key, bool_value)
    }

    /// Read a `String` field.
    pub fn read_string(&self, key: &str) -> Result<Option<String>, AuthoredFieldError> {
        self.read_with(key, string_value)
    }

    /// Read a `char` field: a single-character string, or an integer code point.
    pub fn read_char(&self, key: &str) -> Result<Option<char>, AuthoredFieldError> {
        self.read_with(key, char_value)
    }

    // ---- Signed integers --------------------------------------------------

    /// Read an `i8` field.
    pub fn read_i8(&self, key: &str) -> Result<Option<i8>, AuthoredFieldError> {
        Ok(self
            .read_bounded_int(key, "i8", i8::MIN as i64, i8::MAX as i64)?
            .map(|n| n as i8))
    }

    /// Read an `i16` field.
    pub fn read_i16(&self, key: &str) -> Result<Option<i16>, AuthoredFieldError> {
        Ok(self
            .read_bounded_int(key, "i16", i16::MIN as i64, i16::MAX as i64)?
            .map(|n| n as i16))
    }

    /// Read an `i32` field.
    pub fn read_i32(&self, key: &str) -> Result<Option<i32>, AuthoredFieldError> {
        Ok(self
            .read_bounded_int(key, "i32", i32::MIN as i64, i32::MAX as i64)?
            .map(|n| n as i32))
    }

    /// Read an `i64` field (the full authored integer range).
    pub fn read_i64(&self, key: &str) -> Result<Option<i64>, AuthoredFieldError> {
        self.read_bounded_int(key, "i64", i64::MIN, i64::MAX)
    }

    // ---- Unsigned integers ------------------------------------------------

    /// Read a `u8` field.
    pub fn read_u8(&self, key: &str) -> Result<Option<u8>, AuthoredFieldError> {
        Ok(self
            .read_bounded_int(key, "u8", 0, u8::MAX as i64)?
            .map(|n| n as u8))
    }

    /// Read a `u16` field.
    pub fn read_u16(&self, key: &str) -> Result<Option<u16>, AuthoredFieldError> {
        Ok(self
            .read_bounded_int(key, "u16", 0, u16::MAX as i64)?
            .map(|n| n as u16))
    }

    /// Read a `u32` field.
    pub fn read_u32(&self, key: &str) -> Result<Option<u32>, AuthoredFieldError> {
        Ok(self
            .read_bounded_int(key, "u32", 0, u32::MAX as i64)?
            .map(|n| n as u32))
    }

    /// Read a `u64` field: a non-negative integer, or - for values above
    /// `i64::MAX` that a signed integer literal cannot express - a decimal
    /// string. Mirrors the managed path's large-`u64` escape hatch.
    pub fn read_u64(&self, key: &str) -> Result<Option<u64>, AuthoredFieldError> {
        self.read_with(key, u64_value)
    }

    // ---- Floats -----------------------------------------------------------

    /// Read an `f32` field (numeric, finite after narrowing).
    pub fn read_f32(&self, key: &str) -> Result<Option<f32>, AuthoredFieldError> {
        self.read_with(key, f32_value)
    }

    /// Read an `f64` field (numeric, finite).
    pub fn read_f64(&self, key: &str) -> Result<Option<f64>, AuthoredFieldError> {
        self.read_with(key, |value, slot| finite_float_value(value, slot, "f64"))
    }

    // ---- Vectors ----------------------------------------------------------

    /// Read a `Vec2` field: an array of exactly 2 finite numbers.
    pub fn read_vec2(&self, key: &str) -> Result<Option<Vec2>, AuthoredFieldError> {
        Ok(self
            .read_number_array::<2>(key, "Vec2")?
            .map(Vec2::from_array))
    }

    /// Read a `Vec3` field: an array of exactly 3 finite numbers.
    pub fn read_vec3(&self, key: &str) -> Result<Option<Vec3>, AuthoredFieldError> {
        Ok(self
            .read_number_array::<3>(key, "Vec3")?
            .map(Vec3::from_array))
    }

    /// Read a `Vec4` field: an array of exactly 4 finite numbers.
    pub fn read_vec4(&self, key: &str) -> Result<Option<Vec4>, AuthoredFieldError> {
        Ok(self
            .read_number_array::<4>(key, "Vec4")?
            .map(Vec4::from_array))
    }

    /// Read a `Quat` field: an array of exactly 4 finite numbers `[x,y,z,w]`.
    pub fn read_quat(&self, key: &str) -> Result<Option<Quat>, AuthoredFieldError> {
        Ok(self
            .read_number_array::<4>(key, "Quat")?
            .map(|[x, y, z, w]| Quat::from_xyzw(x, y, z, w)))
    }

    // ---- Shared strict primitives ----------------------------------------

    /// An integer within `[min, max]`, else a mismatch.
    fn read_bounded_int(
        &self,
        key: &str,
        expected: &'static str,
        min: i64,
        max: i64,
    ) -> Result<Option<i64>, AuthoredFieldError> {
        self.read_with(key, |value, slot| {
            bounded_int_value(value, slot, expected, min, max)
        })
    }

    /// An array of exactly `N` finite numbers, narrowed to `f32`.
    fn read_number_array<const N: usize>(
        &self,
        key: &str,
        expected: &'static str,
    ) -> Result<Option<[f32; N]>, AuthoredFieldError> {
        self.read_with(key, |value, slot| {
            number_array_value::<N>(value, slot, expected)
        })
    }
}

#[cfg(test)]
#[path = "tests/authored_fields/mod.rs"]
mod tests;

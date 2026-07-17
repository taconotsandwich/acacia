//! Strict, typed reading of a Rust script's authored `#[field]` values.
//!
//! When a `.acacia` node file carries `[node.scripts."<crate>::<Type>"]` tables,
//! the pack and staging pipeline serializes each script's field sub-table to the
//! compact binary [TLV encoding](crate::field_tlv) (the `[__acacia]` metadata
//! stripped, the `enabled` flag carried separately) and stages those bytes into
//! [`PendingScriptFields`](crate::pending_script_fields::PendingScriptFields).
//! The Rust-script attach router (in `acacia-script-rs`) hands those bytes to a
//! script type's deserialize thunk, which reads each declared `#[field]` out of
//! this view and assigns it onto a freshly-constructed instance.
//!
//! Decoding here uses [`crate::field_tlv::decode_fields`] alone and never parses
//! TOML: TOML is an authoring-time surface, and the shipping runtime reads typed
//! bytes like every other engine payload.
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
//! Only what a C# `#[field]` can carry, minus references and collections, is
//! supported here: the scalar numbers, `bool`, `char`, `String`, and the glam
//! vectors `Vec2`/`Vec3`/`Vec4`/`Quat`. Reference and collection fields are a
//! later ("v1b") increment.

use std::collections::HashMap;

use glam::{Quat, Vec2, Vec3, Vec4};

use crate::field_tlv::{decode_fields, AuthoredValue};

/// Why reading an authored script field failed.
#[derive(Debug, Clone, PartialEq)]
pub enum AuthoredFieldError {
    /// The staged blob was not a decodable binary field payload.
    InvalidPayload(String),
    /// An authored field's value did not match its declared Rust type.
    TypeMismatch {
        /// The field key as authored.
        field: String,
        /// The Rust type the field expected (e.g. `"i32"`, `"Vec3"`).
        expected: &'static str,
        /// A human-readable explanation of the mismatch.
        detail: String,
    },
}

impl std::fmt::Display for AuthoredFieldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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

impl std::error::Error for AuthoredFieldError {}

/// A parsed, read-only view of one script's authored field table.
///
/// Built once per attach via [`AuthoredScriptFields::parse`]; each `#[field]` is
/// then read by key through the typed `read_*` accessors.
#[derive(Debug, Clone, Default)]
pub struct AuthoredScriptFields {
    fields: HashMap<String, AuthoredValue>,
}

impl AuthoredScriptFields {
    /// Parse a staged field blob (a [TLV payload](crate::field_tlv)). An empty
    /// blob is a valid, empty table (a script authored with no field values).
    pub fn parse(bytes: &[u8]) -> Result<Self, AuthoredFieldError> {
        let entries =
            decode_fields(bytes).map_err(|e| AuthoredFieldError::InvalidPayload(e.to_string()))?;
        Ok(Self {
            fields: entries.into_iter().collect(),
        })
    }

    /// Whether the table has no entries.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Number of authored entries (including keys no `#[field]` reads).
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Whether `key` was authored.
    pub fn contains(&self, key: &str) -> bool {
        self.fields.contains_key(key)
    }

    fn get(&self, key: &str) -> Option<&AuthoredValue> {
        self.fields.get(key)
    }

    // ---- Booleans / text --------------------------------------------------

    /// Read a `bool` field.
    pub fn read_bool(&self, key: &str) -> Result<Option<bool>, AuthoredFieldError> {
        match self.get(key) {
            None => Ok(None),
            Some(AuthoredValue::Bool(b)) => Ok(Some(*b)),
            Some(other) => Err(self.mismatch(
                key,
                "bool",
                format!("expected a boolean, found {}", kind_of(other)),
            )),
        }
    }

    /// Read a `String` field.
    pub fn read_string(&self, key: &str) -> Result<Option<String>, AuthoredFieldError> {
        match self.get(key) {
            None => Ok(None),
            Some(AuthoredValue::Str(s)) => Ok(Some(s.clone())),
            Some(other) => Err(self.mismatch(
                key,
                "String",
                format!("expected a string, found {}", kind_of(other)),
            )),
        }
    }

    /// Read a `char` field: a single-character string, or an integer code point.
    pub fn read_char(&self, key: &str) -> Result<Option<char>, AuthoredFieldError> {
        match self.get(key) {
            None => Ok(None),
            Some(AuthoredValue::Str(s)) => {
                let mut chars = s.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Ok(Some(c)),
                    _ => Err(self.mismatch(
                        key,
                        "char",
                        format!("expected a single-character string, found {s:?}"),
                    )),
                }
            }
            Some(AuthoredValue::Integer(n)) => u32::try_from(*n)
                .ok()
                .and_then(char::from_u32)
                .map(Some)
                .ok_or_else(|| {
                    self.mismatch(
                        key,
                        "char",
                        format!("{n} is not a valid Unicode scalar value"),
                    )
                }),
            Some(other) => Err(self.mismatch(
                key,
                "char",
                format!(
                    "expected a single-character string or code point, found {}",
                    kind_of(other)
                ),
            )),
        }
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
        match self.get(key) {
            None => Ok(None),
            Some(AuthoredValue::Integer(n)) => u64::try_from(*n).map(Some).map_err(|_| {
                self.mismatch(key, "u64", format!("value {n} is out of range for u64"))
            }),
            Some(AuthoredValue::Str(s)) => s.trim().parse::<u64>().map(Some).map_err(|_| {
                self.mismatch(key, "u64", format!("string {s:?} is not a u64 in decimal"))
            }),
            Some(other) => Err(self.mismatch(
                key,
                "u64",
                format!("expected an integer, found {}", kind_of(other)),
            )),
        }
    }

    // ---- Floats -----------------------------------------------------------

    /// Read an `f32` field (numeric, finite after narrowing).
    pub fn read_f32(&self, key: &str) -> Result<Option<f32>, AuthoredFieldError> {
        match self.read_finite_float(key, "f32")? {
            None => Ok(None),
            Some(n) => {
                let narrowed = n as f32;
                if narrowed.is_finite() {
                    Ok(Some(narrowed))
                } else {
                    Err(self.mismatch(key, "f32", format!("value {n} is out of range for f32")))
                }
            }
        }
    }

    /// Read an `f64` field (numeric, finite).
    pub fn read_f64(&self, key: &str) -> Result<Option<f64>, AuthoredFieldError> {
        self.read_finite_float(key, "f64")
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
        match self.get(key) {
            None => Ok(None),
            Some(AuthoredValue::Integer(n)) => {
                if *n >= min && *n <= max {
                    Ok(Some(*n))
                } else {
                    Err(self.mismatch(
                        key,
                        expected,
                        format!("value {n} is out of range for {expected}"),
                    ))
                }
            }
            Some(other) => Err(self.mismatch(
                key,
                expected,
                format!("expected an integer, found {}", kind_of(other)),
            )),
        }
    }

    /// A float or integer, finite, as `f64`.
    fn read_finite_float(
        &self,
        key: &str,
        expected: &'static str,
    ) -> Result<Option<f64>, AuthoredFieldError> {
        let n = match self.get(key) {
            None => return Ok(None),
            Some(AuthoredValue::Float(f)) => *f,
            Some(AuthoredValue::Integer(i)) => *i as f64,
            Some(other) => {
                return Err(self.mismatch(
                    key,
                    expected,
                    format!("expected a number, found {}", kind_of(other)),
                ))
            }
        };
        if n.is_finite() {
            Ok(Some(n))
        } else {
            Err(self.mismatch(key, expected, "value is not finite".to_owned()))
        }
    }

    /// An array of exactly `N` finite numbers, narrowed to `f32`.
    fn read_number_array<const N: usize>(
        &self,
        key: &str,
        expected: &'static str,
    ) -> Result<Option<[f32; N]>, AuthoredFieldError> {
        let array = match self.get(key) {
            None => return Ok(None),
            Some(AuthoredValue::Array(a)) => a,
            Some(other) => {
                return Err(self.mismatch(
                    key,
                    expected,
                    format!("expected an array of {N} numbers, found {}", kind_of(other)),
                ))
            }
        };
        if array.len() != N {
            return Err(self.mismatch(
                key,
                expected,
                format!("expected {N} components, found {}", array.len()),
            ));
        }
        let mut out = [0.0f32; N];
        for (i, element) in array.iter().enumerate() {
            let n = match element {
                AuthoredValue::Float(f) => *f,
                AuthoredValue::Integer(v) => *v as f64,
                other => {
                    return Err(self.mismatch(
                        key,
                        expected,
                        format!("component {i} is not a number (found {})", kind_of(other)),
                    ))
                }
            };
            let narrowed = n as f32;
            if !narrowed.is_finite() {
                return Err(self.mismatch(key, expected, format!("component {i} is not finite")));
            }
            out[i] = narrowed;
        }
        Ok(Some(out))
    }

    /// Build a [`AuthoredFieldError::TypeMismatch`] for `key`.
    fn mismatch(&self, key: &str, expected: &'static str, detail: String) -> AuthoredFieldError {
        AuthoredFieldError::TypeMismatch {
            field: key.to_owned(),
            expected,
            detail,
        }
    }
}

/// The kind name of a value, for error messages.
fn kind_of(value: &AuthoredValue) -> &'static str {
    match value {
        AuthoredValue::Str(_) => "a string",
        AuthoredValue::Integer(_) => "an integer",
        AuthoredValue::Float(_) => "a float",
        AuthoredValue::Bool(_) => "a boolean",
        AuthoredValue::Datetime(_) => "a datetime",
        AuthoredValue::Array(_) => "an array",
        AuthoredValue::Table(_) => "a table",
    }
}

#[cfg(test)]
mod tests;

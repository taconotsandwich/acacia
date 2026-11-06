//! Strict conversions from one decoded [`AuthoredValue`] to a scalar Rust type.
//!
//! Every rule in [the parent module](super)'s semantics section lives here, once:
//! [`AuthoredScriptFields`](super::AuthoredScriptFields)'s `read_*` accessors
//! apply them to a value looked up by key, and [`AuthoredElement`] applies the
//! very same functions to a value sitting at an index inside an authored array.
//! A `Vec<T>` field therefore accepts exactly the values its scalar counterpart
//! accepts, and rejects exactly what it rejects.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;

use glam::{Quat, Vec2, Vec3, Vec4};

use crate::field_tlv::AuthoredValue;

use super::AuthoredFieldError;

/// Where a value sits, for error messages: a whole field, or one element of an
/// authored array. Only rendered when a conversion actually fails, so the happy
/// path never formats a label.
#[derive(Clone, Copy, Debug)]
pub(super) enum Slot<'a> {
    /// The field `key` itself.
    Field(&'a str),
    /// Index `usize` within the array authored for field `key`.
    Element(&'a str, usize),
}

impl Slot<'_> {
    /// The `field` name an [`AuthoredFieldError::TypeMismatch`] reports.
    fn label(self) -> String {
        match self {
            Self::Field(key) => key.to_owned(),
            Self::Element(key, index) => format!("{key}[{index}]"),
        }
    }
}

/// Build a [`AuthoredFieldError::TypeMismatch`] for `slot`.
pub(super) fn mismatch(
    slot: Slot<'_>,
    expected: &'static str,
    detail: String,
) -> AuthoredFieldError {
    AuthoredFieldError::TypeMismatch {
        field: slot.label(),
        expected,
        detail,
    }
}

/// The kind name of a value, for error messages.
pub(super) fn kind_of(value: &AuthoredValue) -> &'static str {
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

// ---- Scalar conversions ----------------------------------------------------

/// A `bool`.
pub(super) fn bool_value(
    value: &AuthoredValue,
    slot: Slot<'_>,
) -> Result<bool, AuthoredFieldError> {
    match value {
        AuthoredValue::Bool(b) => Ok(*b),
        other => Err(mismatch(
            slot,
            "bool",
            format!("expected a boolean, found {}", kind_of(other)),
        )),
    }
}

/// A `String`.
pub(super) fn string_value(
    value: &AuthoredValue,
    slot: Slot<'_>,
) -> Result<String, AuthoredFieldError> {
    match value {
        AuthoredValue::Str(s) => Ok(s.clone()),
        other => Err(mismatch(
            slot,
            "String",
            format!("expected a string, found {}", kind_of(other)),
        )),
    }
}

/// A `char`: a single-character string, or an integer code point.
pub(super) fn char_value(
    value: &AuthoredValue,
    slot: Slot<'_>,
) -> Result<char, AuthoredFieldError> {
    match value {
        AuthoredValue::Str(s) => {
            let mut chars = s.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Ok(c),
                _ => Err(mismatch(
                    slot,
                    "char",
                    format!("expected a single-character string, found {s:?}"),
                )),
            }
        }
        AuthoredValue::Integer(n) => {
            u32::try_from(*n)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| {
                    mismatch(
                        slot,
                        "char",
                        format!("{n} is not a valid Unicode scalar value"),
                    )
                })
        }
        other => Err(mismatch(
            slot,
            "char",
            format!(
                "expected a single-character string or code point, found {}",
                kind_of(other)
            ),
        )),
    }
}

/// An integer within `[min, max]`.
pub(super) fn bounded_int_value(
    value: &AuthoredValue,
    slot: Slot<'_>,
    expected: &'static str,
    min: i64,
    max: i64,
) -> Result<i64, AuthoredFieldError> {
    match value {
        AuthoredValue::Integer(n) => {
            if *n >= min && *n <= max {
                Ok(*n)
            } else {
                Err(mismatch(
                    slot,
                    expected,
                    format!("value {n} is out of range for {expected}"),
                ))
            }
        }
        other => Err(mismatch(
            slot,
            expected,
            format!("expected an integer, found {}", kind_of(other)),
        )),
    }
}

/// A `u64`: a non-negative integer, or - for values above `i64::MAX` that a
/// signed integer literal cannot express - a decimal string. Mirrors the managed
/// path's large-`u64` escape hatch.
pub(super) fn u64_value(value: &AuthoredValue, slot: Slot<'_>) -> Result<u64, AuthoredFieldError> {
    match value {
        AuthoredValue::Integer(n) => u64::try_from(*n)
            .map_err(|_| mismatch(slot, "u64", format!("value {n} is out of range for u64"))),
        AuthoredValue::Str(s) => s
            .trim_ascii()
            .parse::<u64>()
            .map_err(|_| mismatch(slot, "u64", format!("string {s:?} is not a u64 in decimal"))),
        other => Err(mismatch(
            slot,
            "u64",
            format!("expected an integer, found {}", kind_of(other)),
        )),
    }
}

/// A float or integer, finite, as `f64`.
pub(super) fn finite_float_value(
    value: &AuthoredValue,
    slot: Slot<'_>,
    expected: &'static str,
) -> Result<f64, AuthoredFieldError> {
    let n = match value {
        AuthoredValue::Float(f) => *f,
        AuthoredValue::Integer(i) => *i as f64,
        other => {
            return Err(mismatch(
                slot,
                expected,
                format!("expected a number, found {}", kind_of(other)),
            ));
        }
    };
    if n.is_finite() {
        Ok(n)
    } else {
        Err(mismatch(slot, expected, "value is not finite".to_owned()))
    }
}

/// An `f32`: numeric, and still finite after narrowing.
pub(super) fn f32_value(value: &AuthoredValue, slot: Slot<'_>) -> Result<f32, AuthoredFieldError> {
    let n = finite_float_value(value, slot, "f32")?;
    let narrowed = n as f32;
    if narrowed.is_finite() {
        Ok(narrowed)
    } else {
        Err(mismatch(
            slot,
            "f32",
            format!("value {n} is out of range for f32"),
        ))
    }
}

/// An array of exactly `N` finite numbers, narrowed to `f32`.
pub(super) fn number_array_value<const N: usize>(
    value: &AuthoredValue,
    slot: Slot<'_>,
    expected: &'static str,
) -> Result<[f32; N], AuthoredFieldError> {
    let array = match value {
        AuthoredValue::Array(a) => a,
        other => {
            return Err(mismatch(
                slot,
                expected,
                format!("expected an array of {N} numbers, found {}", kind_of(other)),
            ));
        }
    };
    if array.len() != N {
        return Err(mismatch(
            slot,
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
                return Err(mismatch(
                    slot,
                    expected,
                    format!("component {i} is not a number (found {})", kind_of(other)),
                ));
            }
        };
        let narrowed = n as f32;
        if !narrowed.is_finite() {
            return Err(mismatch(
                slot,
                expected,
                format!("component {i} is not finite"),
            ));
        }
        out[i] = narrowed;
    }
    Ok(out)
}

// ---- Element decoding ------------------------------------------------------

/// A scalar type that may appear as an element of an authored array, i.e. the
/// `T` of a `Vec<T>` script field.
///
/// Implemented here for exactly the scalar authored-field types. There is
/// deliberately no impl for `Vec<T>` itself: an authored array of arrays is a
/// `Vec2`/`Vec3`/`Vec4`/`Quat`, never a nested collection, so
/// [`read_list`](super::AuthoredScriptFields::read_list) can only ever produce a
/// flat `Vec` of scalars.
pub trait AuthoredElement: Sized {
    /// The Rust element type's name, as errors report it (e.g. `"f32"`).
    const ELEMENT_TYPE: &'static str;

    /// The Rust list type's name, as errors report it (e.g. `"Vec<f32>"`).
    const LIST_TYPE: &'static str;

    /// Decode `value`, which sits at `index` in the array authored for `field`.
    fn read_element(
        value: &AuthoredValue,
        field: &str,
        index: usize,
    ) -> Result<Self, AuthoredFieldError>;
}

/// Implement [`AuthoredElement`] by naming the element type and the conversion
/// that reads one value of it.
macro_rules! authored_element {
    ($ty:ty, $name:literal, $read:expr_2021) => {
        impl AuthoredElement for $ty {
            const ELEMENT_TYPE: &'static str = $name;
            const LIST_TYPE: &'static str = concat!("Vec<", $name, ">");

            fn read_element(
                value: &AuthoredValue,
                field: &str,
                index: usize,
            ) -> Result<Self, AuthoredFieldError> {
                let read: fn(&AuthoredValue, Slot<'_>) -> Result<Self, AuthoredFieldError> = $read;
                read(value, Slot::Element(field, index))
            }
        }
    };
}

authored_element!(bool, "bool", bool_value);
authored_element!(String, "String", string_value);
authored_element!(char, "char", char_value);
authored_element!(u64, "u64", u64_value);
authored_element!(f32, "f32", f32_value);
authored_element!(f64, "f64", |value, slot| finite_float_value(
    value, slot, "f64"
));

/// Implement [`AuthoredElement`] for a narrow integer via the bounded reader.
macro_rules! authored_int_element {
    ($ty:ty, $name:literal) => {
        authored_element!($ty, $name, |value, slot| Ok(bounded_int_value(
            value,
            slot,
            $name,
            <$ty>::MIN as i64,
            <$ty>::MAX as i64
        )? as $ty));
    };
}

authored_int_element!(i8, "i8");
authored_int_element!(i16, "i16");
authored_int_element!(i32, "i32");
authored_int_element!(i64, "i64");
authored_int_element!(u8, "u8");
authored_int_element!(u16, "u16");
authored_int_element!(u32, "u32");

authored_element!(Vec2, "Vec2", |value, slot| Ok(Vec2::from_array(
    number_array_value::<2>(value, slot, "Vec2")?
)));
authored_element!(Vec3, "Vec3", |value, slot| Ok(Vec3::from_array(
    number_array_value::<3>(value, slot, "Vec3")?
)));
authored_element!(Vec4, "Vec4", |value, slot| Ok(Vec4::from_array(
    number_array_value::<4>(value, slot, "Vec4")?
)));
authored_element!(Quat, "Quat", |value, slot| {
    let [x, y, z, w] = number_array_value::<4>(value, slot, "Quat")?;
    Ok(Quat::from_xyzw(x, y, z, w))
});

//! Typed payload codec for Acacia's `.acaciadata` baked-asset envelope.
//!
//! This is the second payload form alongside [`crate::binary_value`]. Use the
//! value tree for authored-shaped data with named, heterogeneous fields, and
//! this directly serialized form for bulk numeric data with fixed-width floats
//! and typed arrays. Its distinct magic makes the wrong decoder fail before it
//! can misread the payload.

use alloc::format;
use alloc::string::ToString;
#[cfg(any(feature = "typed-payload-encoding", test))]
use alloc::vec::Vec;

use crate::binary_io::{read_str32, read_u16};
#[cfg(any(feature = "typed-payload-encoding", test))]
use crate::binary_io::{write_str32, write_u16};
#[cfg(any(feature = "typed-payload-encoding", test))]
use serde::Serialize;
use serde::de::DeserializeOwned;

const MAGIC: [u8; 4] = *b"ATYP";
const FORMAT_VERSION: u16 = 1;

/// Encode a typed value into the `.acaciadata` payload envelope.
///
/// Returns [`crate::BinaryError::Serialize`] if the value's [`Serialize`]
/// implementation rejects postcard serialization, and
/// [`crate::BinaryError::Length`] if `type_name` is longer than `u32::MAX` bytes.
#[cfg(any(feature = "typed-payload-encoding", test))]
pub fn encode<T: Serialize>(type_name: &str, value: &T) -> Result<Vec<u8>, crate::BinaryError> {
    let payload = postcard::to_allocvec(value).map_err(|error| {
        crate::BinaryError::Serialize(format!("typed payload: postcard encode failed: {error}"))
    })?;
    let mut buf = Vec::with_capacity(10 + type_name.len() + payload.len());
    buf.extend_from_slice(&MAGIC);
    write_u16(&mut buf, FORMAT_VERSION);
    write_str32(&mut buf, type_name)?;
    buf.extend_from_slice(&payload);
    Ok(buf)
}

/// Decode a typed value previously produced by [`encode`].
///
/// Returns [`crate::BinaryError::Deserialize`] on a bad magic, an unsupported
/// version, a type-name mismatch, malformed postcard data, or trailing bytes.
pub fn decode<T: DeserializeOwned>(
    expected_type_name: &str,
    bytes: &[u8],
) -> Result<T, crate::BinaryError> {
    let (value, remaining) = decode_prefix(expected_type_name, bytes)?;
    if !remaining.is_empty() {
        return Err(crate::BinaryError::Deserialize(format!(
            "typed payload: {} trailing byte(s) after complete payload",
            remaining.len()
        )));
    }
    Ok(value)
}

/// Read a payload header after validating its envelope, leaving the body unread.
/// A versioned consumer can reject an unsupported schema before decoding a body
/// whose layout it does not understand. Complete payloads must use [`decode`].
pub fn decode_prefix<'a, T: DeserializeOwned>(
    expected_type_name: &str,
    bytes: &'a [u8],
) -> Result<(T, &'a [u8]), crate::BinaryError> {
    if bytes.len() < 4 || bytes[0..4] != MAGIC {
        return Err(crate::BinaryError::Deserialize(
            "typed payload: bad magic".to_string(),
        ));
    }
    let mut pos = 4;

    let version = read_u16(bytes, &mut pos)?;
    if version != FORMAT_VERSION {
        return Err(crate::BinaryError::Deserialize(format!(
            "typed payload: unsupported version {version}; expected {FORMAT_VERSION}"
        )));
    }

    let stored_type_name = read_str32(bytes, &mut pos)?;
    if stored_type_name != expected_type_name {
        return Err(crate::BinaryError::Deserialize(format!(
            "typed payload: type name mismatch: expected {expected_type_name:?}, found {stored_type_name:?}"
        )));
    }

    postcard::take_from_bytes(&bytes[pos..]).map_err(|error| {
        crate::BinaryError::Deserialize(format!("typed payload: postcard decode failed: {error}"))
    })
}

#[cfg(test)]
#[path = "tests/typed_payload/mod.rs"]
mod tests;

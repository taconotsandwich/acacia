//! Self-describing binary encoding (TLV) for native Rust script field payloads.
//!
//! A native script's authored field table rides the pipeline - packed node
//! binary, then [`PendingScriptFields`](crate::pending_script_fields) staging -
//! as a compact tag-length-value blob rather than TOML text. The runtime attach
//! path decodes it with [`decode_fields`] alone, which never parses TOML: TOML
//! stays an authoring-time surface, and the shipping binary carries typed bytes
//! like every other engine payload.
//!
//! # Wire format
//!
//! A payload is either **empty** (zero bytes -> the empty table, i.e. a script
//! authored with no field values) or:
//!
//! ```text
//! [u8 version = 1]
//! [u32 entry_count]
//! entry* := [u32 key_len][key_utf8][value]
//! ```
//!
//! A `value` is a one-byte type tag followed by its little-endian payload:
//!
//! | tag  | type       | payload                                              |
//! |------|------------|------------------------------------------------------|
//! | 0    | `Bool`     | `u8` (0 or 1)                                         |
//! | 1    | `Integer`  | `i64` LE                                             |
//! | 2    | `Float`    | `f64` LE                                             |
//! | 3    | `String`   | `u32 len` + UTF-8 bytes                              |
//! | 4    | `Array`    | `u32 count` + `count` values                        |
//! | 5    | `Table`    | `u32 count` + `count` (`u32 key_len`+key+value)     |
//! | 6    | `Datetime` | `u32 len` + UTF-8 bytes (RFC 3339 text)             |
//!
//! The tag set mirrors the `toml::Value` variants exactly, so a native field
//! table round-trips through the [toml bridge](encode_toml_table) losslessly and
//! the reader's coercion policy is byte-for-byte the TOML one.

use std::fmt;

/// The wire-format version stamped as the first byte of a non-empty payload.
pub const TLV_VERSION: u8 = 1;

const TAG_BOOL: u8 = 0;
const TAG_INT: u8 = 1;
const TAG_FLOAT: u8 = 2;
const TAG_STRING: u8 = 3;
const TAG_ARRAY: u8 = 4;
const TAG_TABLE: u8 = 5;
const TAG_DATETIME: u8 = 6;

/// One decoded authored value. The variants mirror `toml::Value` so the strict
/// readers in [`crate::authored_fields`] apply the same coercion policy they did
/// against TOML, and the [toml bridge](encode_toml_table) is lossless.
#[derive(Debug, Clone, PartialEq)]
pub enum AuthoredValue {
    Bool(bool),
    Integer(i64),
    Float(f64),
    Str(String),
    Array(Vec<AuthoredValue>),
    Table(Vec<(String, AuthoredValue)>),
    /// A datetime, kept as its authored RFC 3339 text. No `#[field]` type reads
    /// one; it exists only so an arbitrary authored table round-trips.
    Datetime(String),
}

/// Why decoding a TLV payload failed. Surfaced to callers as
/// [`AuthoredFieldError::InvalidPayload`](crate::authored_fields::AuthoredFieldError::InvalidPayload).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlvError {
    /// The payload ended before a declared field/length was fully read.
    Truncated,
    /// The version byte is not one this build understands.
    UnsupportedVersion(u8),
    /// A value carried an unknown type tag.
    UnknownTag(u8),
    /// A length prefix does not fit the platform's `usize`.
    LengthOverflow,
    /// A string/key was not valid UTF-8.
    BadUtf8,
    /// Bytes remained after the declared entries were decoded.
    TrailingBytes,
}

impl fmt::Display for TlvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "binary field payload ended unexpectedly"),
            Self::UnsupportedVersion(v) => {
                write!(f, "unsupported binary field payload version {v}")
            }
            Self::UnknownTag(t) => write!(f, "unknown binary field value tag {t}"),
            Self::LengthOverflow => write!(f, "binary field length prefix is out of range"),
            Self::BadUtf8 => write!(f, "binary field string is not valid UTF-8"),
            Self::TrailingBytes => write!(f, "binary field payload has trailing bytes"),
        }
    }
}

impl std::error::Error for TlvError {}

// ---- Encoder ---------------------------------------------------------------

/// Encode a top-level field table to a TLV payload. An empty table encodes to an
/// empty slice (the canonical "no authored fields" blob).
pub fn encode_fields(entries: &[(String, AuthoredValue)]) -> Vec<u8> {
    if entries.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(1 + 4 + entries.len() * 8);
    out.push(TLV_VERSION);
    write_len(&mut out, entries.len());
    for (key, value) in entries {
        write_str(&mut out, key);
        write_value(&mut out, value);
    }
    out
}

fn write_value(out: &mut Vec<u8>, value: &AuthoredValue) {
    match value {
        AuthoredValue::Bool(b) => {
            out.push(TAG_BOOL);
            out.push(u8::from(*b));
        }
        AuthoredValue::Integer(i) => {
            out.push(TAG_INT);
            out.extend_from_slice(&i.to_le_bytes());
        }
        AuthoredValue::Float(f) => {
            out.push(TAG_FLOAT);
            out.extend_from_slice(&f.to_le_bytes());
        }
        AuthoredValue::Str(s) => {
            out.push(TAG_STRING);
            write_str(out, s);
        }
        AuthoredValue::Array(items) => {
            out.push(TAG_ARRAY);
            write_len(out, items.len());
            for item in items {
                write_value(out, item);
            }
        }
        AuthoredValue::Table(entries) => {
            out.push(TAG_TABLE);
            write_len(out, entries.len());
            for (key, value) in entries {
                write_str(out, key);
                write_value(out, value);
            }
        }
        AuthoredValue::Datetime(s) => {
            out.push(TAG_DATETIME);
            write_str(out, s);
        }
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    write_len(out, s.len());
    out.extend_from_slice(s.as_bytes());
}

fn write_len(out: &mut Vec<u8>, len: usize) {
    // Field tables are tiny; a u32 length is always sufficient and keeps the
    // wire format fixed-width. `as u32` truncation cannot occur for any table a
    // node file can hold, but debug builds still assert it.
    debug_assert!(u32::try_from(len).is_ok(), "field length exceeds u32");
    out.extend_from_slice(&(len as u32).to_le_bytes());
}

// ---- Decoder ---------------------------------------------------------------

/// Decode a top-level field table from a TLV payload. An empty slice decodes to
/// the empty table.
pub fn decode_fields(bytes: &[u8]) -> Result<Vec<(String, AuthoredValue)>, TlvError> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut cursor = Cursor::new(bytes);
    let version = cursor.take_u8()?;
    if version != TLV_VERSION {
        return Err(TlvError::UnsupportedVersion(version));
    }
    let count = cursor.take_len()?;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let key = cursor.take_str()?;
        let value = cursor.take_value()?;
        entries.push((key, value));
    }
    if !cursor.at_end() {
        return Err(TlvError::TrailingBytes);
    }
    Ok(entries)
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn at_end(&self) -> bool {
        self.pos == self.data.len()
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], TlvError> {
        let end = self.pos.checked_add(len).ok_or(TlvError::LengthOverflow)?;
        let slice = self.data.get(self.pos..end).ok_or(TlvError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn take_u8(&mut self) -> Result<u8, TlvError> {
        Ok(self.take(1)?[0])
    }

    fn take_len(&mut self) -> Result<usize, TlvError> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| TlvError::Truncated)?;
        usize::try_from(u32::from_le_bytes(bytes)).map_err(|_| TlvError::LengthOverflow)
    }

    fn take_str(&mut self) -> Result<String, TlvError> {
        let len = self.take_len()?;
        let bytes = self.take(len)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| TlvError::BadUtf8)
    }

    fn take_value(&mut self) -> Result<AuthoredValue, TlvError> {
        let tag = self.take_u8()?;
        match tag {
            TAG_BOOL => Ok(AuthoredValue::Bool(self.take_u8()? != 0)),
            TAG_INT => {
                let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| TlvError::Truncated)?;
                Ok(AuthoredValue::Integer(i64::from_le_bytes(bytes)))
            }
            TAG_FLOAT => {
                let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| TlvError::Truncated)?;
                Ok(AuthoredValue::Float(f64::from_le_bytes(bytes)))
            }
            TAG_STRING => Ok(AuthoredValue::Str(self.take_str()?)),
            TAG_ARRAY => {
                let count = self.take_len()?;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    items.push(self.take_value()?);
                }
                Ok(AuthoredValue::Array(items))
            }
            TAG_TABLE => {
                let count = self.take_len()?;
                let mut entries = Vec::with_capacity(count);
                for _ in 0..count {
                    let key = self.take_str()?;
                    entries.push((key, self.take_value()?));
                }
                Ok(AuthoredValue::Table(entries))
            }
            TAG_DATETIME => Ok(AuthoredValue::Datetime(self.take_str()?)),
            other => Err(TlvError::UnknownTag(other)),
        }
    }
}

// ---- TOML bridge (authoring / pack / staging time only) --------------------
//
// These helpers translate between `toml::Value` and the TLV wire format. They
// run at pack, staging, and editor time - never on the runtime attach path,
// which uses `decode_fields` above. Kept here so `acacia-node` (pack/staging)
// and the field tests share one lossless definition of the mapping.

/// Encode a TOML field table to a TLV payload.
pub fn encode_toml_table(table: &toml::Table) -> Vec<u8> {
    let entries: Vec<(String, AuthoredValue)> = table
        .iter()
        .map(|(key, value)| (key.clone(), toml_value_to_authored(value)))
        .collect();
    encode_fields(&entries)
}

/// Decode a TLV payload back into a TOML field table.
pub fn decode_to_toml_table(bytes: &[u8]) -> Result<toml::Table, TlvError> {
    let entries = decode_fields(bytes)?;
    Ok(entries
        .into_iter()
        .map(|(key, value)| (key, authored_value_to_toml(value)))
        .collect())
}

fn toml_value_to_authored(value: &toml::Value) -> AuthoredValue {
    match value {
        toml::Value::Boolean(b) => AuthoredValue::Bool(*b),
        toml::Value::Integer(i) => AuthoredValue::Integer(*i),
        toml::Value::Float(f) => AuthoredValue::Float(*f),
        toml::Value::String(s) => AuthoredValue::Str(s.clone()),
        toml::Value::Datetime(dt) => AuthoredValue::Datetime(dt.to_string()),
        toml::Value::Array(items) => {
            AuthoredValue::Array(items.iter().map(toml_value_to_authored).collect())
        }
        toml::Value::Table(table) => AuthoredValue::Table(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_value_to_authored(value)))
                .collect(),
        ),
    }
}

fn authored_value_to_toml(value: AuthoredValue) -> toml::Value {
    match value {
        AuthoredValue::Bool(b) => toml::Value::Boolean(b),
        AuthoredValue::Integer(i) => toml::Value::Integer(i),
        AuthoredValue::Float(f) => toml::Value::Float(f),
        AuthoredValue::Str(s) => toml::Value::String(s),
        AuthoredValue::Array(items) => {
            toml::Value::Array(items.into_iter().map(authored_value_to_toml).collect())
        }
        AuthoredValue::Table(entries) => toml::Value::Table(
            entries
                .into_iter()
                .map(|(key, value)| (key, authored_value_to_toml(value)))
                .collect(),
        ),
        // A datetime is preserved as its authored text; parse it back to a real
        // TOML datetime, falling back to a string only if the text is unparsable
        // (which cannot happen for text this codec itself produced).
        AuthoredValue::Datetime(s) => s
            .parse::<toml::value::Datetime>()
            .map(toml::Value::Datetime)
            .unwrap_or(toml::Value::String(s)),
    }
}

#[cfg(test)]
mod tests;

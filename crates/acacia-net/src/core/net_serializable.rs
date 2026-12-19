//! Hand-written network codecs, the Rust side of C# `INetSerializable`. A
//! type that implements [`NetSerializable`] is written and read by its own
//! methods wherever a message, struct or RPC sends it, in place of a codec
//! built from its fields. [`NetWriter`] and [`NetReader`] expose the postcard
//! primitives C# `NetWriter` and `NetReader` expose, byte for byte.
//!
//! Each payload owns a single cursor, recursion budget and entity resolver.
//! A hand-written value shares them with every surrounding field.

use super::wire::{Color, MAX_RECURSION_DEPTH, WireStruct};
use acacia_core::{AssetId, Entity};
use std::fmt;
use std::num::NonZeroU64;
use uuid::Uuid;

/// Re-exported so `#[derive(NetSerializable)]` works without naming it.
pub use acacia_net_derive::NetSerializable;

/// A type that writes and reads its own wire form.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not implement NetSerializable",
    label = "no hand-written codec",
    note = "a type that derives NetSerializable writes `impl NetSerializable for {Self}` with its own `write` and `read`"
)]
pub trait NetSerializable: Default + 'static {
    /// Writes the value.
    fn write(&self, w: &mut NetWriter<'_>) -> Result<(), NetCodecError>;

    /// Reads the value [`write`](Self::write) wrote, into a default instance.
    fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetCodecError>;
}

/// Why a hand-written codec could not write or read a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetCodecError {
    InvalidValue(String),
    MissingEntityMap,
    EntityNotNetworked,
}

impl NetCodecError {
    /// An error that says `message`.
    pub fn new(message: impl fmt::Display) -> Self {
        Self::InvalidValue(message.to_string())
    }
}

impl fmt::Display for NetCodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidValue(reason) => formatter.write_str(reason),
            Self::MissingEntityMap => formatter.write_str("no entity map for this payload"),
            Self::EntityNotNetworked => formatter.write_str("the entity has no network identity"),
        }
    }
}

impl std::error::Error for NetCodecError {}

type SendEntity<'a> = dyn FnMut(Entity) -> Result<Option<NonZeroU64>, NetCodecError> + 'a;
pub(super) type ReceiveEntity<'a> = dyn FnMut(NonZeroU64) -> Result<Option<Entity>, NetCodecError> + 'a;

macro_rules! nesting {
    () => {
        #[doc(hidden)]
        pub fn with_struct<T>(
            &mut self,
            shape: &'static WireStruct,
            body: impl FnOnce(&mut Self) -> Result<T, NetCodecError>,
        ) -> Result<T, NetCodecError> {
            if !shape.reaches_itself() {
                return body(self);
            }
            self.with_depth(shape.path(), body)
        }

        #[doc(hidden)]
        pub fn with_depth<T>(
            &mut self,
            path: &str,
            body: impl FnOnce(&mut Self) -> Result<T, NetCodecError>,
        ) -> Result<T, NetCodecError> {
            if self.depth >= MAX_RECURSION_DEPTH {
                return Err(NetCodecError::new(format!(
                    "'{}' nests deeper than {MAX_RECURSION_DEPTH} levels",
                    path
                )));
            }
            self.depth += 1;
            let result = body(self);
            self.depth -= 1;
            result
        }
    };
}

/// Writes the postcard primitives of a hand-written codec.
pub struct NetWriter<'a> {
    out: &'a mut Vec<u8>,
    depth: usize,
    pub(super) send: Option<&'a mut SendEntity<'a>>,
}

impl<'a> NetWriter<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            depth: 0,
            send: None,
        }
    }

    nesting!();

    pub(crate) fn write_leaf<T: serde::Serialize>(&mut self, value: &T) -> Result<(), NetCodecError> {
        super::codec::encode_bounded_value_into(value, self.out).map_err(NetCodecError::new)
    }

    fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.out.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.out.push(value as u8);
    }

    pub fn write_bool(&mut self, value: bool) {
        self.out.push(u8::from(value));
    }

    pub fn write_u8(&mut self, value: u8) {
        self.out.push(value);
    }

    pub fn write_i8(&mut self, value: i8) {
        self.out.push(value as u8);
    }

    pub fn write_u16(&mut self, value: u16) {
        self.varint(value.into());
    }

    pub fn write_i16(&mut self, value: i16) {
        self.write_u16(((value << 1) ^ (value >> 15)) as u16);
    }

    pub fn write_u32(&mut self, value: u32) {
        self.varint(value.into());
    }

    pub fn write_i32(&mut self, value: i32) {
        self.write_u32(((value << 1) ^ (value >> 31)) as u32);
    }

    pub fn write_u64(&mut self, value: u64) {
        self.varint(value);
    }

    pub fn write_i64(&mut self, value: i64) {
        self.write_u64(((value << 1) ^ (value >> 63)) as u64);
    }

    pub fn write_f32(&mut self, value: f32) {
        self.out.extend(value.to_le_bytes());
    }

    pub fn write_f64(&mut self, value: f64) {
        self.out.extend(value.to_le_bytes());
    }

    /// Writes UTF-8 bytes behind their varint length.
    pub fn write_string(&mut self, value: &str) {
        self.write_bytes(value.as_bytes());
    }

    /// Writes bytes behind their varint length.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.write_seq_len(bytes.len());
        self.out.extend_from_slice(bytes);
    }

    /// Writes the varint length of a sequence whose elements follow.
    pub fn write_seq_len(&mut self, length: usize) {
        self.varint(length as u64);
    }

    /// Writes the tag of an option: a present value follows it.
    pub fn write_option_tag(&mut self, is_some: bool) {
        self.write_bool(is_some);
    }

    pub fn write_entity(&mut self, value: Entity) -> Result<(), NetCodecError> {
        let id = if value == Entity::PLACEHOLDER {
            None
        } else {
            self.send.as_mut().ok_or(NetCodecError::MissingEntityMap)?(value)?
        };
        self.write_option_tag(id.is_some());
        if let Some(id) = id {
            self.write_u64(id.get());
        }
        Ok(())
    }

    /// Writes an asset id as its 16 big-endian UUID bytes behind their length.
    pub fn write_asset_id(&mut self, value: AssetId) {
        self.write_bytes(value.value().as_bytes());
    }

    /// Writes a color as four f32s, R, G, B then A.
    pub fn write_color(&mut self, value: Color) {
        for channel in value.0 {
            self.write_f32(channel);
        }
    }
}

/// Reads from a bounded payload. A custom reader cannot suppress a truncated input.
pub struct NetReader<'a> {
    bytes: &'a [u8],
    depth: usize,
    truncated: bool,
    pub(super) receive: Option<&'a mut ReceiveEntity<'a>>,
}

impl<'a> NetReader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            depth: 0,
            truncated: false,
            receive: None,
        }
    }

    nesting!();

    pub fn remaining(&self) -> usize {
        self.bytes.len()
    }

    pub(crate) fn read_leaf<T: serde::de::DeserializeOwned>(&mut self) -> Result<T, NetCodecError> {
        super::codec::take_bounded_value(&mut self.bytes).map_err(NetCodecError::new)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], NetCodecError> {
        let Some((bytes, rest)) = self.bytes.split_at_checked(count) else {
            self.truncated = true;
            return Err(NetCodecError::new(postcard::Error::DeserializeUnexpectedEnd));
        };
        self.bytes = rest;
        Ok(bytes)
    }

    #[doc(hidden)]
    pub fn read_custom<T: NetSerializable>(&mut self) -> Result<T, NetCodecError> {
        let mut value = T::default();
        let result = value.read(self);
        if self.truncated {
            return Err(NetCodecError::new(postcard::Error::DeserializeUnexpectedEnd));
        }
        result?;
        Ok(value)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], NetCodecError> {
        Ok(self.take(N)?.try_into().expect("exact byte count"))
    }

    /// A varint of at most `max_bytes` bytes, whose last byte holds no more
    /// than `max_last`, as C# `PostcardReader` and postcard both check.
    fn varint(&mut self, max_bytes: u32, max_last: u8, name: &str) -> Result<u64, NetCodecError> {
        let too_long = || NetCodecError::new(format!("{name} varint exceeds the {max_bytes}-byte limit"));
        let mut value = 0;
        for index in 0..max_bytes {
            let byte = self.read_u8()?;
            if index + 1 == max_bytes && byte & 0x80 != 0 {
                return Err(too_long());
            }
            if index + 1 == max_bytes && byte > max_last {
                return Err(NetCodecError::new(format!("{name} varint overflows its width")));
            }
            value |= u64::from(byte & 0x7F) << (index * 7);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(too_long())
    }

    /// A tag byte that must be 0 or 1, or the error `invalid` names.
    fn tag(&mut self, invalid: &str) -> Result<bool, NetCodecError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            byte => Err(NetCodecError::new(format!("{invalid} {byte}"))),
        }
    }

    pub fn read_bool(&mut self) -> Result<bool, NetCodecError> {
        self.tag("invalid bool byte")
    }

    pub fn read_u8(&mut self) -> Result<u8, NetCodecError> {
        Ok(self.take(1)?[0])
    }

    pub fn read_i8(&mut self) -> Result<i8, NetCodecError> {
        Ok(self.read_u8()? as i8)
    }

    pub fn read_u16(&mut self) -> Result<u16, NetCodecError> {
        Ok(self.varint(3, 0x03, "u16")? as u16)
    }

    pub fn read_i16(&mut self) -> Result<i16, NetCodecError> {
        let zigzag = self.read_u16()?;
        Ok((zigzag >> 1) as i16 ^ -((zigzag & 1) as i16))
    }

    pub fn read_u32(&mut self) -> Result<u32, NetCodecError> {
        Ok(self.varint(5, 0x0F, "u32")? as u32)
    }

    pub fn read_i32(&mut self) -> Result<i32, NetCodecError> {
        let zigzag = self.read_u32()?;
        Ok((zigzag >> 1) as i32 ^ -((zigzag & 1) as i32))
    }

    pub fn read_u64(&mut self) -> Result<u64, NetCodecError> {
        self.varint(10, 0x01, "u64")
    }

    pub fn read_i64(&mut self) -> Result<i64, NetCodecError> {
        let zigzag = self.read_u64()?;
        Ok((zigzag >> 1) as i64 ^ -((zigzag & 1) as i64))
    }

    pub fn read_f32(&mut self) -> Result<f32, NetCodecError> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    pub fn read_f64(&mut self) -> Result<f64, NetCodecError> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    /// Reads UTF-8 bytes behind their varint length.
    pub fn read_string(&mut self) -> Result<String, NetCodecError> {
        String::from_utf8(self.read_bytes()?).map_err(|_| NetCodecError::new("string is not UTF-8"))
    }

    /// Reads bytes behind their varint length. Only the bytes that arrive
    /// are stored, so a hostile length cannot drive the allocation.
    pub fn read_bytes(&mut self) -> Result<Vec<u8>, NetCodecError> {
        let length = self.read_seq_len()?;
        Ok(self.take(length)?.to_vec())
    }

    /// Reads the varint length of a sequence; check it against
    /// [`remaining`](Self::remaining) before allocating.
    pub fn read_seq_len(&mut self) -> Result<usize, NetCodecError> {
        usize::try_from(self.read_u64()?).map_err(NetCodecError::new)
    }

    /// Reads the tag of an option: true when a value follows.
    pub fn read_option_tag(&mut self) -> Result<bool, NetCodecError> {
        self.tag("invalid Option tag")
    }

    pub fn read_entity(&mut self) -> Result<Entity, NetCodecError> {
        if !self.read_option_tag()? {
            return Ok(Entity::PLACEHOLDER);
        }
        let id = NonZeroU64::new(self.read_u64()?).ok_or_else(|| NetCodecError::new("network id 0 names no entity"))?;
        let entity = self.receive.as_mut().ok_or(NetCodecError::MissingEntityMap)?(id)?;
        Ok(entity.unwrap_or(Entity::PLACEHOLDER))
    }

    /// Reads an asset id from its 16 big-endian UUID bytes behind their length.
    pub fn read_asset_id(&mut self) -> Result<AssetId, NetCodecError> {
        let length = self.read_seq_len()?;
        if length != 16 {
            return Err(NetCodecError::new(format!("a UUID is 16 bytes, not {length}")));
        }
        Ok(AssetId::from_uuid(Uuid::from_bytes(self.array()?)))
    }

    /// Reads a color from four f32s, R, G, B then A.
    pub fn read_color(&mut self) -> Result<Color, NetCodecError> {
        Ok(Color([
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        ]))
    }
}

#[cfg(doctest)]
#[path = "../tests/core/net_serializable/derive.rs"]
mod derive;
#[cfg(test)]
#[path = "../tests/core/net_serializable/mod.rs"]
mod tests;

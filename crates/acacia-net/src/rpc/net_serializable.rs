//! Hand-written network codecs, the Rust side of C# `INetSerializable`. A
//! type that implements [`NetSerializable`] is written and read by its own
//! methods wherever a message, struct or RPC sends it, in place of a codec
//! built from its fields. [`NetWriter`] and [`NetReader`] expose the postcard
//! primitives C# `NetWriter` and `NetReader` expose, byte for byte.
//!
//! The value goes inline in the postcard stream around it, with no length
//! prefix, as in C#: [`serialize`] writes it into a scratch buffer and hands
//! the bytes on as a tuple of raw `u8`s, and [`deserialize`] reads it from a
//! tuple with no end, pulling bytes one at a time as the value asks for them.
//! `#[derive(NetSerializable)]` writes a struct's serde impls over the two,
//! and its [`NetWire`](super::wire::NetWire) impl, which names it
//! `netserializable<Name>` in RPC signatures as C# does. As in C#, a script
//! field cannot be `#[replicated]` with such a type: replication copies the
//! field's storage and never calls its codec.

use std::fmt;
use std::marker::PhantomData;

use acacia_core::AssetId;
use serde::de::{self, SeqAccess, Visitor};
use serde::ser::{self, SerializeTuple as _};
use serde::{Deserializer, Serializer};
use uuid::Uuid;

use super::wire::{Color, EntityRef};
use crate::replication::NetworkEntityId;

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
pub struct NetCodecError(String);

impl NetCodecError {
    /// An error that says `message`.
    pub fn new(message: impl fmt::Display) -> Self {
        Self(message.to_string())
    }
}

impl fmt::Display for NetCodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for NetCodecError {}

/// Writes the postcard primitives of a hand-written codec.
pub struct NetWriter<'a> {
    out: &'a mut Vec<u8>,
}

impl<'a> NetWriter<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out }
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

    /// Writes an entity as the network id of its replicated identity, which
    /// only an RPC argument's encode pass knows.
    pub fn write_entity_ref(&mut self, value: EntityRef) -> Result<(), NetCodecError> {
        let id = value.send().map_err(NetCodecError::new)?;
        self.write_option_tag(id.is_some());
        if let Some(id) = id {
            self.write_u64(id.value());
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

/// Where a reader's bytes come from, one at a time.
type Pull<'a> = dyn FnMut() -> Result<u8, NetCodecError> + 'a;

/// Reads the postcard primitives of a hand-written codec.
pub struct NetReader<'a> {
    pull: &'a mut Pull<'a>,
}

impl<'a> NetReader<'a> {
    pub(crate) fn new(pull: &'a mut Pull<'a>) -> Self {
        Self { pull }
    }

    /// The bytes left to read, which bound how many elements a sequence can
    /// hold. The engine's decode helpers track them; any other decoder
    /// leaves them 0.
    pub fn remaining(&self) -> usize {
        crate::core::codec::decode_remaining()
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], NetCodecError> {
        let mut bytes = [0; N];
        for byte in &mut bytes {
            *byte = (self.pull)()?;
        }
        Ok(bytes)
    }

    /// A varint of at most `max_bytes` bytes, whose last byte holds no more
    /// than `max_last`, as C# `PostcardReader` and postcard both check.
    fn varint(&mut self, max_bytes: u32, max_last: u8, name: &str) -> Result<u64, NetCodecError> {
        let too_long = || NetCodecError::new(format!("{name} varint exceeds the {max_bytes}-byte limit"));
        let mut value = 0;
        for index in 0..max_bytes {
            let byte = (self.pull)()?;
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
        (self.pull)()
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
        let mut bytes = Vec::with_capacity(length.min(self.remaining()));
        for _ in 0..length {
            bytes.push((self.pull)()?);
        }
        Ok(bytes)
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

    /// Reads an entity by network id: the entity the RPC argument's decode
    /// pass maps it to, or none.
    pub fn read_entity_ref(&mut self) -> Result<EntityRef, NetCodecError> {
        let id = match self.read_option_tag()? {
            false => None,
            true => Some(
                NetworkEntityId::new(self.read_u64()?)
                    .ok_or_else(|| NetCodecError::new("network id 0 names no entity"))?,
            ),
        };
        EntityRef::receive(id).map_err(NetCodecError::new)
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

/// Serializes `value` with its own codec, as the bytes it writes, inline.
#[doc(hidden)]
pub fn serialize<T: NetSerializable, S: Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
    let mut bytes = Vec::new();
    value
        .write(&mut NetWriter::new(&mut bytes))
        .map_err(<S::Error as ser::Error>::custom)?;
    let mut tuple = serializer.serialize_tuple(bytes.len())?;
    for byte in &bytes {
        tuple.serialize_element(byte)?;
    }
    tuple.end()
}

/// Deserializes a value with its own codec, from the bytes that follow.
#[doc(hidden)]
pub fn deserialize<'de, T: NetSerializable, D: Deserializer<'de>>(deserializer: D) -> Result<T, D::Error> {
    deserializer.deserialize_tuple(usize::MAX, Inline(PhantomData))
}

/// Reads a value from a tuple of bytes with no end.
struct Inline<T>(PhantomData<T>);

impl<'de, T: NetSerializable> Visitor<'de> for Inline<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the bytes of a NetSerializable value")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<T, A::Error> {
        let mut failed = None;
        let mut pull = || match seq.next_element::<u8>() {
            Ok(Some(byte)) => Ok(byte),
            Ok(None) => Err(NetCodecError::new("the input ended inside the value")),
            Err(error) => {
                let message = NetCodecError::new(&error);
                failed = Some(error);
                Err(message)
            }
        };
        let mut value = T::default();
        let read = value.read(&mut NetReader::new(&mut pull));
        // The input's own error comes first, even if the codec swallowed it.
        match (failed, read) {
            (Some(error), _) => Err(error),
            (None, Err(error)) => Err(<A::Error as de::Error>::custom(error)),
            (None, Ok(())) => Ok(value),
        }
    }
}

#[cfg(doctest)]
#[path = "../tests/rpc/net_serializable/derive.rs"]
mod derive;
#[cfg(test)]
#[path = "../tests/rpc/net_serializable/mod.rs"]
mod tests;

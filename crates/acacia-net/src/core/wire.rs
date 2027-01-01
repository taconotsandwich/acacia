//! Shared codec for messages and RPC values. RPC signatures additionally
//! require a layout the C# source generator can describe.

use super::error::NetError;
use super::net_serializable::{NetCodecError, NetReader, NetWriter};
use acacia_core::Entity;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;

/// Re-exported so `#[derive(NetWire)]` works without naming it.
pub use acacia_net_derive::NetWire;

#[cfg(doctest)]
#[path = "../tests/core/wire/compile_fail.rs"]
mod compile_fail;
mod flags;
mod shape;
pub use flags::{Flags, NetFlags};
pub use shape::{WireField, WireShape, WireStruct, rpc_signature_id, rpc_signature_text};

/// The deepest a struct that holds itself may nest in one payload; C#
/// names it `PostcardReader.MaxRecursionDepth`.
pub const MAX_RECURSION_DEPTH: usize = 64;

/// Seals [`NetWire`]: the derives of `acacia-net-derive` implement it beside
/// the codec they write, and a hand-written codec implements
/// [`super::net_serializable::NetSerializable`] instead.
#[doc(hidden)]
pub trait SealedNetWire {}

/// One value in a network payload. The caller owns the cursor and entity mapping.
///
/// Derive it, or derive `NetSerializable` over a hand-written impl of that
/// trait.
pub trait NetWire: SealedNetWire + Sized {
    fn encode(&self, writer: &mut NetWriter<'_>) -> Result<(), NetError>;
    fn decode(reader: &mut NetReader<'_>) -> Result<Self, NetError>;
}

pub fn encode<T: NetWire>(value: &T) -> Result<Vec<u8>, NetCodecError> {
    let mut output = Vec::new();
    encode_into(value, &mut output)?;
    Ok(output)
}

fn net_error_to_codec(error: NetError) -> NetCodecError {
    match error {
        NetError::Codec(message) | NetError::Transport(message) => NetCodecError::new(message),
        other => NetCodecError::new(other),
    }
}

pub fn encode_into<T: NetWire>(value: &T, out: &mut Vec<u8>) -> Result<(), NetCodecError> {
    let mut writer = NetWriter::new(out);
    value.encode(&mut writer).map_err(|error| {
        writer
            .last_codec_error
            .take()
            .unwrap_or_else(|| net_error_to_codec(error))
    })
}

pub fn decode<T: NetWire>(bytes: &[u8]) -> Result<T, NetCodecError> {
    read_payload(bytes, None, T::decode)
}

pub fn write_payload(
    output: &mut Vec<u8>,
    send: &mut dyn FnMut(Entity) -> Result<Option<NonZeroU64>, NetCodecError>,
    write: impl FnOnce(&mut NetWriter<'_>) -> Result<(), NetError>,
) -> Result<(), NetCodecError> {
    let mut writer = NetWriter::new(output);
    writer.send = Some(send);
    write(&mut writer).map_err(|error| {
        writer
            .last_codec_error
            .take()
            .unwrap_or_else(|| net_error_to_codec(error))
    })
}

pub fn read_payload<'a, T>(
    bytes: &'a [u8],
    receive: Option<&'a mut super::net_serializable::ReceiveEntity<'a>>,
    read: impl FnOnce(&mut NetReader<'_>) -> Result<T, NetError>,
) -> Result<T, NetCodecError> {
    if bytes.len() > super::codec::MAX_FRAME_PAYLOAD_BYTES {
        return Err(NetCodecError::new("payload exceeds frame limit"));
    }
    let mut reader = NetReader::new(bytes);
    reader.receive = receive;
    let result = read(&mut reader).map_err(|error| {
        reader
            .last_codec_error
            .take()
            .unwrap_or_else(|| net_error_to_codec(error))
    })?;
    if reader.remaining() != 0 {
        return Err(NetCodecError::new("trailing bytes in network payload"));
    }
    Ok(result)
}

/// A type an RPC can send to or receive from a C# peer, named in the RPC
/// signature as the C# generator names the matching C# type.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no C# layout to send in an RPC",
    label = "does not implement RpcWire",
    note = "derive NetWire for a struct with named fields or a fieldless enum",
    note = "a Box is never sent: send the value inline; a struct cycle goes through a Vec"
)]
pub trait RpcWire: NetWire {
    /// How the RPC signature names the type.
    fn shape() -> WireShape;
}

/// A [`NetWire`] type a C# list or array can hold: any but a `Vec`.
#[diagnostic::on_unimplemented(
    message = "a Vec of `{Self}` cannot be sent in an RPC",
    label = "not a C# list element",
    note = "wrap the inner Vec in a struct that derives NetWire to send nested lists to C#",
    note = "a Box is never sent: send the value inline; a struct cycle goes through a Vec"
)]
pub trait VecElement: RpcWire {}

/// A [`NetWire`] type a C# `Nullable<T>` can wrap: any but an `Option`, a
/// `Vec` or a `String`.
#[diagnostic::on_unimplemented(
    message = "an Option of `{Self}` cannot be sent in an RPC",
    label = "not a C# Nullable element",
    note = "C# Nullable cannot hold another Nullable, a list or a string",
    note = "send a String, empty for none, to match a C# string",
    note = "a Box is never sent: send the value inline; a struct cycle goes through a Vec"
)]
pub trait OptionElement: RpcWire {}

/// Implements [`NetWire`], [`VecElement`] and [`OptionElement`] for a value
/// type the signature names with fixed text.
macro_rules! text_types {
    ($($ty:ty = $signature:expr;)*) => {$(
        impl RpcWire for $ty {
            fn shape() -> WireShape {
                WireShape::Text($signature)
            }
        }

        impl VecElement for $ty {}

        impl OptionElement for $ty {}
    )*};
}

/// Only context-free leaf types can delegate to postcard.
macro_rules! postcard_values {
    ($($ty:ty),* $(,)?) => {$(
        impl $crate::core::wire::SealedNetWire for $ty {}

        impl $crate::core::wire::NetWire for $ty {
            fn encode(&self, writer: &mut $crate::core::net_serializable::NetWriter<'_>)
                -> Result<(), $crate::core::error::NetError> {
                writer.write_leaf(self)
            }
            fn decode(reader: &mut $crate::core::net_serializable::NetReader<'_>)
                -> Result<Self, $crate::core::error::NetError> {
                reader.read_leaf()
            }
        }
    )*};
}

#[cfg(feature = "replication")]
pub(crate) use postcard_values;

macro_rules! engine_types {
    ($($(#[$doc:meta])* $name:ident($inner:ty) = $signature:literal;)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub $inner);

        postcard_values! { $name }
        text_types! { $name = $signature; }
    )*};
}

engine_types! {
    /// A C# `Color`: R, G, B then A.
    Color([f32; 4]) = "color";
    /// A C# `Color32`: R, G, B then A.
    Color32([u8; 4]) = "color32";
    /// A C# `Matrix4x4`, row by row from M11 to M44.
    Matrix4x4([f32; 16]) = "matrix4x4";
}

text_types! {
    Entity = "entityref";
    u8 = "u8";
    i8 = "i8";
    u16 = "u16";
    i16 = "i16";
    u32 = "u32";
    i32 = "i32";
    u64 = "u64";
    i64 = "i64";
    f32 = "f32";
    f64 = "f64";
    bool = "bool";
    acacia_core::AssetId = "assetref";
    acacia_core::Color = "color";
    acacia_core::Rect = "rect";
    acacia_core::RectInt = "rectint";
    uuid::Uuid = "guid";
    acacia_core::Vector2 = "vector2";
    acacia_core::Vector3 = "vector3";
    acacia_core::Vector4 = "vector4";
    acacia_core::Quaternion = "quaternion";
    acacia_core::Vector2Int = "vector2int";
    acacia_core::Vector3Int = "vector3int";
}

/// A C# `string`, which is never null on the wire, so no `Option` holds one.
impl RpcWire for String {
    fn shape() -> WireShape {
        WireShape::Text("string")
    }
}

impl VecElement for String {}

/// A C# array or `List<T>`.
impl<T: VecElement> RpcWire for Vec<T> {
    fn shape() -> WireShape {
        WireShape::Seq(T::shape)
    }
}

/// A C# `Nullable<T>`.
impl<T: OptionElement> RpcWire for Option<T> {
    fn shape() -> WireShape {
        WireShape::Option(T::shape)
    }
}

impl<T: OptionElement> VecElement for Option<T> {}

postcard_values! {
    u8,i8,u16,i16,u32,i32,u64,i64,u128,i128,f32,f64,bool,String,
    acacia_core::AssetId,acacia_core::Rect,acacia_core::RectInt,uuid::Uuid,
    acacia_core::Vector2,acacia_core::Vector3,acacia_core::Vector4,acacia_core::Quaternion,
    acacia_core::Vector2Int,acacia_core::Vector3Int,
}

impl SealedNetWire for acacia_core::Color {}

impl NetWire for acacia_core::Color {
    fn encode(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
        w.write_color(*self);
        Ok(())
    }
    fn decode(r: &mut NetReader<'_>) -> Result<Self, NetError> {
        r.read_color()
    }
}

impl SealedNetWire for Entity {}

impl NetWire for Entity {
    fn encode(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
        w.write_entity(*self)
    }
    fn decode(r: &mut NetReader<'_>) -> Result<Self, NetError> {
        r.read_entity()
    }
}

impl<T: NetWire> SealedNetWire for Option<T> {}

impl<T: NetWire> NetWire for Option<T> {
    fn encode(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
        w.write_option_tag(self.is_some());
        if let Some(value) = self {
            value.encode(w)?;
        }
        Ok(())
    }
    fn decode(r: &mut NetReader<'_>) -> Result<Self, NetError> {
        r.read_option_tag()?.then(|| T::decode(r)).transpose()
    }
}

impl<T: NetWire> SealedNetWire for Vec<T> {}

impl<T: NetWire> NetWire for Vec<T> {
    fn encode(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
        w.write_seq_len(self.len());
        for value in self {
            value.encode(w)?;
        }
        Ok(())
    }
    fn decode(r: &mut NetReader<'_>) -> Result<Self, NetError> {
        let len = r.read_seq_len()?;
        if len > super::codec::MAX_FRAME_PAYLOAD_BYTES {
            return Err(NetError::Codec("sequence length exceeds frame limit".into()));
        }
        let mut values = Vec::new();
        for _ in 0..len {
            values.push(T::decode(r)?);
        }
        Ok(values)
    }
}

impl<T: NetWire, const N: usize> SealedNetWire for [T; N] {}

impl<T: NetWire, const N: usize> NetWire for [T; N] {
    fn encode(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
        for value in self {
            value.encode(w)?;
        }
        Ok(())
    }
    fn decode(r: &mut NetReader<'_>) -> Result<Self, NetError> {
        let mut values = Vec::new();
        for _ in 0..N {
            values.push(T::decode(r)?);
        }
        Ok(values.try_into().unwrap_or_else(|_| unreachable!("fixed array length")))
    }
}

macro_rules! tuple {
    ($($ty:ident:$index:tt),+) => {
        impl<$($ty: NetWire),+> SealedNetWire for ($($ty,)+) {}

        impl<$($ty: NetWire),+> NetWire for ($($ty,)+) {
            fn encode(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
                $(self.$index.encode(w)?;)+
                Ok(())
            }
            fn decode(r: &mut NetReader<'_>) -> Result<Self, NetError> {
                Ok(($($ty::decode(r)?,)+))
            }
        }
    }
}
tuple!(A:0, B:1);
tuple!(A:0, B:1, C:2);

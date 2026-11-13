//! How Rust RPC argument types meet the C# wire. A type that implements
//! [`NetWire`] names its layout in the RPC signature exactly as the C#
//! generator names the matching C# type, and its serde encoding through
//! postcard is byte-identical to the C# codec. `#[derive(NetWire)]` covers
//! structs with named fields and fieldless enums, and with
//! `#[net_wire(flags)]` a fieldless enum C# declares `[Flags]`, sent as
//! [`Flags`]; the engine types C# scripts send are implemented here.
//!
//! A derived struct may hold itself through a `Vec` or `Option`, as a tree
//! does. The signature names the repeat `back<0>`, and encoding and decoding
//! stop past [`MAX_RECURSION_DEPTH`] levels, as C# does, so a deep payload
//! fails instead of overflowing the stack. Two structs that hold each other
//! cannot derive `NetWire`: each signature would contain the other's.

use std::cell::Cell;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::replication::NetworkEntityId;

#[doc(hidden)]
pub use serde as __serde;

/// Re-exported so `#[derive(NetWire)]` works without naming it.
pub use acacia_net_derive::NetWire;

mod flags;
pub use flags::{Flags, NetFlags};

/// The deepest a struct that holds itself may nest in one payload; C#
/// names it `PostcardReader.MaxRecursionDepth`.
pub const MAX_RECURSION_DEPTH: usize = 64;

/// The longest RPC signature, in bytes.
pub const MAX_SIGNATURE_BYTES: usize = 16 * 1024;

/// A piece of an RPC signature: text, or a run of pieces that another
/// type's signature contributes.
#[derive(Debug, Clone, Copy)]
pub enum WireSignature {
    Text(&'static str),
    Parts(&'static [WireSignature]),
}

/// A type an RPC can send to or receive from a C# peer.
pub trait NetWire: Serialize + for<'de> Deserialize<'de> {
    /// How the RPC signature names this type, as the C# generator names
    /// the matching C# type.
    const SIGNATURE: WireSignature;
}

/// The RPC signature id of `parts`: the hash C# computes over the same text.
pub const fn signature_id(parts: &[WireSignature]) -> u64 {
    let mut buffer = [0; MAX_SIGNATURE_BYTES];
    let length = write_parts(parts, &mut buffer, 0);
    let (text, _) = buffer.split_at(length);
    xxhash_rust::const_xxh3::xxh3_64(text)
}

/// The signature text of `parts`.
pub fn signature_text(parts: &[WireSignature]) -> String {
    let mut buffer = vec![0; MAX_SIGNATURE_BYTES];
    let length = write_parts(parts, buffer.as_mut_slice().try_into().unwrap(), 0);
    buffer.truncate(length);
    String::from_utf8(buffer).unwrap()
}

const fn write_parts(
    parts: &[WireSignature],
    buffer: &mut [u8; MAX_SIGNATURE_BYTES],
    mut at: usize,
) -> usize {
    let mut index = 0;
    while index < parts.len() {
        at = match &parts[index] {
            WireSignature::Text(text) => write_text(text.as_bytes(), buffer, at),
            WireSignature::Parts(inner) => write_parts(inner, buffer, at),
        };
        index += 1;
    }
    at
}

const fn write_text(text: &[u8], buffer: &mut [u8; MAX_SIGNATURE_BYTES], at: usize) -> usize {
    assert!(
        at + text.len() <= MAX_SIGNATURE_BYTES,
        "RPC signature is longer than MAX_SIGNATURE_BYTES"
    );
    let mut index = 0;
    while index < text.len() {
        buffer[at + index] = text[index];
        index += 1;
    }
    at + text.len()
}

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// One level of a struct that holds itself, entered while it encodes or
/// decodes; dropping it leaves the level.
#[doc(hidden)]
pub struct RecursionGuard(());

impl RecursionGuard {
    pub fn enter(type_name: &'static str) -> Result<Self, RecursionTooDeep> {
        let depth = DEPTH.with(|depth| {
            depth.set(depth.get() + 1);
            depth.get()
        });
        let guard = Self(());
        if depth > MAX_RECURSION_DEPTH {
            return Err(RecursionTooDeep(type_name));
        }
        Ok(guard)
    }
}

impl Drop for RecursionGuard {
    fn drop(&mut self) {
        DEPTH.with(|depth| depth.set(depth.get() - 1));
    }
}

/// A struct that holds itself nested deeper than [`MAX_RECURSION_DEPTH`].
#[derive(Debug)]
pub struct RecursionTooDeep(&'static str);

impl fmt::Display for RecursionTooDeep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "'{}' nests deeper than {MAX_RECURSION_DEPTH} levels",
            self.0
        )
    }
}

macro_rules! engine_types {
    ($($(#[$doc:meta])* $name:ident($inner:ty) = $signature:literal;)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub $inner);

        impl NetWire for $name {
            const SIGNATURE: WireSignature = WireSignature::Text($signature);
        }
    )*};
}

engine_types! {
    /// A C# `EntityRef`: the network id of a replicated entity, or none.
    /// Resolve it with [`crate::replication::network_entity`].
    EntityRef(Option<NetworkEntityId>) = "entityref";
    /// A C# `Color`: R, G, B then A.
    Color([f32; 4]) = "color";
    /// A C# `Color32`: R, G, B then A.
    Color32([u8; 4]) = "color32";
    /// A C# `Rect`: X, Y, width then height.
    Rect([f32; 4]) = "rect";
    /// A C# `RectInt`: X, Y, width then height.
    RectInt([i32; 4]) = "rectint";
    /// A C# `Matrix4x4`, row by row from M11 to M44.
    Matrix4x4([f32; 16]) = "matrix4x4";
}

macro_rules! foreign_types {
    ($($ty:ty = $signature:literal;)*) => {$(
        impl NetWire for $ty {
            const SIGNATURE: WireSignature = WireSignature::Text($signature);
        }
    )*};
}

foreign_types! {
    acacia_core::AssetId = "assetref";
    uuid::Uuid = "guid";
    glam::Vec2 = "vector2";
    glam::Vec3 = "vector3";
    glam::Vec4 = "vector4";
    glam::Quat = "quaternion";
    glam::IVec2 = "vector2int";
    glam::IVec3 = "vector3int";
}

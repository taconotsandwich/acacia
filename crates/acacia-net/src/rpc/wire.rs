//! How Rust RPC argument types meet the C# wire. Every RPC argument and every
//! field of a derived struct implements [`NetWire`], which names its layout
//! in the RPC signature exactly as the C# generator names the matching C#
//! type; its serde encoding through postcard is byte-identical to the C#
//! codec. `#[derive(NetWire)]` covers structs with named fields and fieldless
//! enums, and with `#[net_wire(flags)]` a fieldless enum C# declares
//! `[Flags]`, sent as [`Flags`]. The primitives, `String`, `Vec`, `Option`,
//! `Box`, the glam types and the engine types C# scripts send are
//! implemented here, so a type is named by its impl, never by its name.
//! An [`EntityRef`] names a local entity and travels as its network id, so
//! RPC arguments are encoded with [`encode_with_entities`] and decoded with
//! [`decode_with_entities`].
//!
//! Derived structs may hold themselves or each other through a `Vec` or
//! `Option`, as a tree does. The signature names a repeat `back<N>` as C#
//! does, and a struct that reaches itself counts its levels as it encodes
//! and decodes, stopping past [`MAX_RECURSION_DEPTH`], so a deep payload
//! fails instead of overflowing the stack.

use std::cell::Cell;
use std::fmt;

use serde::{Deserialize, Serialize};

#[doc(hidden)]
pub use serde as __serde;

/// Re-exported so `#[derive(NetWire)]` works without naming it.
pub use acacia_net_derive::NetWire;

#[cfg(doctest)]
#[path = "../tests/rpc/wire/compile_fail.rs"]
mod compile_fail;
mod entity;
mod flags;
mod shape;
pub use entity::{EntityRef, decode_with_entities, encode_with_entities};
pub use flags::{Flags, NetFlags};
pub use shape::{
    Floor, MAX_STRUCT_NESTING, Top, Up, WireShape, WireStruct, reaches_itself, rpc_signature_id,
    rpc_signature_text,
};

/// The deepest a struct that holds itself may nest in one payload; C#
/// names it `PostcardReader.MaxRecursionDepth`.
pub const MAX_RECURSION_DEPTH: usize = 64;

/// The longest RPC signature, in bytes.
pub const MAX_SIGNATURE_BYTES: usize = 16 * 1024;

/// A type an RPC can send to or receive from a C# peer. `SHAPE` names its
/// layout as the C# generator names the matching C# type. `L` is the level
/// the shape is built at: a type implements `NetWire<Up<L>>` for every `L`,
/// a struct building its fields' shapes at `L`, and every type's shape at
/// [`Floor`] is [`WireShape::Floor`]. That bounds the shapes of structs that
/// hold each other; RPCs use [`Top`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no C# layout to send in an RPC",
    label = "does not implement NetWire",
    note = "derive NetWire for a struct with named fields or a fieldless enum"
)]
pub trait NetWire<L = Top>: Serialize + for<'de> Deserialize<'de> {
    const SHAPE: &'static WireShape;
}

impl<T: Serialize + for<'de> Deserialize<'de>> NetWire<Floor> for T {
    const SHAPE: &'static WireShape = &WireShape::Floor;
}

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// One level of a struct that holds itself, entered while it encodes or
/// decodes; dropping it leaves the level.
#[doc(hidden)]
pub struct RecursionGuard(());

impl RecursionGuard {
    /// Enters a level of the struct `T` when it reaches itself, as C# counts
    /// only those; any other struct nests as deep as its type allows.
    pub fn enter_struct<T: NetWire>(
        type_name: &'static str,
    ) -> Result<Option<Self>, RecursionTooDeep> {
        let recursive = const { reaches_itself(T::SHAPE) };
        if recursive {
            Self::enter(type_name).map(Some)
        } else {
            Ok(None)
        }
    }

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

        impl<L> NetWire<Up<L>> for $name {
            const SHAPE: &'static WireShape = &WireShape::Text($signature);
        }
    )*};
}

engine_types! {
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

macro_rules! named_types {
    ($($ty:ty = $signature:literal;)*) => {$(
        impl<L> NetWire<Up<L>> for $ty {
            const SHAPE: &'static WireShape = &WireShape::Text($signature);
        }
    )*};
}

named_types! {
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
    String = "string";
    acacia_core::AssetId = "assetref";
    uuid::Uuid = "guid";
    glam::Vec2 = "vector2";
    glam::Vec3 = "vector3";
    glam::Vec4 = "vector4";
    glam::Quat = "quaternion";
    glam::IVec2 = "vector2int";
    glam::IVec3 = "vector3int";
}

/// A C# array or `List<T>`.
impl<L, T: NetWire<Up<L>>> NetWire<Up<L>> for Vec<T> {
    const SHAPE: &'static WireShape = &WireShape::Seq(T::SHAPE);
}

/// A C# `Nullable<T>`.
impl<L, T: NetWire<Up<L>>> NetWire<Up<L>> for Option<T> {
    const SHAPE: &'static WireShape = &WireShape::Option(T::SHAPE);
}

/// The boxed value, as postcard encodes it.
impl<L, T: NetWire<Up<L>>> NetWire<Up<L>> for Box<T> {
    const SHAPE: &'static WireShape = T::SHAPE;
}

//! How Rust RPC argument types meet the C# wire. Every RPC argument and every
//! field of a derived struct implements [`NetWire`], which names its layout
//! in the RPC signature exactly as the C# generator names the matching C#
//! type; its serde encoding through postcard is byte-identical to the C#
//! codec. `#[derive(NetWire)]` covers structs with named fields and fieldless
//! enums, and with `#[net_wire(flags)]` a fieldless enum C# declares
//! `[Flags]`, sent as [`Flags`]. The primitives, `String`, `Vec`, `Option`,
//! the glam types and the engine types C# scripts send are implemented here,
//! so a type is named by its impl, never by its name. A layout C# cannot
//! name has no impl: a `Vec` holds only a [`VecElement`] and an `Option`
//! only an [`OptionElement`], so neither holds itself or a `Vec` directly,
//! an `Option` holds no `String`, as a C# string carries no null on the
//! wire, and a `Box` goes only inside an `Option`.
//! An [`EntityRef`] names a local entity and travels as its network id, so
//! RPC arguments are encoded with [`encode_with_entities`] and decoded with
//! [`decode_with_entities`].
//!
//! Derived structs may hold themselves or each other, as a tree does, when
//! the cycle passes through a `Vec`: C# holds a `Nullable` inline, so a
//! cycle through `Option`s alone is a C# struct layout cycle. No trait bound
//! sees a cycle, so building the signature panics on one, naming the
//! struct. The signature names a repeat `back<N>` as C# does, and a struct
//! that reaches itself counts its levels as it encodes and decodes, stopping
//! past [`MAX_RECURSION_DEPTH`], so a deep payload fails instead of
//! overflowing the stack.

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
pub use shape::{WireField, WireShape, WireStruct, rpc_signature_id, rpc_signature_text};

/// The deepest a struct that holds itself may nest in one payload; C#
/// names it `PostcardReader.MaxRecursionDepth`.
pub const MAX_RECURSION_DEPTH: usize = 64;

/// A type an RPC can send to or receive from a C# peer, named in the RPC
/// signature as the C# generator names the matching C# type.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no C# layout to send in an RPC",
    label = "does not implement NetWire",
    note = "derive NetWire for a struct with named fields or a fieldless enum",
    note = "a Box is sent only inside an Option"
)]
pub trait NetWire: Serialize + for<'de> Deserialize<'de> {
    /// How the RPC signature names the type.
    fn shape() -> WireShape;
}

/// A [`NetWire`] type a C# list or array can hold: any but a `Vec`.
#[diagnostic::on_unimplemented(
    message = "a Vec of `{Self}` cannot be sent in an RPC",
    label = "not a C# list element",
    note = "a Vec holds a NetWire type other than a Vec or a Box; C# cannot send a list directly inside a list, so wrap the inner Vec in a struct that derives NetWire"
)]
pub trait VecElement: NetWire {}

/// A type a C# `Nullable<T>` can wrap: a [`NetWire`] type other than an
/// `Option`, a `Vec` or a `String`, or a `Box` of one.
#[diagnostic::on_unimplemented(
    message = "an Option of `{Self}` cannot be sent in an RPC",
    label = "not a C# Nullable element",
    note = "an Option holds a NetWire type other than an Option, a Vec or a String, or a Box of one; C# has no Nullable of a Nullable or of a list",
    note = "a C# string carries no null on the wire, so an Option<String> has no C# layout; send a String, empty for none"
)]
pub trait OptionElement: Serialize + for<'de> Deserialize<'de> {
    /// The type named inside `option<...>`: `Self`, or what a `Box` holds.
    type Value: NetWire;
}

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// One level of a struct that holds itself, entered while it encodes or
/// decodes; dropping it leaves the level.
#[doc(hidden)]
pub struct RecursionGuard(());

impl RecursionGuard {
    /// Enters a level of the struct `shape` when it reaches itself, as C#
    /// counts only those; any other struct nests as deep as its type allows.
    pub fn enter_struct(shape: &'static WireStruct) -> Result<Option<Self>, RecursionTooDeep> {
        if shape.reaches_itself() {
            Self::enter(shape.path()).map(Some)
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

/// Implements [`NetWire`], [`VecElement`] and [`OptionElement`] for a value
/// type the signature names with fixed text.
macro_rules! text_types {
    ($($ty:ty = $signature:expr;)*) => {$(
        impl NetWire for $ty {
            fn shape() -> WireShape {
                WireShape::Text($signature)
            }
        }

        impl VecElement for $ty {}

        impl OptionElement for $ty {
            type Value = Self;
        }
    )*};
}
pub(crate) use text_types;

macro_rules! engine_types {
    ($($(#[$doc:meta])* $name:ident($inner:ty) = $signature:literal;)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub $inner);

        text_types! { $name = $signature; }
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

text_types! {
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
    uuid::Uuid = "guid";
    glam::Vec2 = "vector2";
    glam::Vec3 = "vector3";
    glam::Vec4 = "vector4";
    glam::Quat = "quaternion";
    glam::IVec2 = "vector2int";
    glam::IVec3 = "vector3int";
}

/// A C# `string`, which is never null on the wire, so no `Option` holds one.
impl NetWire for String {
    fn shape() -> WireShape {
        WireShape::Text("string")
    }
}

impl VecElement for String {}

/// A C# array or `List<T>`.
impl<T: VecElement> NetWire for Vec<T> {
    fn shape() -> WireShape {
        WireShape::Seq(T::shape)
    }
}

/// A C# `Nullable<T>`.
impl<T: OptionElement> NetWire for Option<T> {
    fn shape() -> WireShape {
        WireShape::Option(<T::Value as NetWire>::shape)
    }
}

impl<T: OptionElement> VecElement for Option<T> {}

/// The boxed value, as postcard encodes it.
impl<T: OptionElement> OptionElement for Box<T> {
    type Value = T::Value;
}
